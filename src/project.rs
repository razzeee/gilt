use gilt::manifest::{Lint, Manifest};
use gilt::{Diagnostic, baseline, comments, engine, symbolic, syntax};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
mod bench;
mod build;
mod induction;
mod versioned;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const COMMANDS: &[(&str, &str, &str)] = &[
    ("explain", "", "Explain a lint diagnostic by code."),
    (
        "init",
        "",
        "Create a project with an example and trusted contracts.",
    ),
    (
        "check",
        "--edition 1 --cli-version 2",
        "Parse and type-check project files. Use --cli-version 2 for types only at either scope.",
    ),
    (
        "exhaustive",
        "--cli-version 2",
        "Enumerate up to 65,536 inputs per function without running examples.",
    ),
    (
        "test",
        "--list --filter TEXT --exact ID --failed --show-output",
        "Run named examples without proof. Use --cli-version 2 test [path] [--filter TEXT | --exact ID] to include configured independent examples. A file without configured examples accepts --examples FILE in version 2.",
    ),
    (
        "bench",
        "--list --filter TEXT --exact ID --target interpreter|native|wasm --samples N --save FILE --compare FILE",
        "Measure named test workloads and validate each answer.",
    ),
    (
        "fmt",
        "--check --diff",
        "Format files atomically or preview changes without writing.",
    ),
    (
        "lint",
        "--deny-warnings --deny-comments --deny-implementation-comments --changed-since REF --reviewed-comments REF",
        "Check contracts and documentation. Explicit file comment policies can run separately.",
    ),
    (
        "verify",
        "--changed-since REF --reviewed-comments REF --trusted-ref REF --modular",
        "Check format, types, lint, examples and trusted contracts. Use --cli-version 2 verify [path] --trusted-ref REF [--allow-compatible] for protected review. Exact review accepts --out DIR with --require-replay FILE or --backend direct --require-translation-validation.",
    ),
    ("doc", "", "Print module and function documentation."),
    (
        "induction",
        "",
        "Prove initial and step invariants in one scalar policy file with Z3.",
    ),
];

fn discover(start: &Path) -> Result<PathBuf> {
    for dir in start.ancestors() {
        if dir.join("gilt.json").is_file() {
            return Ok(dir.to_owned());
        }
        if dir.join(".git").exists() {
            break;
        }
    }
    Err("no gilt.json found; supply a file or run `gilt init`".into())
}

fn init(root: &Path) -> Result<()> {
    fs::create_dir_all(root)?;
    let source=syntax::format("fn matches_byte(x:u8)->bool ensures result == (x == 7); {x==7} test seven {matches_byte(7)}").map_err(|d|d.message)?;
    let program = syntax::parse(&source).map_err(|d| d.message)?;
    let contracts =
        serde_json::to_string_pretty(&json!({"src/main.gilt":baseline::snapshot(&program)}))?;
    let manifest = json!({"edition":1,"sources":["src","tests"],"benchmarks":["benches"],"verify":{"contracts":"contracts.json","proof":"required","denyWarnings":true,"examples":{"src/main.gilt":"expected.gilt"}}});
    let files = [
        ("gilt.json", serde_json::to_string_pretty(&manifest)?),
        ("contracts.json", contracts),
        ("expected.gilt", "test lower_neighbor {\n    !(matches_byte(6))\n}\n\ntest upper_neighbor {\n    !(matches_byte(8))\n}\n\ntest exact {\n    matches_byte(7)\n}\n".into()),
        ("src/main.gilt", source.clone()),
        ("benches/byte.gilt", source),
    ];
    for dir in ["src", "benches", "tests"] {
        let path = root.join(dir);
        if path.is_symlink() || (path.try_exists()? && path.read_dir()?.next().is_some()) {
            return Err(format!("expected a new or empty {dir} directory").into());
        }
    }
    for (name, _) in &files {
        if root.join(name).try_exists()? {
            return Err(format!("{name} already exists").into());
        }
    }
    for dir in ["src", "benches", "tests"] {
        fs::create_dir_all(root.join(dir))?;
    }
    for (name, text) in files {
        fs::File::create_new(root.join(name))?.write_all(text.as_bytes())?;
    }
    Ok(())
}

fn collect(
    root: &Path,
    path: &Path,
    contracts: Option<&Path>,
    files: &mut BTreeSet<PathBuf>,
) -> Result<()> {
    if path.is_symlink() || !path.canonicalize()?.starts_with(root) {
        return Err(format!("unsafe project path: {}", path.display()).into());
    }
    if path.is_dir() {
        for item in path.read_dir()? {
            let entry = item?;
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            collect(root, &entry.path(), contracts, files)?;
        }
    } else if let Err(message) = gilt::validate_source_path(path) {
        if Some(path) != contracts
            || !path.is_file()
            || serde_json::from_slice::<BTreeMap<String, Value>>(&fs::read(path)?).is_err()
        {
            return Err(message.into());
        }
    } else if path.extension().is_some_and(|ext| ext == "gilt") && path.is_file() {
        files.insert(path.canonicalize()?);
    }
    Ok(())
}

#[derive(Default)]
struct Options {
    path: Option<PathBuf>,
    flags: BTreeMap<String, String>,
}
impl Options {
    fn validate_sources(&self, cmd: &str) -> Result<()> {
        if !matches!(cmd, "init" | "explain")
            && let Some(file) = self.path.as_deref().filter(|p| !p.is_dir())
        {
            gilt::validate_source_path(file)?;
        }
        if let Some(input) = self.get("--examples") {
            gilt::validate_source_path(Path::new(input))?;
        }
        Ok(())
    }

    fn get(&self, flag: &str) -> Option<&str> {
        self.flags.get(flag).map(String::as_str)
    }
    fn has(&self, flag: &str) -> bool {
        self.flags.contains_key(flag)
    }
    fn parse(args: &[String], allowed: &str) -> Result<Self> {
        let mut opts = Options::default();
        let mut it = args.iter();
        while let Some(s) = it.next() {
            if !s.starts_with('-') {
                if opts.path.replace(s.into()).is_some() {
                    return Err("expected one path".into());
                }
                continue;
            }
            if !matches!(s.as_str(), "--json" | "--jsonl" | "--edition")
                && !allowed.split_whitespace().any(|a| a == s)
            {
                return Err(format!("unknown option: {s}").into());
            }
            let value = if matches!(
                s.as_str(),
                "--edition"
                    | "--cli-version"
                    | "--examples"
                    | "--filter"
                    | "--exact"
                    | "--changed-since"
                    | "--reviewed-comments"
                    | "--trusted-ref"
                    | "--target"
                    | "--baseline"
                    | "--out"
                    | "--backend"
                    | "--emit"
                    | "--translation-timeout-ms"
                    | "--require-replay"
                    | "--replay-timeout-ms"
                    | "--samples"
                    | "--save"
                    | "--compare"
            ) {
                it.next()
                    .filter(|v| !v.is_empty() && !v.starts_with("--"))
                    .ok_or_else(|| format!("{s} requires a value"))?
                    .clone()
            } else {
                String::new()
            };
            if opts.flags.insert(s.clone(), value).is_some() {
                return Err(format!("duplicate option: {s}").into());
            }
        }
        for group in [
            &["--json", "--jsonl"][..],
            &["--filter", "--exact", "--failed"],
            &["--check", "--diff"],
            &["--deny-comments", "--deny-implementation-comments"],
            &["--changed-since", "--reviewed-comments"],
        ] {
            if group.iter().filter(|flag| opts.has(flag)).count() > 1 {
                return Err(format!("choose one of {}", group.join(", ")).into());
            }
        }
        if opts.get("--edition").is_some_and(|s| s != "1") {
            return Err("expected --edition 1".into());
        }
        Ok(opts)
    }
}

fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    if path.is_symlink() {
        return Err("refusing to write through a symlink".into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    if let Ok(meta) = path.metadata() {
        tmp.as_file().set_permissions(meta.permissions())?;
    }
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    Ok(())
}

fn decimal_witness(value: &mut Value) {
    match value {
        Value::Number(n) => *value = Value::String(n.to_string()),
        Value::Object(map) => map.values_mut().for_each(decimal_witness),
        Value::Array(values) => values.iter_mut().for_each(decimal_witness),
        _ => (),
    }
}

fn solver_incomplete(d: &Diagnostic) -> bool {
    matches!(d.code.as_str(), "proof-inconclusive" | "solver")
}

fn incomplete(report: &symbolic::ProofReport) -> bool {
    report.functions.iter().any(|f| f.status == "inconclusive")
        || report.diagnostics.iter().any(solver_incomplete)
}

#[derive(Default)]
struct Output {
    rows: Vec<Value>,
    exit: u8,
    stream: bool,
    human: bool,
}
impl Output {
    fn read_source(&mut self, file: &Path, name: &str) -> Result<Option<String>> {
        match super::read_source(file)? {
            Ok(source) => Ok(Some(source)),
            Err(error) => {
                self.diagnostic(name, &error.prefix, &error.diagnostic, false);
                Ok(None)
            }
        }
    }

    fn event(&mut self, row: Value) {
        if self.stream {
            println!(
                "{}",
                json!({"schema_version":2,"event":"result","result":row})
            );
        }
        if self.human {
            println!(
                "{}  {}  {}",
                row["status"].as_str().unwrap(),
                row["phase"].as_str().unwrap(),
                row["id"].as_str().unwrap()
            );
            if let Some(detail) = row["detail"].as_str() {
                println!("{detail}")
            }
        }
        if !self.human && !self.stream {
            self.rows.push(row)
        }
    }
    fn status(&mut self, phase: &str, id: &str, status: &str) {
        if status == "failed" {
            self.exit = self.exit.max(1)
        }
        if status == "unknown" {
            self.exit = 3
        }
        self.event(json!({"phase":phase,"id":id,"status":status}));
    }
    fn diagnostic(&mut self, file: &str, source: &str, d: &Diagnostic, warning: bool) {
        let level = if warning { "warning" } else { "error" };
        if !warning {
            self.exit = self.exit.max(1)
        }
        if solver_incomplete(d) {
            self.exit = 3
        }
        if self.human {
            super::show_diagnostic(file, source, d, level)
        }
        let before = &source[..source.floor_char_boundary(d.start.min(source.len()))];
        let mut row = json!({"phase":"diagnostic","id":file,"status":level,"line":before.lines().count()+usize::from(before.is_empty()||before.ends_with('\n')),"column":before.rsplit('\n').next().unwrap().chars().count()+1,"diagnostic":d});
        decimal_witness(&mut row["diagnostic"]["counterexample"]);
        if self.stream {
            println!(
                "{}",
                json!({"schema_version":2,"event":"diagnostic","result":row})
            );
        }
        if !self.human && !self.stream {
            self.rows.push(row)
        }
    }
}

fn git_text(root: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(git_bytes(root, args)?)?)
}

fn git_bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git").current_dir(root).args(args).output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .trim()
            .to_owned()
            .into());
    }
    Ok(output.stdout)
}

fn protected_text(root: &Path, path: &Path, tree: Option<&str>) -> Result<String> {
    Ok(String::from_utf8(protected_bytes(root, path, tree)?)?)
}

fn protected_bytes(root: &Path, path: &Path, tree: Option<&str>) -> Result<Vec<u8>> {
    let file = root.join(path);
    if let Some(tree) = tree {
        if path.is_absolute()
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            || file.is_symlink()
            || file.canonicalize()? != file
        {
            return Err("expected a regular, project-relative trusted input".into());
        }
        let object = format!("{tree}:./{}", path.to_str().ok_or("expected UTF-8 path")?);
        let reviewed = git_bytes(root, &["cat-file", "blob", &object])?;
        if reviewed != fs::read(file)? {
            return Err(format!("trusted input changed: {}", path.display()).into());
        }
        return Ok(reviewed);
    }
    Ok(fs::read(file)?)
}

struct Selection<'a> {
    root: &'a Path,
    files: &'a BTreeSet<PathBuf>,
    full: bool,
}

impl Selection<'_> {
    fn name<'a>(&self, file: &'a Path) -> Result<&'a str> {
        file.strip_prefix(self.root)?
            .to_str()
            .ok_or_else(|| "expected UTF-8 path".into())
    }

    fn require_sources<'a>(&self, names: impl Iterator<Item = &'a String>, out: &mut Output) {
        if self.full {
            for name in names {
                if !self.files.contains(&self.root.join(name)) {
                    out.status("missing-source", name, "failed");
                }
            }
        }
    }

    fn example(&self, file: &Path, path: &Path, explicit: bool) -> Result<PathBuf> {
        let input = if explicit {
            path.to_owned()
        } else {
            self.root.join(path)
        };
        if !input.is_file()
            || input.is_symlink()
            || (!explicit && (path.is_absolute() || !input.canonicalize()?.starts_with(self.root)))
            || input.canonicalize()? == file
        {
            return Err(
                format!("expected a separate example file for {}", self.name(file)?).into(),
            );
        }
        Ok(input)
    }
}

fn trusted_examples(
    path: &Path,
    text: &str,
    file: &str,
    p: &syntax::Program,
    out: &mut Output,
) -> Result<()> {
    let cases = match syntax::parse_examples(text, p) {
        Ok(cases) => cases,
        Err(d) => {
            out.diagnostic(path.to_str().ok_or("expected UTF-8 path")?, text, &d, false);
            if d.code == "syntax" {
                return Err(format!("invalid trusted examples: {}", path.display()).into());
            }
            out.status("trusted-examples", file, "failed");
            return Ok(());
        }
    };
    for t in &cases.tests {
        let id = format!("{file}::{}", t.name);
        let result = engine::eval(&t.body, &engine::Env::new(), &cases, false);
        let message = match result {
            Ok(engine::Value::Bool(true)) => {
                out.status("trusted-example", &id, "passed");
                continue;
            }
            Ok(_) => "expected true, got false".into(),
            Err(d) => format!("{}: {}", d.code, d.message),
        };
        out.exit = out.exit.max(1);
        out.event(json!({"phase":"trusted-example","id":id,"status":"failed","detail":message,"start":t.body.start,"end":t.body.end,"file":path}));
    }
    Ok(())
}

fn checked_program(source: &str, cmd: &str) -> std::result::Result<syntax::Program, Diagnostic> {
    let mut p = syntax::parse(source)?;
    if cmd == "verify" {
        engine::typecheck(&mut p)?;
        p.require_non_generic_functions("project verification")?;
    } else if matches!(cmd, "check" | "test" | "lint" | "exhaustive" | "prove") {
        engine::typecheck(&mut p)?;
    } else {
        engine::validate(&mut p)?;
    }
    Ok(p)
}

fn run(cmd: &str, o: &Options, out: &mut Output) -> Result<()> {
    let path = o.path.as_deref();
    if cmd == "induction" {
        let file = path
            .filter(|p| !p.is_dir())
            .and_then(Path::to_str)
            .ok_or("expected one policy file")?;
        if let Some(source) = out.read_source(Path::new(file), file)? {
            induction::check(file, &source, out);
        } else {
            out.status("symbolic-induction", file, "blocked");
        }
        return Ok(());
    }
    if cmd == "init" {
        init(path.unwrap_or(Path::new(".")))?;
        out.status(cmd, "gilt.json", "passed");
        return Ok(());
    }
    if cmd == "explain" {
        let code = path
            .and_then(Path::to_str)
            .ok_or("expected a diagnostic code")?;
        let detail = match code {
            "missing-postcondition" => {
                "`fn same(x:u8)->u8 { x }` checks safety alone. Specify the result: `fn same(x:u8)->u8 ensures result == x; { x }`."
            }
            "trivial-postcondition" => "Replace `ensures true` with a condition on the result.",
            "implementation-comment" => {
                "Put the requirement in a contract or regression test. Preserve existing human notes."
            }
            "misplaced-documentation" => {
                "Put nonempty /// lines directly above a function or //! at the start of a module."
            }
            "comment-forbidden" => {
                "This project forbids all source comments, including documentation."
            }
            _ => return Err(format!("unknown diagnostic code: {code}").into()),
        };
        out.event(json!({"phase":cmd,"id":code,"status":"explained","detail":detail}));
        return Ok(());
    }
    let protected = cmd == "verify" && o.has("--cli-version");
    let mut protected_build = (protected && o.has("--out"))
        .then(|| build::plan(o))
        .transpose()?;
    let result = run_project(cmd, o, out, protected, &mut protected_build);
    if protected_build.is_some() {
        for (flag, phase) in [
            ("--require-replay", "certificate-replay"),
            ("--require-translation-validation", "executable-validation"),
        ] {
            out.status(
                phase,
                "protected",
                if o.has(flag) { "blocked" } else { "skipped" },
            );
        }
    }
    result
}

fn run_project(
    cmd: &str,
    o: &Options,
    out: &mut Output,
    protected: bool,
    protected_build: &mut Option<crate::build::Plan<'_>>,
) -> Result<()> {
    let path = o.path.as_deref();
    let verify = cmd == "verify";
    let test = cmd == "test" && o.has("--cli-version");
    let explicit = path.map(Path::canonicalize).transpose()?;
    let directory = explicit.as_deref().filter(|p| p.is_dir());
    let root = if let Some(dir) = directory.filter(|d| d.join("gilt.json").is_file()) {
        dir.to_owned()
    } else if let Some(file) = explicit.as_ref().filter(|p| p.is_file()) {
        discover(file.parent().unwrap())
            .ok()
            .unwrap_or_else(|| file.parent().unwrap().to_owned())
    } else {
        discover(directory.unwrap_or(&env::current_dir()?))?
    };
    let manifest = root.join("gilt.json");
    let mut files = BTreeSet::new();
    let mut lint = Lint::default();
    let mut deny = o.has("--deny-warnings");
    let mut contracts = BTreeMap::<String, Value>::new();
    let mut examples = None;
    let tree = o
        .get("--trusted-ref")
        .map(|revision| {
            git_text(
                &root,
                &[
                    "rev-parse",
                    "--verify",
                    "--end-of-options",
                    &format!("{revision}^{{tree}}"),
                ],
            )
        })
        .transpose()?;
    let tree = tree.as_deref().map(str::trim);
    if manifest.is_file() {
        let m = Manifest::parse(&protected_text(&root, Path::new("gilt.json"), tree)?)?;
        let trusted = root.join(&m.verify.contracts);
        lint = m.lint;
        if verify || test {
            examples = m.verify.examples;
        }
        let paths = if cmd == "bench" {
            m.benchmarks
        } else {
            m.sources
        };
        if verify || directory.is_some() || path.is_none() {
            for dir in paths {
                if dir.is_absolute()
                    || dir
                        .components()
                        .any(|c| matches!(c, std::path::Component::ParentDir))
                {
                    return Err("expected relative project paths".into());
                }
                if !root.join(&dir).exists() {
                    return Err(format!("missing source path: {}", dir.display()).into());
                }
                collect(&root, &root.join(dir), Some(&trusted), &mut files)?
            }
        }
        if verify || (cmd == "build" && (directory.is_some() || path.is_none())) {
            deny = m.verify.deny_warnings;
            if !trusted.is_file() {
                return Err("missing trusted project contracts".into());
            }
            contracts = serde_json::from_str(&protected_text(&root, &m.verify.contracts, tree)?)?;
            if let Some(tree) = tree {
                out.status("trusted-tree", tree, "selected")
            }
        }
        if let Some(p) = &explicit {
            if verify && !p.starts_with(&root) {
                return Err("selection outside project".into());
            }
            if !verify || !o.has("--changed-since") {
                files.retain(|file| file.starts_with(p))
            }
        }
    } else if verify || directory.is_some() {
        return Err("expected a gilt.json project".into());
    }
    if !verify && let Some(file) = explicit.as_ref().filter(|p| p.is_file()) {
        files.clear();
        collect(&root, file, None, &mut files)?;
    }
    if files.is_empty() {
        return Err("no matching scalar source files".into());
    }
    if path.is_some_and(Path::is_symlink) {
        return Err("expected a regular project path".into());
    }
    let full =
        path.is_none() || directory == Some(root.as_path()) || (verify && o.has("--changed-since"));
    if files.len() > 1 && o.has("--require-replay") {
        return Err("one replay certificate requires a single source".into());
    }
    let selection = Selection {
        root: &root,
        files: &files,
        full,
    };
    if test && let Some(input) = o.get("--examples") {
        let file = explicit
            .as_deref()
            .filter(|p| p.is_file())
            .ok_or("--examples requires a single source file")?;
        let name = selection.name(file)?;
        let input = Path::new(input);
        if input.is_symlink() || input.canonicalize()? == file {
            return Err("expected a separate example file".into());
        }
        let paths = examples.get_or_insert_with(BTreeMap::new);
        if paths.insert(name.to_owned(), input.to_owned()).is_some() {
            return Err("source already has configured examples".into());
        }
    }
    if (o.has("--cli-version") || cmd == "exhaustive")
        && let Some(policy) = versioned::policy(cmd)
    {
        let scope = if full {
            "project"
        } else if directory.is_some() {
            "selection"
        } else {
            "file"
        };
        out.status("scope", scope, "selected");
        policy.describe(o, out);
        if o.has("--allow-compatible") {
            out.status("contract-policy", "compatible", "selected");
        }
        for file in &files {
            let name = selection.name(file)?;
            out.status("source", name, "selected");
        }
    }
    if test {
        return versioned::examples::run(&selection, examples.as_ref(), o, out);
    }
    if cmd == "build" {
        let project = (directory.is_some() || path.is_none()).then_some(&contracts);
        return build::run(o, build::plan(o)?, &selection, project, None, out);
    }
    if verify {
        if !protected {
            out.status(
                "scope",
                if full { "project" } else { "selection" },
                "selected",
            );
        }
        selection.require_sources(
            contracts
                .keys()
                .chain(examples.iter().flat_map(|m| m.keys())),
            out,
        );
    }
    let all = lint.deny_comments || o.has("--deny-comments");
    let policy = all
        || lint.deny_implementation_comments
        || o.has("--deny-implementation-comments")
        || o.has("--reviewed-comments");
    if !verify && o.has("--changed-since") && !policy {
        return Err("--changed-since requires a comment policy".into());
    }
    let cache = root.join(".gilt");
    if cache.is_symlink() {
        return Err("unsafe .gilt directory".into());
    }
    let state = cache.join("failed.json");
    let mut previous: BTreeSet<String> = if o.has("--failed") {
        if !state.is_file() {
            return Err("no previous test run".into());
        }
        serde_json::from_slice(&fs::read(&state)?)?
    } else {
        BTreeSet::new()
    };
    let mut failed = BTreeSet::new();
    let mut edits = Vec::new();
    let mut selected = 0;
    let mut filtered = 0;
    let mut complete = true;
    let mut benchmarks = bench::Suite::new(o, cmd == "bench")?;
    let solver = symbolic::solver_path();
    let mut verifier = if o.has("--modular") {
        symbolic::Verifier::modular(&solver)
    } else {
        symbolic::Verifier::new(&solver)
    };
    let mut source_examples = versioned::examples::Counts::default();
    let mut independent = versioned::examples::Counts::default();
    let mut reviewed = BTreeMap::new();
    for file in &files {
        let name = selection.name(file)?;
        let Some(source) = out.read_source(file, name)? else {
            complete = false;
            continue;
        };
        if protected && o.has("--out") {
            let digest = baseline::hash(&source);
            out.event(json!({"phase":"reviewed-source","id":name,"status":"selected","source_sha256":digest,"trusted_tree":tree,"detail":format!("Source SHA-256: {digest}")}));
            reviewed.insert(file.clone(), digest);
        }
        let revision = o
            .get("--changed-since")
            .or_else(|| o.get("--reviewed-comments"))
            .map(|r| crate::comment_lint::original(file, r))
            .transpose()?;
        if verify || cmd == "fmt" {
            match syntax::format_with_hint(&source) {
                Err(d) => out.diagnostic(name, &source, &d, false),
                Ok((text, _)) if text == source => out.status("fmt", name, "passed"),
                Ok((text, _)) if syntax::format(&text).ok().as_ref() != Some(&text) => {
                    return Err("formatter is not idempotent".into());
                }
                Ok((text, _)) if o.has("--diff") => {
                    let diff = format!(
                        "--- {name}\n+++ {name}\n@@ -1,{} +1,{} @@\n-{}\n+{}",
                        source.lines().count(),
                        text.lines().count(),
                        source.lines().collect::<Vec<_>>().join("\n-"),
                        text.lines().collect::<Vec<_>>().join("\n+")
                    );
                    out.event(json!({"phase":"fmt","status":"different","id":name,"detail":diff}));
                }
                Ok((_, hint)) if verify || o.has("--check") => {
                    if let Some(d) = hint {
                        out.diagnostic(name, &source, &d, false);
                    }
                    out.status("fmt", name, "failed");
                }
                Ok((text, _)) => edits.push((file.clone(), text)),
            }
            if cmd == "fmt" {
                continue;
            }
        }
        let p = match checked_program(&source, cmd) {
            Ok(p) => p,
            Err(d) => {
                complete = false;
                out.diagnostic(name, &source, &d, false);
                out.status("types", name, "failed");
                if cmd == "exhaustive" {
                    out.status(cmd, name, "blocked");
                }
                if cmd == "prove" {
                    out.status("proof", name, "blocked");
                }
                if verify {
                    for phase in ["lint", "test", "proof"] {
                        out.status(phase, name, "blocked")
                    }
                }
                continue;
            }
        };
        if verify || matches!(cmd, "check" | "exhaustive" | "prove") {
            out.status("types", name, "passed")
        }
        if cmd == "prove" {
            versioned::prove(name, &source, &p, &mut verifier, out);
            continue;
        }
        if cmd == "exhaustive" {
            versioned::exhaustive(name, &source, &p, out);
            continue;
        }
        if cmd == "doc" {
            let docs = comments::collect(&source).map_err(|d| d.message)?;
            for d in docs.misplaced {
                out.diagnostic(name, &source, &d, false)
            }
            let render = |lines: &[String]| {
                lines
                    .iter()
                    .map(|s| s[3..].trim_start())
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            out.event(json!({"phase":"module","status":"documented","id":name,"detail":render(&docs.module)}));
            for f in &p.functions {
                if let Some(lines) = docs.declarations.get(&f.span.start) {
                    out.event(json!({"phase":"doc","status":"documented","id":format!("{name}::{}",f.name),"detail":render(lines)}));
                }
            }
        }
        if cmd == "lint" || verify {
            let warnings = engine::lint(&p);
            let mut errors = if policy {
                comments::violations(&source, revision.as_deref(), all).map_err(|d| d.message)?
            } else {
                comments::collect(&source).map_err(|d| d.message)?.misplaced
            };
            if o.has("--reviewed-comments") && !all {
                errors.extend(
                    comments::unreviewed(&source, revision.as_deref().unwrap())
                        .map_err(|d| d.message)?,
                );
            }
            for d in &warnings {
                out.diagnostic(name, &source, d, !deny)
            }
            for d in &errors {
                out.diagnostic(name, &source, d, false)
            }
            out.status(
                "lint",
                name,
                if errors.is_empty() && (!deny || warnings.is_empty()) {
                    "passed"
                } else {
                    "failed"
                },
            );
        }
        if verify {
            if protected {
                if p.tests.is_empty() {
                    out.status("missing-source-examples", name, "failed");
                }
                source_examples.evaluate(&p, (name, &source), None, o, out);
            } else {
                run_examples(&p, name, &source, out);
            }
            if let Some(path) = examples.as_ref().and_then(|paths| paths.get(name)) {
                selection.example(file, path, false)?;
                let text = match gilt::decode_source(protected_bytes(&root, path, tree)?) {
                    Ok(text) => text,
                    Err(error) => {
                        out.diagnostic(
                            path.to_str().ok_or("expected UTF-8 path")?,
                            &error.prefix,
                            &error.diagnostic,
                            false,
                        );
                        return Err(format!("invalid trusted examples: {}", path.display()).into());
                    }
                };
                if protected {
                    independent.evaluate_file(path, &text, &p, (name, &source), o, out)?;
                } else {
                    trusted_examples(path, &text, name, &p, out)?;
                }
            } else if protected || examples.is_some() {
                out.status("missing-trusted-examples", name, "failed")
            }
            let Some(snapshot) = contracts.get(name) else {
                out.status("missing-contract", name, "failed");
                out.status("proof", name, "blocked");
                continue;
            };
            if protected {
                versioned::review::check(
                    (&root, tree.ok_or("verification requires a trusted tree")?),
                    (name, &source),
                    &p,
                    snapshot,
                    o,
                    &mut verifier,
                    out,
                )?;
                continue;
            }
            let proof = verifier
                .prove_functions(&source, Some(&snapshot.to_string()))
                .report;
            let incomplete = proof.diagnostics.iter().any(solver_incomplete);
            for f in proof.functions {
                out.status("function", &format!("{name}::{}", f.name), f.status)
            }
            for d in &proof.diagnostics {
                out.diagnostic(name, &source, d, false)
            }
            out.status(
                "proof",
                name,
                if incomplete { "unknown" } else { proof.status },
            );
        }
        if !matches!(cmd, "test" | "bench") {
            continue;
        }
        for t in &p.tests {
            let id = format!("{name}::{}", t.name);
            if o.get("--filter").is_some_and(|s| !id.contains(s))
                || o.get("--exact").is_some_and(|s| s != id)
                || (o.has("--failed") && !previous.remove(&id))
            {
                filtered += 1;
                continue;
            }
            selected += 1;
            if o.has("--list") {
                out.status(cmd, &id, "listed");
                continue;
            }
            if !example(&p, t, name, &source, out) {
                failed.insert(id);
                continue;
            }
            if cmd == "bench" {
                benchmarks.measure(&id, &source, &p, t, out)?
            } else {
                let mut row = json!({"phase":"test","id":id,"status":"passed"});
                if o.has("--show-output") {
                    row["detail"] = json!(&source[t.body.start..t.body.end])
                }
                out.event(row)
            }
        }
    }
    if out.exit == 0 {
        for (file, text) in edits {
            replace(&file, text.as_bytes())?;
            out.status(
                "fmt",
                file.strip_prefix(&root)?.to_str().unwrap(),
                "formatted",
            )
        }
    }
    if matches!(cmd, "test" | "bench") {
        for id in &previous {
            out.status("removed", id, "failed")
        }
        if selected == 0
            && (cmd == "bench" || o.has("--exact") || o.has("--filter") || o.has("--failed"))
        {
            out.status(cmd, "no matching workloads", "failed")
        }
        out.event(json!({"phase":"selection","id":cmd,"status":"counted","selected":selected,"filtered":filtered,"detail":format!("{selected} selected, {filtered} filtered out")}));
        if cmd == "test" && complete && !o.has("--list") && selected > 0 && previous.is_empty() {
            fs::create_dir_all(cache)?;
            replace(&state, &serde_json::to_vec(&failed)?)?;
        }
        if cmd == "bench" && out.exit == 0 {
            benchmarks.finish(o)?
        }
    }
    if protected {
        source_examples.report("source", out);
        independent.report("independent", out);
        if out.exit == 0
            && let Some(plan) = protected_build.take()
        {
            return build::run(
                o,
                plan,
                &selection,
                Some(&contracts),
                Some((tree.unwrap(), &reviewed)),
                out,
            );
        }
    }
    Ok(())
}

fn example(
    p: &syntax::Program,
    t: &syntax::Test,
    name: &str,
    source: &str,
    out: &mut Output,
) -> bool {
    let Some(d) = example_error(p, t) else {
        return true;
    };
    out.diagnostic(name, source, &d, false);
    out.status("test", &format!("{name}::{}", t.name), "failed");
    false
}

fn example_error(p: &syntax::Program, t: &syntax::Test) -> Option<Diagnostic> {
    example_result(t, engine::eval(&t.body, &engine::Env::new(), p, false))
}
fn example_result(
    t: &syntax::Test,
    result: std::result::Result<engine::Value, Diagnostic>,
) -> Option<Diagnostic> {
    Some(match result {
        Ok(engine::Value::Bool(true)) => return None,
        Ok(_) => Diagnostic::new(
            "test-failed",
            format!("test `{}` expected true, got false", t.name),
            t.body.start,
            t.body.end,
        ),
        Err(d) => d,
    })
}

fn run_examples(p: &syntax::Program, name: &str, source: &str, out: &mut Output) {
    let mut count = 0;
    for t in &p.tests {
        if example(p, t, name, source, out) {
            count += 1
        }
    }
    out.event(json!({"phase":"test","id":name,"status":if count==p.tests.len(){"passed"}else{"failed"},"count":count}));
}

pub fn dispatch(args: &[String]) -> Option<ExitCode> {
    let first = args.first()?.as_str();
    if args
        .iter()
        .any(|arg| arg == "--cli-version" || arg.starts_with("--cli-version="))
    {
        return Some(versioned::dispatch(args));
    }
    let help = first == "help" || args.get(1).is_some_and(|a| a == "--help");
    let name = if first == "help" {
        args.get(1)?.as_str()
    } else {
        first
    };
    let json = args.iter().any(|s| s == "--json");
    if help && (name == "--json" || COMMANDS.iter().any(|c| c.0 == name)) {
        let items:Vec<_>=COMMANDS.iter().filter(|c|name=="--json"||c.0==name).map(|(command,options,description)|json!({"command":command,"options":options,"description":description})).collect();
        if json {
            println!(
                "{}",
                json!({"schema_version":2,"commands":items,"common":["--edition 1","--json","--jsonl"],"defaults":{"edition":1,"target":"interpreter","samples":30,"warmups":5},"legacy_file_schema":1})
            )
        } else {
            for row in items {
                println!(
                    "gilt {name} [path] {} [--json | --jsonl]\n{}",
                    row["options"].as_str().unwrap(),
                    row["description"].as_str().unwrap()
                )
            }
            if !matches!(name, "exhaustive" | "induction") {
                println!(
                    "Explicit file commands retain legacy behavior unless you select --edition 1 or a new option."
                );
            }
        }
        return Some(ExitCode::SUCCESS);
    }
    let (_, allowed, _) = COMMANDS.iter().find(|c| c.0 == first)?;
    let legacy = args
        .get(1)
        .is_some_and(|a| !a.starts_with('-') && !Path::new(a).is_dir());
    if legacy
        && !matches!(
            first,
            "init" | "verify" | "doc" | "explain" | "exhaustive" | "induction"
        )
        && args[2..]
            .iter()
            .all(|s| matches!(s.as_str(), "--json" | "--check"))
    {
        return None;
    }
    if first == "lint"
        && args.iter().any(|s| {
            matches!(
                s.as_str(),
                "--deny-comments" | "--deny-implementation-comments"
            )
        })
        && !args.iter().any(|s| {
            matches!(
                s.as_str(),
                "--edition" | "--jsonl" | "--deny-warnings" | "--reviewed-comments"
            )
        })
        && args.iter().zip(&args[1..]).any(|(previous, s)| {
            let path = Path::new(s);
            previous != "--changed-since"
                && (path.is_file() || (!path.is_dir() && gilt::validate_source_path(path).is_err()))
        })
    {
        return None;
    }
    Some(report(args, first, |out| {
        let opts = Options::parse(&args[1..], allowed)?;
        opts.validate_sources(first)?;
        run(first, &opts, out)
    }))
}

fn report(
    args: &[String],
    first: &str,
    execute: impl FnOnce(&mut Output) -> Result<()>,
) -> ExitCode {
    let json = args.iter().any(|s| s == "--json");
    let stream = args.iter().any(|s| s == "--jsonl") && !json;
    let mut out = Output {
        stream,
        human: !json && !stream,
        ..Default::default()
    };
    if let Err(e) = execute(&mut out) {
        out.exit = if e.is::<std::io::Error>() { 3 } else { 2 };
        out.event(json!({"phase":"command","id":first,"status":"error","detail":e.to_string()}));
    }
    let status = ["passed", "failed", "invalid", "incomplete"][out.exit as usize];
    if out.human {
        println!("{first}: {status}");
    } else {
        let mut summary = json!({"schema_version":2,"event":"summary","command":first,"exit":out.exit,"status":status,"rerun":["gilt"]});
        summary["rerun"]
            .as_array_mut()
            .unwrap()
            .extend(args.iter().map(|s| json!(s)));
        if !stream {
            summary["results"] = json!(out.rows)
        }
        println!("{summary}");
    }
    ExitCode::from(out.exit)
}
