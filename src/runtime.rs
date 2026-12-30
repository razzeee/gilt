use crate::{
    Diagnostic,
    syntax::{Token, tokenize},
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display};
use std::rc::Rc;

mod binding;
pub use binding::NativeLibrary;
pub mod bounded;
mod emitter;
mod lists;
pub mod packages;
mod proof;
mod review;
mod store;
mod tasks;
mod tcp;
pub use emitter::{DIRECT_ABI, darwin_x86_64, direct, direct_runtime};

enum Expr {
    Package(usize, Vec<Expr>),
    Transfer(String, String),
    Number(u64),
    Var(String),
    Index(String, Box<Expr>, usize),
    BufferIndex(String, Box<Expr>),
    ListField(String, Box<Expr>, usize, usize, lists::Field),
    BufferSize(String, &'static str),
    Refusal(usize),
    Offset(Box<Expr>, String, Box<IndexSite>),
    Arg(Box<Expr>, std::ops::Range<usize>),
    Call(String, Box<Expr>, Option<String>),
    Binary(String, Box<Expr>, Box<Expr>, std::ops::Range<usize>),
    Length,
    Json(String),
}

struct IndexSite {
    span: std::ops::Range<usize>,
    value: String,
    bound: IndexBound,
}

#[derive(Clone, Copy)]
enum IndexBound {
    Slice,
    Buffer,
    Bytes(usize),
}

impl Expr {
    fn is_string_key(&self) -> bool {
        matches!(self, Self::ListField(.., lists::Field::String))
    }
}

impl Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_c(f, None)
    }
}

struct Recorded<'a>(&'a Expr, Option<&'a BTreeSet<String>>);

impl Display for Recorded<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.write_c(f, self.1)
    }
}

impl Expr {
    fn write_c<'a>(
        &'a self,
        f: &mut fmt::Formatter<'_>,
        inputs: Option<&'a BTreeSet<String>>,
    ) -> fmt::Result {
        let nested = |e: &'a Expr| Recorded(e, inputs);
        match self {
            Self::Package(id, args) => {
                write!(f, "package_{id}(")?;
                for (i, arg) in args.iter().enumerate() {
                    if i != 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{}", nested(arg))?;
                }
                f.write_str(")")
            }
            Self::Transfer(name, field) => write!(f, "v_{name}.t_{field}"),
            Self::Number(n) => write!(f, "{n}ULL"),
            Self::Var(n) if inputs.is_some_and(|vars| vars.contains(n)) => {
                write!(f, "scalar_input(range_recording,&provenance_{n},v_{n})")
            }
            Self::Var(n) => write!(f, "v_{n}"),
            Self::Index(n, i, _) | Self::BufferIndex(n, i) => match &**i {
                Self::Offset(_, name, _) => write!(f, "v_{name}[{}]", nested(i)),
                _ => match self {
                    Self::Index(_, _, len) => write!(f, "v_{n}[checked({},{len})]", nested(i)),
                    _ => write!(f, "v_{n}[checked({},len_{n})]", nested(i)),
                },
            },
            Self::ListField(n, i, stride, offset, kind) => {
                write!(f, "list_field(v_{n},")?;
                match &**i {
                    Self::Offset(..) => write!(f, "{}", nested(i))?,
                    _ => write!(f, "checked({},len_{n})", nested(i))?,
                }
                write!(f, "*{stride}+{offset},{})", kind.width())
            }
            Self::BufferSize(n, field) => write!(f, "{field}_{n}"),
            Self::Refusal(at) => write!(f, "((U)refusal_{at})"),
            Self::Offset(_, name, site) => {
                let (base, limit, root, borrow, inputs) = match site.bound {
                    IndexBound::Slice => (
                        format!("start_{name}+"),
                        format!("count_{name}"),
                        format!("root_{name}"),
                        format!("borrow_{name}"),
                        format!("&inputs_{name}"),
                    ),
                    IndexBound::Buffer => (
                        String::new(),
                        format!("len_{name}"),
                        "NULL".into(),
                        "0".into(),
                        "NULL".into(),
                    ),
                    IndexBound::Bytes(n) => (
                        String::new(),
                        n.to_string(),
                        "NULL".into(),
                        "0".into(),
                        "NULL".into(),
                    ),
                };
                write!(
                    f,
                    "({base}checked_index({}, {limit}, \"{name}\", {}, {}, {root}, {borrow}, {inputs}))",
                    site.value, site.span.start, site.span.end
                )
            }
            Self::Arg(a, _) => {
                write!(f, "arg({},range_recording)", nested(a))
            }
            Self::Call(op, a, None) => write!(f, "{op}({})", nested(a)),
            Self::Call(op, a, Some(text)) => write!(f, "{op}({},{})", nested(a), c_string(text)),
            Self::Length => f.write_str("length"),
            Self::Json(field) => write!(f, "((U)doc.{field})"),
            Self::Binary(op, lhs, rhs, _) => {
                let (lhs, rhs) = (nested(lhs), nested(rhs));
                match op.as_str() {
                    "+" => write!(f, "add({lhs},{rhs})"),
                    "-" => write!(f, "sub({lhs},{rhs})"),
                    "*" => write!(f, "mul({lhs},{rhs})"),
                    "wrapping_add" => write!(f, "((U)({lhs})+(U)({rhs}))"),
                    "/" | "%" => write!(f, "({lhs}{op}nonzero({rhs}))"),
                    _ => write!(f, "((U)({lhs}{op}{rhs}))"),
                }
            }
        }
    }
}

#[derive(Default)]
struct Services {
    imports: Vec<&'static str>,
    legacy: BTreeSet<&'static str>,
    transfers: BTreeMap<&'static str, (usize, &'static str)>,
    clock_call: Option<usize>,
    list_io: Option<(usize, usize)>,
}

struct Block {
    services: Services,
    helpers: Vec<Block>,
    output_call: Option<(usize, bool)>,
    code: String,
    steps: Vec<(usize, Step)>,
}

struct Invariant {
    at: usize,
    range: Option<(String, Expr)>,
    condition: Expr,
}

enum Step {
    Service(&'static str, std::ops::Range<usize>),
    Call(usize),
    Return,
    Init(String, Expr),
    Array(String, usize, bool),
    Buffer,
    Storage(Box<Storage>),
    ReassignSlice,
    Assign(Expr, Expr, bool),
    Slice(Box<Slice>, Block),
    Assert(Expr),
    Output(Expr, Output),
    Text(String, Output),
    EmitByte(Expr),
    Lines(u64, Block),
    File,
    Task,
    If(Expr, Block, Option<Block>),
    Loop(Expr, Vec<Invariant>, Option<Expr>, Block),
}

enum Storage {
    Budget(Expr),
    Create(String, Expr, Expr, Block, Block),
    Move(String, String, bool),
    Grow(String, Expr, bool, Block, Block),
}

enum Output {
    Print,
    Write,
    Hex,
}

fn c_string(text: &str) -> String {
    let bytes = text
        .bytes()
        .map(|b| format!("\\x{b:02x}"))
        .collect::<String>();
    format!("\"{bytes}\"")
}

struct Slice {
    name: String,
    owner: String,
    at: usize,
    choice: Option<(Expr, Box<Slice>)>,
    start: Expr,
    count: Expr,
    capacity: usize,
    branch: String,
    disjoint: Vec<(String, String, String)>,
}

#[derive(Clone)]
struct View {
    origins: Vec<Origin>,
    pending_ranges: PendingRanges,
    element: Option<String>,
    available: BTreeSet<String>,
    shared: bool,
    capacity: usize,
    last_use: usize,
}

#[derive(Clone, Default)]
struct PendingRanges {
    latest: usize,
    words: Rc<Vec<u64>>,
}

impl PendingRanges {
    fn insert(&mut self, id: usize, at: usize) {
        self.latest = self.latest.max(at);
        let words = Rc::make_mut(&mut self.words);
        if words.len() <= id / 64 {
            words.resize(id / 64 + 1, 0);
        }
        words[id / 64] |= 1 << (id % 64);
    }

    fn join(&mut self, other: &Self) -> bool {
        if Rc::ptr_eq(&self.words, &other.words) || other.words.is_empty() {
            return false;
        }
        if self.words.is_empty() {
            self.clone_from(other);
            return true;
        }
        self.latest = self.latest.max(other.latest);
        let words = Rc::make_mut(&mut self.words);
        words.resize(words.len().max(other.words.len()), 0);
        let mut changed = false;
        for (word, incoming) in words.iter_mut().zip(other.words.iter()) {
            changed |= *word & incoming != *incoming;
            *word |= incoming;
        }
        changed
    }
}

#[derive(Clone)]
struct Origin {
    selection: Option<(Selector, bool)>,
    owner: String,
    owner_at: usize,
    roots: BTreeSet<String>,
    bounds: Option<(u64, u64)>,
    borrow: usize,
    owner_access: Option<OwnerAccess>,
}

#[derive(Clone, PartialEq)]
enum Selector {
    Scalar(String),
    Argument(u64),
}

impl Selector {
    fn of(expr: &Expr) -> Option<Self> {
        match expr {
            Expr::Var(name) => Some(Self::Scalar(name.clone())),
            Expr::Arg(index, _) => match **index {
                Expr::Number(i) => Some(Self::Argument(i)),
                _ => None,
            },
            _ => None,
        }
    }
}

enum BorrowFlow {
    Bind(usize),
    Branch(Vec<Self>, Vec<Self>),
    Loop(Rc<[Self]>),
}

struct BorrowSite<'a> {
    view: &'a str,
    nonconflicting_parents: Vec<Option<&'a str>>,
}

type DisjointRequirements<'a> = BTreeSet<BTreeSet<&'a str>>;

#[derive(Clone)]
struct SafePaths<'a>(Vec<DisjointRequirements<'a>>);

impl<'a> SafePaths<'a> {
    fn join(&mut self, other: Self) {
        if let ([left], [right]) = (self.0.as_mut_slice(), other.0.as_slice()) {
            let mut a = left.difference(right);
            let mut b = right.difference(left);
            if let (Some(x), Some(y), None, None) = (a.next(), b.next(), a.next(), b.next()) {
                let alternatives = x.union(y).copied().collect();
                left.retain(|group| right.contains(group));
                left.insert(alternatives);
                return;
            }
        }
        for path in other.0 {
            self.insert(path);
        }
    }

    fn insert(&mut self, path: DisjointRequirements<'a>) -> bool {
        if self.0.iter().any(|known| known.is_subset(&path)) {
            return false;
        }
        self.0.retain(|known| !path.is_subset(known));
        self.0.push(path);
        true
    }

    fn before_binding(self, site: &BorrowSite<'a>) -> Self {
        let mut paths = Self(Vec::new());
        'path: for path in self.0 {
            let mut required = BTreeSet::new();
            for mut alternatives in path {
                if alternatives.remove(site.view) {
                    if site.nonconflicting_parents.contains(&None) {
                        continue;
                    }
                    alternatives.extend(site.nonconflicting_parents.iter().flatten().copied());
                    if alternatives.is_empty() {
                        continue 'path;
                    }
                }
                required.insert(alternatives);
            }
            paths.insert(required);
        }
        paths
    }
}

impl BorrowFlow {
    fn before<'a>(
        steps: &[Self],
        sites: &BTreeMap<usize, BorrowSite<'a>>,
        mut paths: SafePaths<'a>,
    ) -> SafePaths<'a> {
        for step in steps.iter().rev() {
            if paths.0.is_empty() || paths.0[0].is_empty() {
                break;
            }
            match step {
                Self::Bind(at) => {
                    if let Some(site) = sites.get(at) {
                        paths = paths.before_binding(site);
                    }
                }
                Self::Branch(yes, no) => {
                    let other = Self::before(yes, sites, paths.clone());
                    paths = Self::before(no, sites, paths);
                    paths.join(other);
                }
                Self::Loop(body) => {
                    let mut pending = paths.clone();
                    while !pending.0.is_empty() {
                        let previous = Self::before(body, sites, pending);
                        pending = SafePaths(Vec::new());
                        for path in previous.0 {
                            if paths.insert(path.clone()) {
                                pending.0.push(path);
                            }
                        }
                    }
                }
            }
        }
        paths
    }

    fn unavoidable(
        steps: &[Self],
        sites: &BTreeMap<usize, BorrowSite<'_>>,
        live: &BTreeSet<&str>,
    ) -> bool {
        let required = live.iter().map(|&name| BTreeSet::from([name])).collect();
        let paths = Self::before(steps, sites, SafePaths(vec![required]));
        paths.0.is_empty()
    }
}

#[derive(Clone, Copy)]
enum Access {
    Read,
    Write,
    Reassign,
    Move,
    Resize,
    Suspend(usize),
}

#[derive(Clone, Copy)]
struct OwnerAccess {
    at: usize,
    action: Access,
    branch: Option<usize>,
}

impl View {
    fn roots(&self) -> impl Iterator<Item = &String> {
        self.origins.iter().flat_map(|o| &o.roots)
    }

    fn join(&mut self, other: &Self) -> bool {
        let mut changed = self.capacity < other.capacity;
        changed |= self.pending_ranges.join(&other.pending_ranges);
        self.capacity = self.capacity.max(other.capacity);
        self.last_use = self.last_use.max(other.last_use);
        for origin in &other.origins {
            if let Some(existing) = self.origins.iter_mut().find(|o| {
                o.borrow == origin.borrow
                    && o.owner == origin.owner
                    && o.bounds == origin.bounds
                    && o.selection == origin.selection
            }) {
                changed |= existing.owner_access.is_none() && origin.owner_access.is_some();
                existing.owner_access = existing.owner_access.or(origin.owner_access);
                let count = existing.roots.len();
                existing.roots.extend(origin.roots.iter().cloned());
                changed |= existing.roots.len() != count;
            } else {
                self.origins.push(origin.clone());
                changed = true;
            }
        }
        changed
    }

    fn check_use(&self, name: &str, repeated: bool, branch: Option<usize>) -> Parsed<()> {
        let Some((origin, access)) = self.origins.iter().find_map(|o| Some((o, o.owner_access?)))
        else {
            return Ok(());
        };
        let OwnerAccess {
            at,
            action,
            branch: access_branch,
        } = access;
        let kind = if self.shared { "shared" } else { "exclusive" };
        let owner_end = at + origin.owner.len();
        let (action, end) = match action {
            Access::Read => ("read from", owner_end),
            Access::Write => ("write to", owner_end),
            Access::Reassign => ("reassign", owner_end),
            Access::Move => ("move", owner_end),
            Access::Resize => ("resize", owner_end),
            Access::Suspend(end) => ("suspend while borrowing", end),
        };
        let mut context = String::new();
        if repeated {
            context.push_str(" on the next loop iteration");
        }
        if let Some(start) = access_branch.or(branch) {
            context += &format!(" (branch at byte {start})");
        }
        for root in &origin.roots {
            if root != &origin.owner {
                context += &format!(" (buffer `{root}`)");
            }
        }
        Err(Diagnostic::new(
            "runtime",
            format!(
                "cannot {action} `{}`: {kind} slice `{name}` borrowed at byte {} is used again at byte {}{context}",
                origin.owner, origin.borrow, self.last_use
            ),
            at,
            end,
        ))
    }
}

struct RangeUse {
    reader: String,
    at: usize,
    branch: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum StdinFormat {
    Bytes,
    Utf8,
}

struct Parser<'a> {
    package_calls: Option<&'a BTreeMap<String, (usize, usize)>>,
    services: Services,
    stdin_format: Option<StdinFormat>,
    transfers: BTreeMap<String, &'static str>,
    helper_ids: BTreeMap<String, usize>,
    helpers: Vec<Block>,
    in_helper: bool,
    output_call: Option<(usize, bool)>,
    wall_clock: bool,
    monotonic_clock: bool,
    serial_http: bool,
    emitter: bool,
    tokens: Vec<Token<'a>>,
    i: usize,
    vars: BTreeMap<String, usize>,
    deadlines: BTreeSet<String>,
    bytes: BTreeSet<String>,
    budget: bool,
    refusal: Option<usize>,
    buffers: Vec<String>,
    records: BTreeMap<String, lists::Record>,
    string_keys: BTreeMap<String, usize>,
    lists: BTreeMap<String, lists::Collection>,
    snapshots: BTreeMap<String, String>,
    moved: BTreeMap<String, usize>,
    views: BTreeMap<String, View>,
    borrow_flow: Vec<BorrowFlow>,
    loop_bodies: BTreeMap<usize, Rc<[BorrowFlow]>>,
    scalar_inputs: BTreeSet<String>,
    record_inputs: bool,
    loop_origins: BTreeMap<usize, BTreeMap<String, View>>,
    range_ids: BTreeMap<(usize, String), usize>,
    range_uses: Vec<Vec<RangeUse>>,
    overlap: Option<Diagnostic>,
    recheck: bool,
    reachable: bool,
    branch: Option<usize>,
    lines: bool,
    uses_files: bool,
    walking: bool,
    parallel: bool,
    captured: Option<BTreeSet<String>>,
    regex: bool,
    document: bool,
    json: bool,
    uses_json: bool,
    depth: usize,
    tasks: tasks::Tasks,
}

type Parsed<T> = Result<T, Diagnostic>;

pub fn emit(source: &str) -> Parsed<String> {
    Ok(parse(source)?.code)
}

pub struct Compilation {
    pub binding: Option<NativeLibrary>,
    pub code: String,
    pub imports: Vec<&'static str>,
    pub required_services: Vec<&'static str>,
    pub proof: Option<serde_json::Value>,
}

impl Block {
    fn required_services(&self) -> Vec<&'static str> {
        let mut services = self
            .services
            .transfers
            .keys()
            .copied()
            .collect::<BTreeSet<_>>();
        services.extend(self.services.legacy.iter().copied());
        if self.services.clock_call.is_some() {
            services.insert("clock");
        }
        if self.output_call.is_some() {
            services.insert("stdout");
        }
        services.into_iter().collect()
    }
    fn check_service_target(&self, target: &str) -> Parsed<()> {
        if let Some(&(at, module)) = self.services.transfers.values().min() {
            return Err(Diagnostic::new(
                "runtime-target",
                format!("`{target}` cannot use std.v1.{module}; use the native C backend"),
                at,
                at + module.len(),
            ));
        }
        if let Some((start, end)) = self.services.list_io {
            return Err(Diagnostic::new(
                "runtime-target",
                format!("`{target}` cannot exchange nested lists; use the native C backend"),
                start,
                end,
            ));
        }
        if let Some(at) = self.services.clock_call {
            return Err(Diagnostic::new(
                "runtime-target",
                format!("`{target}` cannot use std.v1.clock; use the native C backend"),
                at,
                at + "clock".len(),
            ));
        }
        if let Some((at, helper)) = self.output_call {
            let message = if target == "direct" {
                if !helper {
                    return Ok(());
                }
                "`direct` cannot call runtime helpers; use the native C backend".to_owned()
            } else {
                format!(
                    "`{target}` cannot check std.v1.output at startup; use the native C backend"
                )
            };
            return Err(Diagnostic::new(
                "runtime-target",
                message,
                at,
                at + "output".len(),
            ));
        }
        Ok(())
    }
}

fn service_path(name: &str) -> Option<&'static str> {
    Some(match name {
        "store" => "std.v1.store",
        "output" => "std.v1.output",
        "clock" => "std.v1.clock",
        "stream" => "std.v1.stream",
        "file" => "std.v1.file",
        "http" => "std.v1.http",
        "tcp" => "std.v1.tcp",
        _ => return None,
    })
}

pub use unsupported_services as unsupported_output;

pub fn unsupported_services(source: &str, target: &str) -> Option<Diagnostic> {
    if target == "c" || !source.contains("program") {
        return None;
    }
    parse(source).ok()?.check_service_target(target).err()
}

pub fn compile(source: &str, verify: bool, reviewed: Option<&str>) -> Parsed<Compilation> {
    let (program, proof) = if verify || reviewed.is_some() {
        let (program, report) = verified(source, reviewed)?;
        (program, Some(report))
    } else {
        (parse(source)?, None)
    };
    Ok(Compilation {
        binding: None,
        required_services: program.required_services(),
        code: program.code,
        imports: program.services.imports,
        proof,
    })
}

pub fn verify(source: &str) -> Parsed<(String, serde_json::Value)> {
    verified(source, None).map(|(program, report)| (program.code, report))
}

fn protected_tokens<'a>(source: &'a str, program: &Block) -> Parsed<Vec<Token<'a>>> {
    fn assignments(block: &Block, starts: &mut BTreeSet<usize>) {
        for (start, step) in &block.steps {
            match step {
                Step::Assign(..) => {
                    starts.insert(*start);
                }
                Step::Loop(_, _, _, body) | Step::Slice(_, body) => assignments(body, starts),
                Step::If(_, yes, no) => {
                    assignments(yes, starts);
                    if let Some(no) = no {
                        assignments(no, starts);
                    }
                }
                _ => {}
            }
        }
    }
    let mut starts = BTreeSet::new();
    assignments(program, &mut starts);
    review::protect_selection(program, &mut starts);
    let mut tokens = tokenize(source, false, true)?;
    for start in starts {
        let index = tokens.partition_point(|t| t.start < start);
        let statement = &mut tokens[index..];
        let end = statement.iter().position(|t| t.text == ";").unwrap();
        let eq = statement[..end].iter().position(|t| t.text == "=").unwrap();
        let rhs = &mut statement[eq + 1..end];
        if !rhs.iter().any(|t| t.text == "arg") {
            for t in rhs {
                t.text = "";
            }
        }
    }
    tokens.retain(|t| !t.text.is_empty() || t.start == source.len());
    Ok(tokens)
}

pub fn verify_against(source: &str, reviewed: &str) -> Parsed<(String, serde_json::Value)> {
    verified(source, Some(reviewed)).map(|(program, report)| (program.code, report))
}

fn operation_at(source: &str, start: usize) -> &str {
    let rest = &source[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    &rest[..end]
}

fn verified(source: &str, reviewed: Option<&str>) -> Parsed<(Block, serde_json::Value)> {
    let program = match reviewed {
        Some(reference) => reviewed_program(source, reference)?,
        None => parse(source)?,
    };
    let mut report = proof::verify(&program).map_err(|mut error| {
        if error.start != 0 && error.end == error.start + 1 {
            error.end = error.start + operation_at(source, error.start).len().max(1);
        }
        error
    })?;
    if let Some(reference) = reviewed {
        report["baseline_sha256"] = crate::baseline::hash(reference).into();
    }
    Ok((program, report))
}

fn reviewed_program(source: &str, reviewed: &str) -> Parsed<Block> {
    let reference = parse(reviewed).map_err(|d| {
        Diagnostic::new(
            "baseline-invalid",
            format!(
                "invalid runtime baseline at byte {}: {}",
                d.start, d.message
            ),
            0,
            0,
        )
    })?;
    let program = parse(source)?;
    let expected = protected_tokens(reviewed, &reference)?;
    let actual = protected_tokens(source, &program)?;
    for (a, b) in actual.iter().zip(&expected) {
        if a.text != b.text {
            return Err(Diagnostic::new(
                "contract-changed",
                "runtime baseline permits changes only to assignment values independent of inputs and slice selection; restore the reviewed program structure and contracts",
                a.start,
                a.start + a.text.len(),
            ));
        }
    }
    Ok(program)
}

fn parse(source: &str) -> Parsed<Block> {
    parse_program(source, false)
}

fn parse_program(source: &str, emitter: bool) -> Parsed<Block> {
    parse_linked(source, emitter, None, String::new())
}

fn parse_linked(
    source: &str,
    emitter: bool,
    calls: Option<&BTreeMap<String, (usize, usize)>>,
    definitions: String,
) -> Parsed<Block> {
    let mut tokens = tokenize(source, false, true)?;
    let mut loop_origins = BTreeMap::new();
    let mut range_ids = BTreeMap::new();
    let mut loop_bodies = BTreeMap::new();
    let mut range_uses = Vec::new();
    loop {
        let mut p = parser(tokens, emitter, calls);
        p.loop_origins = loop_origins;
        p.loop_bodies = loop_bodies;
        p.range_ids = range_ids;
        p.range_uses = range_uses;
        p.expect("program")?;
        let body = p.block()?;
        p.expect("")?;
        if !p.recheck {
            if let Some(error) = p.overlap {
                return Err(error);
            }
            return Ok(emit_program(p, body, definitions));
        }
        tokens = p.tokens;
        loop_origins = p.loop_origins;
        loop_bodies = p.loop_bodies;
        range_ids = p.range_ids;
        range_uses = p.range_uses;
    }
}

fn parser<'a>(
    tokens: Vec<Token<'a>>,
    emitter: bool,
    package_calls: Option<&'a BTreeMap<String, (usize, usize)>>,
) -> Parser<'a> {
    let record_inputs = tokens
        .iter()
        .any(|t| matches!(t.text, "slice" | "buffer" | "bytes"))
        && tokens.iter().any(|t| t.text == "arg");
    Parser {
        package_calls,
        services: Services::default(),
        stdin_format: None,
        transfers: BTreeMap::new(),
        helper_ids: BTreeMap::new(),
        helpers: Vec::new(),
        in_helper: false,
        output_call: None,
        wall_clock: false,
        monotonic_clock: false,
        serial_http: false,
        emitter,
        tokens,
        i: 0,
        vars: BTreeMap::new(),
        deadlines: BTreeSet::new(),
        bytes: BTreeSet::new(),
        budget: false,
        refusal: None,
        buffers: Vec::new(),
        records: BTreeMap::new(),
        string_keys: BTreeMap::new(),
        lists: BTreeMap::new(),
        snapshots: BTreeMap::new(),
        moved: BTreeMap::new(),
        views: BTreeMap::new(),
        borrow_flow: Vec::new(),
        loop_bodies: BTreeMap::new(),
        scalar_inputs: BTreeSet::new(),
        record_inputs,
        loop_origins: BTreeMap::new(),
        range_ids: BTreeMap::new(),
        range_uses: Vec::new(),
        overlap: None,
        recheck: false,
        reachable: true,
        branch: None,
        lines: false,
        uses_files: false,
        walking: false,
        parallel: false,
        captured: None,
        regex: false,
        document: false,
        json: false,
        uses_json: false,
        depth: 0,
        tasks: tasks::Tasks::default(),
    }
}

fn emit_program(mut p: Parser<'_>, mut body: Block, mut definitions: String) -> Block {
    let regex = if p.regex { "#define GILT_REGEX\n" } else { "" };
    let mut runtime = include_str!("runtime.c").to_owned();
    let http = body.services.transfers.contains_key("http");
    let store = body.services.transfers.contains_key("store");
    let tcp = body.services.transfers.contains_key("tcp");
    if http
        || store
        || tcp
        || !definitions.is_empty()
        || p.uses_json
        || !p.helpers.is_empty()
        || p.tasks.used
        || body.services.list_io.is_some()
        || !p.string_keys.is_empty()
    {
        if store {
            definitions.push_str(include_str!("runtime/store.c"));
        }
        if tcp {
            definitions.push_str(include_str!("runtime/tcp.c"));
        }
        if http {
            definitions.push_str(include_str!("runtime/http.c"));
        }
        if !p.string_keys.is_empty() {
            definitions += &lists::string_key_table(&p.string_keys);
        }
        if body.services.list_io.is_some() {
            runtime.insert_str(0, "#define GILT_LIST_IO\n");
            definitions.push_str(include_str!("runtime/lists.c"));
        }
        if p.uses_json {
            runtime.insert_str(0, "#define GILT_DOCUMENT\n");
            definitions.push_str(include_str!("json.c"));
        }
        for (id, helper) in p.helpers.iter_mut().enumerate() {
            definitions += &format!("\nstatic void helper_{id}(FILE *sink) {}\n", helper.code);
            helper.code = String::new();
        }
        definitions.push_str(&p.tasks.functions);
        runtime = runtime.replace("int main(", &format!("{definitions}\nint main("));
    }
    body.helpers = p.helpers;
    if p.stdin_format == Some(StdinFormat::Utf8) {
        runtime.insert_str(0, "#define GILT_STREAM_UTF8\n");
    }
    if body.services.legacy.contains("stdin") {
        runtime.insert_str(0, "#define GILT_LIST_STDIN\n");
    }
    for service in body.services.transfers.keys() {
        runtime.insert_str(
            0,
            &format!("#define GILT_STREAM_{}\n", service.to_ascii_uppercase()),
        );
    }
    if p.wall_clock {
        runtime.insert_str(0, "#define GILT_WALL_CLOCK\n");
    }
    if p.monotonic_clock {
        runtime.insert_str(0, "#define GILT_MONOTONIC_CLOCK\n");
    }
    if p.serial_http {
        runtime.insert_str(0, "#define GILT_SERIAL_HTTP\n");
    }
    if body.output_call.is_some() {
        runtime.insert_str(0, "#define GILT_STDOUT\n");
    }
    body.code = format!(
        "{regex}{}{}{}{}\n{}\nreturn flush_output();\n}}\n",
        if p.parallel {
            "#define GILT_PARALLEL\n"
        } else {
            ""
        },
        if p.uses_files {
            "#define GILT_FILES\n"
        } else {
            ""
        },
        if p.tasks.used {
            "#define GILT_TASKS\n"
        } else {
            ""
        },
        runtime,
        body.code
    );
    body
}

pub(crate) fn reserved_variable(name: &str) -> bool {
    matches!(
        name,
        "let"
            | "bytes"
            | "slice"
            | "if"
            | "else"
            | "while"
            | "lines"
            | "matching"
            | "files"
            | "document"
            | "json"
            | "json_kind"
            | "json_size"
            | "json_bits"
            | "json_hash"
            | "json_emit"
            | "hex"
            | "wrapping_add"
            | "path"
            | "matches"
            | "line_number"
            | "write"
            | "print"
            | "emit"
            | "assert"
            | "length"
            | "arg"
            | "arg_is"
            | "byte"
            | "find"
            | "program"
    )
}

enum Binding<'a> {
    Condition(Selector),
    Growth,
    Buffer(&'a str),
    Snapshot(&'a str, &'a str),
}

impl Parser<'_> {
    fn error(&self, msg: &str) -> Diagnostic {
        let t = &self.tokens[self.i];
        Diagnostic::new("runtime", msg, t.start, t.start + t.text.len())
    }
    fn peek(&self) -> &str {
        self.tokens[self.i].text
    }
    fn is_fresh_name(&self) -> bool {
        let name = self.peek();
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && !self.vars.contains_key(name)
            && !self.tasks.handles.contains_key(name)
            && !self.tasks.channels.contains_key(name)
            && !reserved_variable(name)
    }
    fn fresh_name(&mut self) -> Parsed<String> {
        let name = self.peek().to_owned();
        if !self.is_fresh_name() {
            return Err(self.error("expected a fresh variable name"));
        }
        self.i += 1;
        Ok(name)
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.peek() != s {
            return false;
        }
        self.i += 1;
        true
    }
    fn expect(&mut self, s: &str) -> Parsed<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(self.error(&format!("expected `{s}`")))
        }
    }
    fn number(&mut self) -> Parsed<u64> {
        let n = self
            .peek()
            .parse()
            .map_err(|_| self.error("expected a u64 literal"))?;
        self.i += 1;
        Ok(n)
    }
    fn string(&mut self) -> Parsed<String> {
        if !self.peek().starts_with('"') {
            return Err(self.error("expected a string"));
        }
        if !self.peek().is_ascii() {
            return Err(self.error("expected a quoted ASCII string"));
        }
        let s = self.peek().trim_matches('"').to_owned();
        self.i += 1;
        Ok(s)
    }
    fn enter(&mut self) -> Parsed<()> {
        if self.depth >= 64 {
            return Err(self.error("nesting limit exceeded"));
        }
        self.depth += 1;
        Ok(())
    }
    fn block(&mut self) -> Parsed<Block> {
        self.enter()?;
        self.expect("{")?;
        while self.depth == 1 && self.peek() == "import" && self.tokens[self.i + 1].text == "std" {
            let expected = "expected `import std.v1.output;`, `import std.v1.clock;`, `import std.v1.stream;`, `import std.v1.file;`, `import std.v1.http;`, `import std.v1.store;` or `import std.v1.tcp;`";
            for token in ["import", "std", ".", "v1", "."] {
                if !self.eat(token) {
                    return Err(self.error(expected));
                }
            }
            let service = service_path(self.peek()).ok_or_else(|| self.error(expected))?;
            if self.services.imports.contains(&service) {
                return Err(self.error("duplicate service import"));
            }
            self.services.imports.push(service);
            self.services.imports.sort_unstable();
            self.i += 1;
            self.expect(";")?;
        }
        if self.depth == 1 {
            while self.eat("fn") {
                let name = self.peek().to_owned();
                if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    || reserved_variable(&name)
                    || self.helper_ids.contains_key(&name)
                {
                    return Err(self.error("expected a fresh helper name"));
                }
                if self.helpers.len() >= 64 {
                    return Err(self.error("at most 64 runtime helpers are supported"));
                }
                self.i += 1;
                self.expect("(")?;
                self.expect(")")?;
                self.in_helper = true;
                let helper = self.block()?;
                self.in_helper = false;
                self.output_call = None;
                self.helper_ids.insert(name, self.helpers.len());
                self.helpers.push(helper);
            }
        }
        let outer = self.vars.clone();
        let outer_bytes = self.bytes.clone();
        let outer_buffers = self.buffers.len();
        let mut code = String::from("{\n");
        let mut steps = Vec::new();
        while !self.eat("}") {
            if self.package_calls.is_some() && self.eat("pkgblock") {
                while self.peek() != "{" {
                    if !self.vars.contains_key(self.peek()) {
                        return Err(
                            self.error(&format!("unknown package binding `{}`", self.peek()))
                        );
                    }
                    self.i += 1;
                }
                let block = self.block()?;
                code += &block.code;
                steps.extend(block.steps);
                continue;
            }
            let start = self.tokens[self.i].start;
            let (statement, step) = self.statement()?;
            steps.push((start, step));
            code.push_str(&statement);
            code.push('\n');
        }
        self.finish_scope(&mut code)?;
        self.finish_payloads(&outer, &mut code);
        for name in self.buffers.drain(outer_buffers..).rev() {
            self.lists.remove(&name);
            self.moved.remove(&name);
            code += &format!("free(v_{name}); remaining+=cap_{name};\n");
        }
        self.vars = outer;
        for origin in self.views.values_mut().flat_map(|v| &mut v.origins) {
            if let Some((Selector::Scalar(name), _)) = &origin.selection
                && !self.vars.contains_key(name)
            {
                origin.selection = None;
            }
        }
        self.scalar_inputs
            .retain(|name| self.vars.contains_key(name));
        self.transfers
            .retain(|name, _| self.vars.contains_key(name));
        self.deadlines.retain(|name| self.vars.contains_key(name));
        self.bytes = outer_bytes;
        self.depth -= 1;
        Ok(Block {
            services: if self.depth == 0 {
                std::mem::take(&mut self.services)
            } else {
                Services::default()
            },
            helpers: Vec::new(),
            output_call: self.output_call,
            code: code + "}",
            steps,
        })
    }
    fn enter_loop(&mut self, at: usize) {
        if let Some(back_edge) = self.loop_origins.get(&at) {
            for (name, view) in back_edge {
                self.views.get_mut(name).unwrap().join(view);
            }
        }
    }
    fn loop_body(&mut self, at: usize, selector: Option<Selector>) -> Parsed<Block> {
        self.enter_loop(at);
        let header = self.borrow_flow.len();
        if let Some(previous) = self.loop_bodies.remove(&at) {
            self.borrow_flow.push(BorrowFlow::Loop(previous));
        }
        let flow_start = self.borrow_flow.len();
        let entry = self.views.clone();
        let moved = self.moved.clone();
        let live_payloads = self.tasks.live_payloads.clone();
        let reachable = self.reachable;
        if let Some(selector) = selector {
            self.narrow(&selector, true);
        }
        let body = self.block()?;
        let iteration = self.borrow_flow.split_off(flow_start);
        self.borrow_flow.truncate(header);
        if !iteration.is_empty() && self.reachable {
            let flow = Rc::from(iteration);
            self.loop_bodies.insert(at, Rc::clone(&flow));
            self.borrow_flow.push(BorrowFlow::Loop(flow));
        }
        if self.reachable
            && let Some((name, site)) = self.moved.iter().find(|(n, _)| !moved.contains_key(*n))
        {
            return Err(Diagnostic::new(
                "runtime",
                format!(
                    "buffer `{name}` moved at byte {site} must be restored before the next iteration of the loop at byte {at}"
                ),
                *site,
                *site + name.len(),
            ));
        }
        self.moved = moved;
        self.tasks.live_payloads = live_payloads;
        for (name, view) in &mut self.views {
            if !self.reachable {
                view.clone_from(&entry[name]);
                continue;
            }
            let reassigned = view.origins.iter().any(|o| o.borrow >= at);
            let invalidated = view.origins.iter().any(|o| {
                o.selection.is_none()
                    && entry[name]
                        .origins
                        .iter()
                        .any(|old| old.owner_at == o.owner_at && old.selection.is_some())
            });
            if reassigned || invalidated || view.pending_ranges.latest >= at {
                let back_edge = self.loop_origins.entry(at).or_default();
                if let Some(previous) = back_edge.get_mut(name) {
                    self.recheck |= previous.join(view);
                } else {
                    back_edge.insert(name.clone(), view.clone());
                    self.recheck = true;
                }
            }
            if !reassigned && view.last_use >= at {
                view.check_use(name, true, self.branch)?;
            }
            view.join(&entry[name]);
        }
        self.reachable = reachable;
        Ok(body)
    }
    fn narrow(&mut self, selector: &Selector, arm: bool) {
        for view in self.views.values_mut() {
            let possible = |o: &Origin| {
                o.selection
                    .as_ref()
                    .is_none_or(|(s, yes)| s != selector || *yes == arm)
            };
            if view.origins.iter().any(possible) {
                view.origins.retain(possible);
            }
        }
    }

    fn branches(
        &mut self,
        at: usize,
        binding: Option<Binding<'_>>,
    ) -> Parsed<(Block, Option<Block>)> {
        let entry = self.views.clone();
        let moved = self.moved.clone();
        let live_payloads = self.tasks.live_payloads.clone();
        let outer_branch = self.branch.replace(at);
        let reachable = self.reachable;
        if let Some(Binding::Buffer(name)) = binding {
            self.vars.insert(name.into(), 0);
            self.buffers.push(name.into());
        } else if let Some(Binding::Snapshot(name, element)) = binding {
            self.vars.insert(name.into(), 1);
            self.snapshots.insert(name.into(), element.into());
        }
        let flow_start = self.borrow_flow.len();
        if let Some(Binding::Condition(selector)) = &binding {
            self.narrow(selector, true);
        }
        let yes = self.block()?;
        let then_flow = self.borrow_flow.split_off(flow_start);
        if let Some(Binding::Buffer(name)) = binding {
            self.buffers.pop();
            self.moved.remove(name);
            self.vars.remove(name);
        } else if let Some(Binding::Snapshot(name, _)) = binding {
            self.snapshots.remove(name);
            self.vars.remove(name);
        }
        let then_reachable = std::mem::replace(&mut self.reachable, reachable);
        let then_views = std::mem::replace(&mut self.views, entry);
        let then_moved = std::mem::replace(&mut self.moved, moved);
        let then_live = std::mem::replace(&mut self.tasks.live_payloads, live_payloads);
        if let Some(Binding::Condition(selector)) = &binding {
            self.narrow(selector, false);
        }
        let no = if self.eat("else") {
            let outer = self.refusal;
            if matches!(binding, Some(Binding::Buffer(_) | Binding::Growth)) {
                self.refusal = Some(at);
            }
            let block = self.block()?;
            self.refusal = outer;
            Some(block)
        } else {
            None
        };
        if !self.reachable {
            self.moved.clear();
            self.tasks.live_payloads.clear();
            self.borrow_flow.truncate(flow_start);
            self.borrow_flow.extend(then_flow);
        } else if then_reachable && (self.borrow_flow.len() != flow_start || !then_flow.is_empty())
        {
            let else_flow = self.borrow_flow.split_off(flow_start);
            self.borrow_flow
                .push(BorrowFlow::Branch(then_flow, else_flow));
        }
        if then_reachable {
            self.moved.extend(then_moved);
            self.tasks.live_payloads.extend(then_live);
        }
        for (name, view) in &mut self.views {
            let other = &then_views[name];
            let last_use = view.last_use.max(other.last_use);
            if !self.reachable {
                view.clone_from(other);
            } else if then_reachable {
                view.join(other);
            }
            view.last_use = last_use;
        }
        self.reachable |= then_reachable;
        self.branch = outer_branch;
        Ok((yes, no))
    }
    fn check_buffer(&self, name: &str) -> Parsed<()> {
        if !self.vars.contains_key(name) || !self.buffers.iter().any(|n| n == name) {
            return Err(self.error("expected a buffer owner"));
        }
        if let Some(site) = self.moved.get(name) {
            return Err(self.error(&format!(
                "buffer `{name}` moved at byte {site}; initialize it on every path before use"
            )));
        }
        Ok(())
    }

    fn move_buffer(&mut self, name: String, fresh: bool, at: usize) -> Parsed<(String, Step)> {
        if self.captured.is_some() {
            return Err(self.error("parallel files cannot move buffers"));
        }
        self.expect("=")?;
        self.expect("move")?;
        self.expect("(")?;
        let source = self.peek().to_owned();
        let site = self.tokens[self.i].start;
        self.check_buffer(&source)?;
        let collection = self.lists.get(&source).cloned();
        if !fresh && self.lists.get(&name) != collection.as_ref() {
            return Err(self.error("move requires the same buffer or list type, or maps with the same record and key field"));
        }
        if source == name {
            return Err(self.error("cannot move a buffer into itself"));
        }
        self.access(&source, site, Access::Move)?;
        self.i += 1;
        self.expect(")")?;
        self.expect(";")?;
        let mut code = if fresh {
            self.vars.insert(name.clone(), 0);
            self.buffers.push(name.clone());
            format!("uint8_t *v_{name}; U len_{name}, cap_{name};")
        } else {
            self.access(&name, at, Access::Write)?;
            self.moved.remove(&name);
            format!("free(v_{name}); remaining+=cap_{name};")
        };
        self.moved.insert(source.clone(), site);
        if let Some(collection) = collection {
            self.lists.insert(name.clone(), collection);
            if fresh {
                code += "U ";
            }
            code += &format!("limit_{name}=limit_{source};");
        }
        code += &format!(
            "v_{name}=v_{source}; len_{name}=len_{source}; cap_{name}=cap_{source};
v_{source}=NULL; len_{source}=cap_{source}=0;"
        );
        Ok((
            code,
            Step::Storage(Box::new(Storage::Move(name, source, fresh))),
        ))
    }

    fn resize_buffer(&mut self, op: lists::Operation, at: usize) -> Parsed<(String, Step)> {
        if self.captured.is_some() {
            return Err(self.error("parallel files cannot resize buffers"));
        }
        self.i += 2;
        let name = self.peek().to_owned();
        let site = self.tokens[self.i].start;
        self.check_buffer(&name)?;
        let collection = self.lists.get(&name);
        op.check_owner(collection).map_err(|msg| self.error(msg))?;
        let typed = collection.is_some();
        self.i += 1;
        self.expect(",")?;
        if typed {
            return self.edit_list(op, at, name, site);
        }
        let value = self.expr(1)?;
        self.expect(")")?;
        self.access(&name, site, Access::Resize)?;
        if op == lists::Operation::Truncate {
            self.expect(";")?;
            return Ok((
                format!("{{U limit={value}; if(limit<len_{name}) len_{name}=limit;}}"),
                Step::Buffer,
            ));
        }
        let (yes, no) = self.branches(at, Some(Binding::Growth))?;
        let no = no.ok_or_else(|| self.error("expected `else` for buffer growth failure"))?;
        let (prepare, extra, append) = if op == lists::Operation::Append {
            (
                format!("U item=checked_byte({value},{at});"),
                "1".to_owned(),
                format!("v_{name}[len_{name}++]=item;"),
            )
        } else {
            (String::new(), value.to_string(), String::new())
        };
        let code = format!(
            "{{{prepare}
StorageResult refusal_{at}=reserve_bytes(&v_{name},len_{name},&cap_{name},{extra},&remaining);
if(refusal_{at}==STORAGE_OK) {{
    {append}
    {}
}} else {} }}",
            yes.code, no.code
        );
        Ok((
            code,
            Step::Storage(Box::new(Storage::Grow(
                name,
                value,
                op == lists::Operation::Append,
                yes,
                no,
            ))),
        ))
    }

    fn statement(&mut self) -> Parsed<(String, Step)> {
        let at = self.tokens[self.i].start;
        let helper =
            self.helper_ids.get(self.peek()).copied().filter(|_| {
                self.tokens[self.i + 1].text == "(" && self.tokens[self.i + 2].text == ")"
            });
        if self.tasks.timed
            && (matches!(self.peek(), "print" | "write" | "emit" | "hex")
                || (self.peek() == "output" && self.tokens[self.i + 1].text == ".")
                || helper.is_some_and(|id| self.helpers[id].output_call.is_some()))
        {
            return Err(self.error("output has no bounded completion or cancellation contract; write after the deadline scope"));
        }
        if let Some(id) = helper {
            self.i += 3;
            self.expect(";")?;
            self.output_call = self.helpers[id].output_call.or(self.output_call);
            return Ok((format!("helper_{id}(sink);"), Step::Call(id)));
        }
        if self.peek() == "output" && self.tokens[self.i + 1].text == "." {
            if !self.services.imports.contains(&"std.v1.output") {
                return Err(
                    self.error("declare `import std.v1.output;` at the start of the program")
                );
            }
            self.i += 2;
            if !matches!(self.peek(), "print" | "write") {
                return Err(self.error("expected `output.print` or `output.write`"));
            }
            self.output_call.get_or_insert((at, self.in_helper));
        } else if self.in_helper && !matches!(self.peek(), "assert" | "if") {
            return Err(self.error("expected output, assertion, if or a call to an earlier helper"));
        } else if self.package_calls.is_some() || !self.services.imports.is_empty() {
            match self.peek() {
                "files" | "lines" | "matching" | "document" => {
                    self.services.legacy.insert("file_read");
                }
                "print" | "write" | "hex" | "emit" | "path" | "json_emit" => {
                    self.output_call.get_or_insert((at, false));
                }
                _ => {}
            }
        }
        let op = self.peek().to_owned();
        if op == "record" && !self.vars.contains_key(&op) {
            return self.record();
        }
        if op == "enum" && !self.vars.contains_key(&op) {
            return self.task_enum();
        }
        if matches!(op.as_str(), "read_lists" | "write_lists")
            && self.tokens[self.i + 1].text == "("
        {
            if op == "read_lists" {
                self.select_stdin(StdinFormat::Bytes)?;
                if self.package_calls.is_some() || !self.services.imports.is_empty() {
                    self.services.legacy.insert("stdin");
                }
            } else if self.package_calls.is_some() || !self.services.imports.is_empty() {
                self.output_call.get_or_insert((at, false));
            }
            self.services.list_io.get_or_insert((at, at + op.len()));
            return self.exchange_lists(&op, at);
        }
        if op == "scope" && matches!(self.tokens[self.i + 1].text, "{" | "(") {
            return self.task_scope();
        }
        if self.in_scope() && matches!(op.as_str(), "files" | "document" | "lines" | "matching") {
            return Err(self.error("input readers cannot run inside a task scope"));
        }
        if op == "spawn" && !matches!(self.tokens[self.i + 1].text, "=" | "[") {
            return self.spawn_task();
        }
        if op == "http" && !self.vars.contains_key("http") && self.tokens[self.i + 1].text == "." {
            return self.scoped_get();
        }
        if matches!(op.as_str(), "channel" | "send")
            && !matches!(self.tokens[self.i + 1].text, "=" | "[")
        {
            return self.channel_statement(&op);
        }
        if op == "close" && self.tokens[self.i + 1].text == "(" {
            return self.close_channel();
        }
        if op == "cancel" && self.tokens[self.i + 1].text == "(" {
            return self.cancel_task();
        }
        if let Some(operation) = lists::Operation::parse(&op)
            && self.tokens[self.i + 1].text == "("
        {
            return self.resize_buffer(operation, at);
        }
        if op == "budget" && self.tokens[self.i + 1].text == "(" {
            if self.depth != 1 || self.budget {
                return Err(self.error("declare one buffer budget at program scope"));
            }
            self.i += 2;
            let limit = self.expr(1)?;
            self.expect(")")?;
            self.expect(";")?;
            self.budget = true;
            return Ok((
                format!("U remaining={limit};"),
                Step::Storage(Box::new(Storage::Budget(limit))),
            ));
        }
        if op == "return" && self.tokens[self.i + 1].text == ";" {
            if self.captured.is_some() {
                return Err(self.error("cannot return from parallel files"));
            }
            self.check_drain(0, self.i)?;
            self.i += 2;
            self.reachable = false;
            for origin in self.views.values_mut().flat_map(|v| &mut v.origins) {
                origin.owner_access = None;
            }
            let mut code = String::new();
            if self.in_scope() {
                code += "while(task_scope) drain_tasks();";
            }
            self.release_payloads(&mut code);
            for name in self.buffers.iter().rev() {
                code += &format!("free(v_{name});");
            }
            code += "return flush_output();";
            return Ok((code, Step::Return));
        }
        if self.eat("while") || self.eat("if") {
            if op == "while" {
                self.enter_loop(at);
            }
            let cond = self.expr(1)?;
            if op == "while" {
                let mut invariants = Vec::new();
                while self.eat("invariant") {
                    let at = self.tokens[self.i].start;
                    let range = if self.eat("forall") {
                        let name = self.peek().to_owned();
                        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                            || self.vars.contains_key(&name)
                            || matches!(
                                name.as_str(),
                                "length" | "arg" | "arg_is" | "byte" | "find"
                            )
                        {
                            return Err(self.error("expected a fresh index name"));
                        }
                        self.i += 1;
                        self.expect("<")?;
                        let limit = self.expr(1)?;
                        self.expect(":")?;
                        self.vars.insert(name.clone(), 0);
                        Some((name, limit))
                    } else {
                        None
                    };
                    let condition = self.expr(1)?;
                    if let Some((name, _)) = &range {
                        self.vars.remove(name);
                    }
                    invariants.push(Invariant {
                        at,
                        range,
                        condition,
                    });
                    self.expect(";")?;
                }
                let decreases = if self.eat("decreases") {
                    let e = self.expr(1)?;
                    self.expect(";")?;
                    Some(e)
                } else {
                    None
                };
                let body = self.loop_body(at, Selector::of(&cond))?;
                let code = if self.tasks.timed {
                    format!("while ({cond}) {{ check_deadline(); {} }}", body.code)
                } else {
                    format!("while ({cond}) {}", body.code)
                };
                return Ok((code, Step::Loop(cond, invariants, decreases, body)));
            }
            let (yes, no) = self.branches(at, Selector::of(&cond).map(Binding::Condition))?;
            let mut s = format!("if ({cond}) {}", yes.code);
            if let Some(no) = &no {
                s += &format!(" else {}", no.code);
            }
            return Ok((s, Step::If(cond, yes, no)));
        }
        if self.eat("slice") {
            return self.slice_declaration(at);
        }
        self.data_statement(op, at)
    }
    fn slice_declaration(&mut self, at: usize) -> Parsed<(String, Step)> {
        let shared = self.peek() == "shared" && self.tokens[self.i + 1].text != "=";
        if shared {
            self.i += 1;
        }
        let name = self.fresh_name()?;
        self.expect("=")?;
        let (init, origins, slice) = self.slice_value(&name, shared, at)?;
        let element = self.list_element(&origins[0].owner).cloned();
        let length = match slice.count {
            _ if slice.choice.is_some() => usize::MAX,
            Expr::Number(n) => n as usize,
            _ => slice.capacity,
        };
        self.views.insert(
            name.clone(),
            View {
                origins,
                pending_ranges: PendingRanges::default(),
                element,
                shared,
                capacity: length,
                last_use: at,
                available: self.vars.keys().cloned().collect(),
            },
        );
        self.vars.insert(name.clone(), length);
        let mut body = self.block()?;
        self.views.remove(&name);
        self.vars.remove(&name);
        let mut code = format!(
            "{{uint8_t *v_{name}; U start_{name}, count_{name}, borrow_{name}; uintptr_t base_{name}; const char *root_{name};
                    RangeInputs inputs_{name} __attribute__((cleanup(release_inputs)))={{0}}; {init}"
        );
        code += &body.code;
        body.code = String::new();
        code.push('}');
        Ok((code, Step::Slice(Box::new(slice), body)))
    }
    fn data_statement(&mut self, op: String, at: usize) -> Parsed<(String, Step)> {
        if self.eat("document") {
            if self.document {
                return Err(self.error("cannot nest documents"));
            }
            self.expect("(")?;
            let i = self.number()?;
            self.expect(")")?;
            self.document = true;
            self.uses_json = true;
            let body = self.block()?;
            self.document = false;
            return Ok((
                format!(
                    "{{Json doc=load_json({i}ULL); {} free(doc.data);}}",
                    body.code
                ),
                Step::File,
            ));
        }
        if self.eat("json") {
            if !self.document || self.json {
                return Err(self.error("json needs a document and cannot nest"));
            }
            self.json = true;
            let body = self.loop_body(at, None)?;
            self.json = false;
            return Ok((
                format!(
                    "{{doc.p=doc.data; doc.depth=doc.stack[0]=0; while(json_next(&doc)) {} }}",
                    body.code
                ),
                Step::File,
            ));
        }
        if self.eat("files") {
            if self.walking || self.lines {
                return Err(self.error("cannot nest file readers"));
            }
            self.expect("(")?;
            let i = self.number()?;
            let workers = if self.eat(",") {
                if self.document {
                    return Err(self.error("parallel files cannot capture a document"));
                }
                self.parallel = true;
                self.captured = Some(self.vars.keys().cloned().collect());
                Some(self.expr(1)?)
            } else {
                None
            };
            self.expect(")")?;
            self.walking = true;
            self.uses_files = true;
            let body = self.loop_body(self.tokens[self.i].start, None)?;
            self.walking = false;
            self.captured = None;
            if let Some(workers) = workers {
                return Ok((
                    format!(
                        r#"{{
U workers={workers};
if(!workers || workers>64) fail("expected 1 through 64 workers");
Walk tree=walk({i}ULL);
#pragma omp parallel num_threads(workers) if(workers>1)
{{
    char *paths[16],*bytes=NULL;
    size_t n,size=0;
    FILE *sink=workers==1?stdout:open_memstream(&bytes,&size);
    if(!sink) fail("out of memory");
    while((n=batch(&tree,paths))) {{
        for(size_t k=0;k<n;k++) {{
            const char *file=paths[k];
            {}
            if(workers>1) {{
                if(fflush(sink)) fail("buffer failed");
                if(size && fwrite(bytes,1,size,stdout)!=size) fail("write failed");
                if(fseek(sink,0,SEEK_SET)) fail("buffer failed");
            }}
            free(paths[k]);
        }}
    }}
    if(workers>1) {{
        if(fclose(sink)) fail("close failed");
        free(bytes);
    }}
}}
}}"#,
                        body.code
                    ),
                    Step::File,
                ));
            }
            return Ok((
                format!(
                    "{{Walk tree=walk({i}ULL); const char *file; while((file=regular(&tree))) {} }}",
                    body.code
                ),
                Step::File,
            ));
        }
        if self.eat("lines") || self.eat("matching") {
            if self.lines {
                return Err(self.error("cannot nest file readers"));
            }
            self.expect("(")?;
            let index = (!self.walking).then(|| self.number()).transpose()?;
            let input = index.map_or_else(
                || "file".to_string(),
                |i| format!("args[checked({i}ULL,nargs)]"),
            );
            let next = if op == "matching" {
                if !self.walking {
                    self.expect(",")?;
                }
                self.regex = true;
                format!("matching(fd,{}ULL,&line_no)", self.number()?)
            } else {
                "next_line(fd) && ++line_no".to_string()
            };
            self.expect(")")?;
            self.lines = true;
            self.uses_files = true;
            let body = self.loop_body(at, None)?;
            self.lines = false;
            return Ok((
                format!(
                    "{{int fd=open_input({input}); U line_no=0; while({next}) {} if(close(fd)) fail(\"close failed\");}}",
                    body.code
                ),
                match index {
                    Some(i) if op == "lines" => Step::Lines(i, body),
                    _ => Step::File,
                },
            ));
        }
        if self.buffers.contains(&op) && self.tokens[self.i + 1].text == "=" {
            self.i += 1;
            return self.move_buffer(op, false, at);
        }
        if self.tokens.get(self.i + 1).is_some_and(|t| t.text == "=")
            && let Some(view) = self.views.get(&op)
        {
            if self
                .captured
                .as_ref()
                .is_some_and(|vars| vars.contains(&op))
            {
                return Err(self.error("parallel files cannot reassign outer slices"));
            }
            let shared = view.shared;
            self.i += 2;
            let (code, origins, _) = self.slice_value(&op, shared, at)?;
            self.expect(";")?;
            if self.reachable {
                self.record_access(&op, at, Access::Reassign);
            }
            let view = self.views.get_mut(&op).unwrap();
            view.origins = origins;
            view.pending_ranges = PendingRanges::default();
            view.capacity = usize::MAX;
            return Ok((code, Step::ReassignSlice));
        }
        if matches!(op.as_str(), "list" | "map") && self.tokens[self.i + 1].text == "<" {
            if !self.budget {
                return Err(self.error(&format!("{op} creation requires a program budget")));
            }
            if self.captured.is_some() {
                return Err(self.error(&format!("{op} creation requires serial execution")));
            }
            self.i += 2;
            let element = self.tokens[self.i];
            if !self.records.contains_key(element.text) {
                return Err(self.error("expected a declared list record"));
            }
            self.i += 1;
            self.expect(">")?;
            let name = self.fresh_name()?;
            return self.list(name, element, op == "map");
        }
        let code = if self.eat("let")
            || self.eat("bytes")
            || (op == "buffer" && !self.vars.contains_key(&op) && self.eat("buffer"))
        {
            let name = self.fresh_name()?;
            if op == "let" && self.payload_constructor() {
                return self.task_payload(name);
            }
            if op == "let"
                && self.peek() == "="
                && self.tokens[self.i + 1].text == "move"
                && self.tokens[self.i + 2].text == "("
            {
                return self.move_buffer(name, true, at);
            }
            if op == "buffer" {
                if !self.budget || self.captured.is_some() {
                    return Err(self
                        .error("buffer creation requires a program budget and serial execution"));
                }
                let mut sizes = None;
                let (len, cap, init) = if self.eat("=") {
                    self.expect("copy")?;
                    self.expect("(")?;
                    let source = self.peek().to_owned();
                    self.check_buffer(&source)?;
                    if self.lists.contains_key(&source) {
                        return Err(self.error("cannot copy a typed list into a byte buffer"));
                    }
                    self.access(&source, self.tokens[self.i].start, Access::Read)?;
                    self.i += 1;
                    self.expect(")")?;
                    (
                        format!("len_{source}"),
                        format!("cap_{source}"),
                        format!("if(len_{name}) memcpy(v_{name},v_{source},len_{name});"),
                    )
                } else {
                    self.expect("[")?;
                    let len = self.expr(1)?;
                    self.expect(",")?;
                    let cap = self.expr(1)?;
                    self.expect("]")?;
                    let values = (len.to_string(), cap.to_string(), String::new());
                    sizes = Some((len, cap));
                    values
                };
                let (yes, no) = self.branches(at, Some(Binding::Buffer(&name)))?;
                let no =
                    no.ok_or_else(|| self.error("expected `else` for buffer creation failure"))?;
                let code = format!(
                    "{{U len_{name}={len}; U cap_{name}={cap};
uint8_t *v_{name}=NULL;
StorageResult refusal_{at}=STORAGE_OK;
if(len_{name}>cap_{name} || cap_{name}>SIZE_MAX) refusal_{at}=STORAGE_RANGE;
else if(cap_{name}>remaining) refusal_{at}=STORAGE_BUDGET;
else if(cap_{name} && !(v_{name}=calloc(cap_{name},1))) refusal_{at}=STORAGE_ALLOCATOR;
if(refusal_{at}==STORAGE_OK) {{
    remaining-=cap_{name};
    {init}
    {}
    free(v_{name});
    remaining+=cap_{name};
}} else {} }}",
                    yes.code, no.code
                );
                let step = match sizes {
                    Some((len, cap)) => {
                        Step::Storage(Box::new(Storage::Create(name, len, cap, yes, no)))
                    }
                    None => Step::Buffer,
                };
                return Ok((code, step));
            }
            let byte = op == "bytes";
            if byte && self.peek() != "[" {
                return Err(self.error("expected a byte buffer length"));
            }
            let (len, init, step) = if self.eat("[") {
                if self.emitter && !byte && self.eat("]") {
                    self.expect(";")?;
                    self.vars.insert(name.clone(), usize::MAX);
                    return Ok((String::new(), Step::Array(name, 0, false)));
                }
                let n = self.number()?;
                if !(1..=65536).contains(&n) {
                    return Err(self.error("expected an array length of 1 through 65536"));
                }
                self.expect("]")?;
                let ty = if byte {
                    self.bytes.insert(name.clone());
                    "uint8_t"
                } else {
                    "U"
                };
                (
                    n as usize,
                    format!(
                        "static {}{ty} v_{name}[{n}]; memset(v_{name},0,sizeof v_{name});",
                        if self.walking && self.parallel {
                            "_Thread_local "
                        } else {
                            ""
                        }
                    ),
                    Step::Array(name.clone(), n as usize, byte),
                )
            } else {
                self.expect("=")?;
                if self.package_calls.is_some() && self.peek() == "pkgnative" {
                    return self.native_binding(name);
                }
                if self.transfer_call() {
                    return self.transfer_binding(name);
                }
                if matches!(self.peek(), "join" | "poll" | "receive")
                    && self.tokens[self.i + 1].text == "("
                {
                    return self.task_result(name);
                }
                if self.peek() == "clock" && self.tokens[self.i + 1].text == "." {
                    return self.clock_binding(name);
                }
                let e = self.expr(1)?;
                let init = if !self.record_inputs {
                    format!("U v_{name}={e};")
                } else {
                    let value = Recorded(&e, Some(&self.scalar_inputs));
                    let init = format!("U v_{name}; RangeInputs provenance_{name} __attribute__((cleanup(release_inputs)))={{0}};
                        {{RangeInputs *const range_recording=&provenance_{name}; v_{name}={value};}}");
                    self.scalar_inputs.insert(name.clone());
                    init
                };
                (0, init, Step::Init(name.clone(), e))
            };
            self.vars.insert(name, len);
            (init, step)
        } else if self.eat("json_emit") {
            if !self.json {
                return Err(self.error("json_emit requires a json block"));
            }
            (
                "{size_t n=doc.p-doc.raw; if(fwrite(doc.raw,1,n,sink)!=n) fail(\"write failed\");}"
                    .into(),
                Step::File,
            )
        } else if self.eat("hex") {
            self.expect("(")?;
            let e = self.expr(1)?;
            self.expect(")")?;
            (
                format!("output_number(sink,{e},1);"),
                Step::Output(e, Output::Hex),
            )
        } else if self.eat("path") {
            if !self.walking {
                return Err(self.error("path requires files"));
            }
            (
                "if(fputs(file,sink)<0) fail(\"write failed\");".into(),
                Step::File,
            )
        } else if self.peek() == "emit" && self.tokens[self.i + 1].text == "(" {
            self.i += 2;
            let e = self.expr(1)?;
            self.expect(")")?;
            (
                format!("output_byte(sink,checked({e},256));"),
                Step::EmitByte(e),
            )
        } else if self.eat("emit") {
            if !self.lines {
                return Err(self.error("emit requires a line reader"));
            }
            (
                "if(fwrite(line,1,width,sink)!=width) fail(\"write failed\");".into(),
                Step::File,
            )
        } else if self.eat("print") || self.eat("write") || self.eat("assert") {
            self.expect("(")?;
            let output = if op == "print" {
                Output::Print
            } else {
                Output::Write
            };
            let (mut s, step) = if op == "assert" {
                let e = self.expr(1)?;
                (
                    format!("if(!({e})) fail(\"assertion failed\");"),
                    Step::Assert(e),
                )
            } else if self.peek().starts_with('"') {
                let text = self.string()?;
                (
                    format!("output_text(sink,{});", c_string(&text)),
                    Step::Text(text, output),
                )
            } else {
                let e = self.expression(1, true)?;
                if e.is_string_key() {
                    (format!("output_key(sink,{e});"), Step::Buffer)
                } else {
                    (
                        format!("output_number(sink,{e},0);"),
                        Step::Output(e, output),
                    )
                }
            };
            self.expect(")")?;
            if op == "print" {
                s += "output_byte(sink,'\\n');"
            }
            (s, step)
        } else {
            if self.views.get(&op).is_some_and(|view| view.shared) {
                return Err(self.error("cannot write through a shared slice"));
            }
            let dst = self.variable()?;
            if self.snapshots.contains_key(&op) {
                return Err(self.error("map snapshots are read-only"));
            }
            if matches!(dst, Expr::ListField(..)) {
                return Err(self.error("use replace to update a list item"));
            }
            if self.captured.as_ref().is_some_and(|vars| {
                vars.contains(&op)
                    || self
                        .views
                        .get(&op)
                        .is_some_and(|v| v.roots().any(|root| vars.contains(root)))
            }) {
                return Err(self.error("parallel files cannot write outer variables"));
            }
            self.expect("=")?;
            let e = self.expr(1)?;
            self.access(&op, at, Access::Write)?;
            let byte = matches!(&dst, Expr::BufferIndex(..))
                || matches!(&dst,Expr::Index(n,..) if self.bytes.contains(n));
            let code = if byte {
                format!("{dst}=checked_byte({e},{at});")
            } else if self.scalar_inputs.contains(&op) {
                let value = Recorded(&e, Some(&self.scalar_inputs));
                format!("{{RangeInputs next_inputs={{0}}; RangeInputs *const range_recording=&next_inputs;
                    {dst}={value}; release_inputs(&provenance_{op}); provenance_{op}=next_inputs;}}")
            } else {
                format!("{dst}={e};")
            };
            (code, Step::Assign(dst, e, byte))
        };
        self.expect(";")?;
        Ok(code)
    }
    fn list_element(&self, name: &str) -> Option<&String> {
        self.lists
            .get(name)
            .map(|collection| &collection.element)
            .or_else(|| self.views.get(name)?.element.as_ref())
    }

    fn slice_value(
        &mut self,
        name: &str,
        shared: bool,
        at: usize,
    ) -> Parsed<(String, Vec<Origin>, Slice)> {
        let mut pending = BTreeMap::new();
        let (code, origins, slice, conflict) = if self.eat("if") {
            let outer_branch = self.branch.replace(self.tokens[self.i - 1].start);
            let condition = self.expr(1)?;
            let guard = Recorded(&condition, Some(&self.scalar_inputs)).to_string();
            self.expect("{")?;
            let selector = Selector::of(&condition);
            let entry = selector.as_ref().map(|s| {
                let entry = self.views.clone();
                self.narrow(s, true);
                entry
            });
            let (yes, mut a, mut slice, first) =
                self.slice_range(name, shared, at, &mut pending)?;
            self.expect("}")?;
            self.expect("else")?;
            self.expect("{")?;
            let then_views = entry.map(|entry| std::mem::replace(&mut self.views, entry));
            if let Some(s) = &selector {
                self.narrow(s, false);
            }
            let (no, mut b, alternative, second) =
                self.slice_range(name, shared, at, &mut pending)?;
            if let (Some(s), Some(then_views)) = (selector, then_views) {
                a.selection = Some((s.clone(), true));
                b.selection = Some((s, false));
                for (key, view) in &mut self.views {
                    view.join(&then_views[key]);
                }
            }
            self.expect("}")?;
            self.branch = outer_branch;
            slice.choice = Some((condition, Box::new(alternative)));
            (
                format!("if({guard}) {yes} else {no}"),
                vec![a, b],
                slice,
                second.and(first),
            )
        } else {
            let (code, origin, slice, conflict) =
                self.slice_range(name, shared, at, &mut pending)?;
            (code, vec![origin], slice, conflict)
        };
        let code = format!(
            "{{RangeInputs *const range_recording=&inputs_{name}; range_recording->count=0; {code}}}"
        );
        for (active, id) in pending {
            let mut readers = BTreeSet::from([active]);
            loop {
                let before = readers.len();
                for (reader, view) in &self.views {
                    if view.origins.iter().any(|o| readers.contains(&o.owner)) {
                        readers.insert(reader.clone());
                    }
                }
                if readers.len() == before {
                    break;
                }
            }
            for reader in readers {
                self.views
                    .get_mut(&reader)
                    .unwrap()
                    .pending_ranges
                    .insert(id, at);
            }
        }
        if self.overlap.is_none() {
            self.overlap = conflict;
        }
        let element = self.views.get(name).map_or_else(
            || self.list_element(&origins[0].owner),
            |view| view.element.as_ref(),
        );
        for origin in &origins {
            if self.list_element(&origin.owner) != element {
                return Err(Diagnostic::new(
                    "runtime",
                    format!(
                        "slice `{name}` and owner `{}` must have the same element type",
                        origin.owner
                    ),
                    origin.owner_at,
                    origin.owner_at + origin.owner.len(),
                ));
            }
        }
        self.borrow_flow.push(BorrowFlow::Bind(at));
        Ok((code, origins, slice))
    }

    fn every_derivation_matches(
        &self,
        reader: &str,
        matches: impl Fn(&str, &View, &Origin) -> bool,
    ) -> bool {
        let mut pending = vec![reader];
        let mut seen = BTreeSet::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            let Some(view) = self.views.get(name) else {
                return false;
            };
            for origin in &view.origins {
                if !matches(name, view, origin) {
                    pending.push(&origin.owner);
                }
            }
        }
        true
    }

    fn slice_range(
        &mut self,
        name: &str,
        shared: bool,
        at: usize,
        pending: &mut BTreeMap<String, usize>,
    ) -> Parsed<(String, Origin, Slice, Option<Diagnostic>)> {
        let owner = self.peek().to_owned();
        let owner_at = self.tokens[self.i].start;
        if self
            .views
            .get(name)
            .is_some_and(|v| !v.available.contains(&owner))
        {
            return Err(self.error(&format!("slice `{name}` would outlive owner `{owner}`")));
        }
        let parent = self.views.contains_key(&owner).then(|| owner.clone());
        let dynamic = self.buffers.contains(&owner);
        if dynamic {
            self.check_buffer(&owner)?;
        } else if parent.is_none() && !self.bytes.contains(&owner) {
            return Err(self.error("expected a byte buffer or slice"));
        }
        if !shared && self.views.get(&owner).is_some_and(|view| view.shared) {
            return Err(self.error("cannot borrow a shared slice exclusively"));
        }
        if !shared {
            self.check_task_write(&owner, owner_at)?;
        }
        self.i += 1;
        self.expect("[")?;
        let start = self.expr(1)?;
        self.expect(",")?;
        let count = self.expr(1)?;
        self.expect("]")?;
        let range_end = self.tokens[self.i - 1].start + 1;
        self.use_view(&owner, owner_at)?;
        let capacity = if dynamic {
            usize::MAX
        } else if let Some(view) = self.views.get(&owner) {
            view.capacity
        } else {
            self.vars[&owner]
        };
        let min_start = if let Expr::Number(a) = start { a } else { 0 };
        let min_count = if let Expr::Number(n) = count { n } else { 1 };
        let roots = self.views.get(&owner).map_or_else(
            || BTreeSet::from([owner.clone()]),
            |v| v.roots().cloned().collect(),
        );
        if min_count == 0
            || min_start
                .checked_add(min_count)
                .is_none_or(|end| end > capacity as u64)
        {
            let mut message = format!("slice `{name}` must be nonempty and inside `{owner}`");
            for root in &roots {
                if root != &owner {
                    message += &format!(" (buffer `{root}`)");
                }
            }
            return Err(Diagnostic::new("runtime", message, owner_at, range_end));
        }
        let bounds = match (&start, &count) {
            (Expr::Number(a), Expr::Number(n)) => Some((*a, a + n)),
            _ => None,
        };
        let root = if parent.is_some() {
            format!("root_{owner}")
        } else {
            format!("\"{owner}\"")
        };
        let branch = self
            .branch
            .map_or_else(String::new, |site| format!(" (branch at byte {site})"));
        let inputs = parent
            .as_ref()
            .map_or_else(|| "NULL".to_owned(), |p| format!("&inputs_{p}"));
        let mut code = format!(
            "{{inputs_{name}.parent={inputs}; U start={}; U count={};",
            Recorded(&start, Some(&self.scalar_inputs)),
            Recorded(&count, Some(&self.scalar_inputs))
        );
        if dynamic || bounds.is_none() || parent.is_some() {
            let limit = if dynamic {
                format!("len_{owner}")
            } else if let Some(p) = &parent {
                format!("count_{p}")
            } else {
                capacity.to_string()
            };
            code += &format!(
                "if(!count || start>={limit} || count>{limit}-start) report_failure(\"slice outside buffer\",&inputs_{name},NULL,\"slice outside buffer at byte {owner_at}: `{name}` of `{owner}` (buffer `%s`){branch} start=%llu count=%llu\",{root},(unsigned long long)start,(unsigned long long)count);"
            );
        }
        if let Some(p) = &parent {
            code += &format!("start+=start_{p};");
        }
        let mut disjoint = Vec::new();
        let mut conflict = None;
        let mut live = BTreeSet::new();
        let mut witness = None;
        let overlaps = |origin: &Origin| {
            origin.owner == owner
                && matches!((bounds, origin.bounds), (Some((a, b)), Some((c, d))) if a < d && c < b)
        };
        for (view, active) in &self.views {
            if view == name || shared && active.shared {
                continue;
            }
            let overlap = active.origins.iter().find(|o| overlaps(o));
            if overlap.is_none()
                && !active
                    .origins
                    .iter()
                    .any(|o| o.owner == owner && (bounds.is_none() || o.bounds.is_none()))
            {
                continue;
            }
            let id = *self.range_ids.entry((at, view.clone())).or_insert_with(|| {
                self.range_uses.push(Vec::new());
                self.range_uses.len() - 1
            });
            pending.insert(view.clone(), id);
            let uses = &self.range_uses[id];
            if uses.is_empty() {
                continue;
            }
            let definite = uses
                .iter()
                .find(|usage| self.every_derivation_matches(&usage.reader, |v, _, _| v == view));
            for usage in definite.map_or(uses.as_slice(), std::slice::from_ref) {
                let later = usage.at;
                let mut context = branch.clone();
                if later < at {
                    context.push_str(" on the next loop iteration");
                }
                if let Some(site) = usage.branch.filter(|site| Some(*site) != self.branch) {
                    context += &format!(" (branch at byte {site})");
                }
                if let Some(origin) = overlap {
                    let unavoidable = self
                        .every_derivation_matches(&usage.reader, |v, ancestor, o| {
                            v != name && !(shared && ancestor.shared) && overlaps(o)
                        });
                    let borrow = origin.borrow;
                    let mut details = context.clone();
                    for root in &origin.roots {
                        if root != &owner {
                            details += &format!(" (buffer `{root}`)");
                        }
                    }
                    let diagnostic = Diagnostic::new(
                        "runtime",
                        format!(
                            "slice `{name}` of `{owner}` overlaps active slice `{view}` borrowed at byte {borrow} and used again at byte {later}{details}"
                        ),
                        owner_at,
                        range_end,
                    );
                    if unavoidable {
                        conflict = Some(diagnostic);
                    } else {
                        if definite.is_some() {
                            live.insert(view.as_str());
                        } else if let Some((reader, _)) = self.views.get_key_value(&usage.reader) {
                            live.insert(reader.as_str());
                        }
                        witness = Some(diagnostic);
                    }
                }
                let message = format!(
                    "overlapping slices at byte {owner_at}: `{name}` of `{owner}` conflicts with `{view}` borrowed at byte %llu and used again at byte {later} (buffer `%s`){context}"
                );
                let reader = &usage.reader;
                disjoint.push((view.clone(), reader.clone(), message.clone()));
                code += &format!(
                    "if(inputs_{view}.parent=={inputs} && derived_from(&inputs_{reader},&inputs_{view}) &&
                        (uintptr_t)v_{owner}==base_{view} && start<start_{view}+count_{view} && start_{view}<start+count) {{
                        report_failure(\"overlapping slices\",&inputs_{name},&inputs_{reader},\"{message} buffer_start=%llu count=%llu\",(unsigned long long)borrow_{view},{root},(unsigned long long)start,(unsigned long long)count);
                    }}"
                );
            }
        }
        if conflict.is_none() && !live.is_empty() {
            let mut sites = BTreeMap::new();
            for (view, active) in &self.views {
                for origin in &active.origins {
                    let site = sites.entry(origin.borrow).or_insert_with(|| BorrowSite {
                        view,
                        nonconflicting_parents: Vec::new(),
                    });
                    if view == name || shared && active.shared || !overlaps(origin) {
                        site.nonconflicting_parents.push(
                            self.views
                                .contains_key(&origin.owner)
                                .then_some(origin.owner.as_str()),
                        );
                    }
                }
            }
            if BorrowFlow::unavoidable(&self.borrow_flow, &sites, &live) {
                conflict = witness;
            }
        }
        code += &format!(
            "v_{name}=v_{owner}; base_{name}=(uintptr_t)v_{owner}; start_{name}=start; count_{name}=count; borrow_{name}={owner_at}; root_{name}={root};}}"
        );
        Ok((
            code,
            Origin {
                selection: None,
                owner: owner.clone(),
                owner_at,
                roots,
                bounds,
                borrow: at,
                owner_access: None,
            },
            Slice {
                name: name.into(),
                owner,
                at: owner_at,
                choice: None,
                start,
                count,
                capacity,
                branch,
                disjoint,
            },
            conflict,
        ))
    }
    fn use_view(&mut self, name: &str, at: usize) -> Parsed<()> {
        if !self.reachable {
            return Ok(());
        }
        if let Some(view) = self.views.get_mut(name) {
            let pending = std::mem::take(&mut view.pending_ranges);
            for (index, &bits) in pending.words.iter().enumerate() {
                let mut remaining = bits;
                while remaining != 0 {
                    let id = index * 64 + remaining.trailing_zeros() as usize;
                    remaining &= remaining - 1;
                    if self.range_uses[id].iter().any(|usage| usage.reader == name) {
                        continue;
                    }
                    self.range_uses[id].push(RangeUse {
                        reader: name.to_owned(),
                        at,
                        branch: self.branch,
                    });
                    self.recheck = true;
                }
            }
        }
        self.use_view_once(name, at, &mut BTreeSet::new())
    }
    fn use_view_once(
        &mut self,
        name: &str,
        at: usize,
        visited: &mut BTreeSet<String>,
    ) -> Parsed<()> {
        if let Some(view) = self.views.get_mut(name)
            && visited.insert(name.to_owned())
        {
            view.last_use = at;
            view.check_use(name, false, self.branch)?;
            let owners: BTreeSet<_> = view.origins.iter().map(|o| o.owner.clone()).collect();
            for owner in owners {
                self.use_view_once(&owner, at, visited)?;
            }
        }
        Ok(())
    }
    fn access(&mut self, name: &str, at: usize, action: Access) -> Parsed<()> {
        if !self.reachable {
            return Ok(());
        }
        self.use_view(name, at)?;
        if !matches!(action, Access::Read) {
            self.check_task_write(name, at)?;
        }
        self.record_access(name, at, action);
        Ok(())
    }

    fn record_access(&mut self, name: &str, at: usize, action: Access) {
        for view in self.views.values_mut() {
            if matches!(action, Access::Write) {
                for origin in &mut view.origins {
                    if matches!(&origin.selection, Some((Selector::Scalar(s), _)) if s == name) {
                        origin.selection = None;
                    }
                }
            }
            if matches!(action, Access::Read) && view.shared {
                continue;
            }
            for origin in view.origins.iter_mut().filter(|o| o.owner == name) {
                origin.owner_access.get_or_insert(OwnerAccess {
                    at,
                    action,
                    branch: self.branch,
                });
            }
        }
    }
    fn variable(&mut self) -> Parsed<Expr> {
        let start = self.tokens[self.i].start;
        let name = self.peek().to_owned();
        if self.is_payload(&name) {
            return Err(self.error("transfer a task value with move"));
        }
        if let Some(module) = self.transfers.get(&name) {
            return Err(self.error(&format!("{module} outcomes are read-only")));
        }
        if self.deadlines.contains(&name) {
            return Err(self.error("use `clock.remaining_ns` to read a deadline"));
        }
        if self.tasks.handles.contains_key(&name) {
            return Err(self.error("task handle cannot be used as a scalar; use join"));
        }
        let len = *self
            .vars
            .get(&name)
            .ok_or_else(|| self.error("expected a declared variable"))?;
        let buffer = self.buffers.contains(&name);
        if buffer {
            self.check_buffer(&name)?;
        }
        self.i += 1;
        if len == 0 && !buffer {
            return Ok(Expr::Var(name));
        }
        let snapshot = self.snapshots.contains_key(&name);
        let index = if snapshot {
            Expr::Number(0)
        } else {
            self.expect("[")?;
            let index = self.expr(1)?;
            self.expect("]")?;
            index
        };
        let span = start..self.tokens[self.i - 1].start + 1;
        let checked = |index: Expr, bound, inputs: &BTreeSet<String>| {
            let value = Recorded(&index, Some(inputs)).to_string();
            Box::new(Expr::Offset(
                Box::new(index),
                name.clone(),
                Box::new(IndexSite { span, value, bound }),
            ))
        };
        if let Some(element) = self
            .snapshots
            .get(&name)
            .or_else(|| self.list_element(&name))
            .cloned()
        {
            self.expect(".")?;
            let record = &self.records[&element];
            let &(offset, kind) = record
                .fields
                .get(self.peek())
                .ok_or_else(|| self.error(&format!("unknown field of `{element}`")))?;
            self.i += 1;
            let index = if buffer || snapshot {
                index
            } else {
                *checked(index, IndexBound::Slice, &self.scalar_inputs)
            };
            return Ok(Expr::ListField(
                name,
                Box::new(index),
                record.size,
                offset,
                kind,
            ));
        }
        if buffer {
            let index = checked(index, IndexBound::Buffer, &self.scalar_inputs);
            return Ok(Expr::BufferIndex(name, index));
        }
        if let Some(view) = self.views.get(&name) {
            let offset = checked(index, IndexBound::Slice, &self.scalar_inputs);
            let mut roots = view.roots();
            if let Some(root) = roots.next()
                && roots.next().is_none()
                && self.bytes.contains(root)
            {
                return Ok(Expr::Index(root.clone(), offset, self.vars[root]));
            }
            return Ok(Expr::BufferIndex(name, offset));
        }
        let index = if self.bytes.contains(&name) {
            checked(index, IndexBound::Bytes(len), &self.scalar_inputs)
        } else {
            Box::new(index)
        };
        Ok(Expr::Index(name, index, len))
    }
    fn deadline_name(&mut self) -> Parsed<String> {
        if !self.deadlines.contains(self.peek()) {
            return Err(self.error("expected a deadline created by `clock.deadline_ns`"));
        }
        let name = self.peek().to_owned();
        self.i += 1;
        Ok(name)
    }
    fn clock_binding(&mut self, name: String) -> Parsed<(String, Step)> {
        if !self.services.imports.contains(&"std.v1.clock") {
            return Err(self.error("declare `import std.v1.clock;` at the start of the program"));
        }
        let at = self.tokens[self.i].start;
        self.services.clock_call.get_or_insert(at);
        self.i += 2;
        let op = self.tokens[self.i];
        if op.text.is_empty() {
            return Err(self.error("expected a clock operation"));
        }
        self.i += 1;
        self.expect("(")?;
        self.wall_clock |= op.text == "wall_ns";
        self.monotonic_clock |= op.text != "wall_ns";
        let call = match op.text {
            "wall_ns" => "clock_ns(CLOCK_REALTIME)".to_owned(),
            "monotonic_ns" => "clock_ns(CLOCK_MONOTONIC)".to_owned(),
            "deadline_ns" => {
                let duration = self.expr(1)?;
                self.deadlines.insert(name.clone());
                format!("deadline_ns({duration})")
            }
            "remaining_ns" => format!("remaining_ns(v_{})", self.deadline_name()?),
            _ => {
                return Err(Diagnostic::new(
                    "runtime",
                    "expected `wall_ns`, `monotonic_ns`, `deadline_ns` or `remaining_ns`",
                    op.start,
                    op.start + op.text.len(),
                ));
            }
        };
        self.expect(")")?;
        self.expect(";")?;
        let code = format!("U v_{name}={call};");
        self.vars.insert(name, 0);
        Ok((
            code,
            Step::Service("clock readings are", at..self.tokens[self.i - 2].start + 1),
        ))
    }
    fn select_stdin(&mut self, format: StdinFormat) -> Parsed<()> {
        if self.stdin_format.is_some_and(|previous| previous != format) {
            return Err(
                self.error("cannot mix `stream.read_utf8` with byte or list reads on stdin")
            );
        }
        self.stdin_format = Some(format);
        Ok(())
    }
    fn borrowed_range(&mut self, access: Access, expected: &str) -> Parsed<(String, String)> {
        let name = self.peek().to_owned();
        if !self.bytes.contains(&name) {
            return Err(self.error(expected));
        }
        self.access(&name, self.tokens[self.i].start, access)?;
        self.i += 1;
        self.expect(",")?;
        let start = self.expr(1)?;
        self.expect(",")?;
        let len = self.expr(1)?;
        let args = format!("v_{name},sizeof v_{name},{start},{len}");
        Ok((name, args))
    }

    fn transfer_call(&self) -> bool {
        matches!(self.peek(), "store" | "stream" | "file" | "http" | "tcp")
            && !self.vars.contains_key(self.peek())
            && self.tokens[self.i + 1].text == "."
    }
    fn transfer_binding(&mut self, name: String) -> Parsed<(String, Step)> {
        let file = self.peek() == "file";
        let (module, import) = match self.peek() {
            "store" => ("store", "std.v1.store"),
            "file" => ("file", "std.v1.file"),
            "http" => ("http", "std.v1.http"),
            "tcp" => ("tcp", "std.v1.tcp"),
            _ => ("stream", "std.v1.stream"),
        };
        if !self.services.imports.contains(&import) {
            return Err(self.error(&format!(
                "declare `import {import};` at the start of the program"
            )));
        }
        if self.in_scope() || self.walking || self.lines || self.document || self.json {
            return Err(self.error(&format!(
                "{module} transfers require serial execution outside input readers and task scopes",
            )));
        }
        let at = self.tokens[self.i].start;
        self.i += 2;
        if module == "store" {
            return self.store_binding(name, at);
        }
        let op = self.peek().to_owned();
        if module == "tcp" {
            return self.tcp_binding(name, at, &op);
        }
        let service = match op.as_str() {
            "get" if module == "http" => "http",
            _ if module == "http" => return Err(self.error("expected `http.get`")),
            "read" | "read_at" if file => "file_read",
            "create" if file => "file_create",
            "replace" if file => "file_replace",
            _ if file => {
                return Err(self.error(
                    "expected `file.read`, `file.read_at`, `file.create` or `file.replace`",
                ));
            }
            "read" | "read_utf8" | "close_input" => "stdin",
            "write" | "flush" | "close" => "stdout",
            "write_error" | "flush_error" | "close_error" => "stderr",
            _ => return Err(self.error("expected a stream read, write, flush or close operation")),
        };
        let utf8 = op == "read_utf8";
        if utf8 {
            self.select_stdin(StdinFormat::Utf8)?;
        } else if !file && op == "read" {
            self.select_stdin(StdinFormat::Bytes)?;
        }
        self.i += 1;
        self.services
            .transfers
            .entry(service)
            .or_insert((at, module));
        self.expect("(")?;
        let store_write =
            module == "stream" && matches!(op.as_str(), "write" | "write_error") && self.is_store();
        let call = if op.starts_with("close") {
            format!("stream_close({service})")
        } else if matches!(op.as_str(), "flush" | "flush_error") {
            format!("stream_flush({service})")
        } else if store_write {
            let owner = self.store_owner()?;
            self.expect(",")?;
            let start = self.expr(1)?;
            self.expect(",")?;
            let size = self.expr(1)?;
            format!("store_write({service},&v_{owner},{start},{size})")
        } else if utf8 {
            let data = self.peek().to_owned();
            let capacity = self.vars.get(&data).copied().unwrap_or(0);
            if !(1..=65536).contains(&capacity)
                || self.bytes.contains(&data)
                || self.views.contains_key(&data)
                || self.snapshots.contains_key(&data)
            {
                return Err(self.error("expected a fixed scalar array"));
            }
            self.access(&data, self.tokens[self.i].start, Access::Write)?;
            self.i += 1;
            self.expect(",")?;
            let limit = self.expr(1)?;
            format!("stream_read_utf8(v_{data},{capacity},{limit})")
        } else {
            let path = if file || module == "http" {
                if self.peek().parse::<u64>() == Ok(0) {
                    return Err(
                        self.error(&format!("expected {module} argument index starting at 1"))
                    );
                }
                let index = self.number()?;
                self.expect(",")?;
                Some(index)
            } else {
                None
            };
            let data = self.peek().to_owned();
            if !self.bytes.contains(&data) {
                return Err(self.error("expected a fixed bytes array"));
            }
            let access = if matches!(op.as_str(), "read" | "read_at" | "get") {
                Access::Write
            } else {
                Access::Read
            };
            self.access(&data, self.tokens[self.i].start, access)?;
            self.i += 1;
            self.expect(",")?;
            let first = self.expr(1)?;
            if let Some(index) = path {
                let args = format!("{index}ULL,v_{data},sizeof v_{data},{first}");
                match op.as_str() {
                    "get" => {
                        self.serial_http = true;
                        self.expect(",")?;
                        let headers = self.expr(1)?;
                        self.expect(",")?;
                        let connect_ms = self.expr(1)?;
                        self.expect(",")?;
                        let end = self.deadline_name()?;
                        format!("http_get({args},{headers},{connect_ms},v_{end})")
                    }
                    "read" => format!("file_read({args})"),
                    "read_at" => {
                        self.expect(",")?;
                        let limit = self.expr(1)?;
                        format!("file_input({args},{limit},0)")
                    }
                    "create" => format!("file_output({args},0)"),
                    "replace" => format!("file_output({args},1)"),
                    _ => unreachable!(),
                }
            } else {
                self.expect(",")?;
                let size = self.expr(1)?;
                format!("stream_transfer({service},v_{data},sizeof v_{data},{first},{size})")
            }
        };
        self.expect(")")?;
        self.expect(";")?;
        self.vars.insert(name.clone(), 0);
        self.transfers.insert(
            name.clone(),
            if utf8 {
                "utf8"
            } else if store_write {
                "store write"
            } else {
                module
            },
        );
        let label = match service {
            "file_read" => "file input is",
            "file_create" | "file_replace" => "file output is",
            _ => "stream transfers are",
        };
        let step = Step::Service(label, at..self.tokens[self.i - 2].start + 1);
        let ty = if module == "http" {
            "HttpResult"
        } else {
            "Transfer"
        };
        Ok((format!("{ty} v_{name}={call};"), step))
    }
    fn atom(&mut self) -> Parsed<Expr> {
        let atom_start = self.tokens[self.i].start;
        if let Some(&(id, arity)) = self.package_calls.and_then(|calls| calls.get(self.peek()))
            && self.tokens[self.i + 1].text == "("
        {
            self.i += 2;
            let mut args = Vec::new();
            for i in 0..arity {
                if i > 0 {
                    self.expect(",")?;
                }
                args.push(self.expr(1)?);
            }
            self.expect(")")?;
            return Ok(Expr::Package(id, args));
        }
        if let Some(&module) = self.transfers.get(self.peek())
            && self.vars.contains_key(self.peek())
        {
            let name = self.peek().to_owned();
            self.i += 1;
            self.expect(".")?;
            let field = self.peek().to_owned();
            let valid = match field.as_str() {
                _ if module == "native owner" => matches!(field.as_str(), "ok" | "status"),
                _ if module == "native" => {
                    matches!(field.as_str(), "ok" | "status" | "count" | "value")
                }
                _ if module == "store owner" => {
                    matches!(field.as_str(), "ok" | "host_error" | "size_limit")
                }
                _ if module == "store" => matches!(
                    field.as_str(),
                    "ok" | "count" | "invalid_state" | "size_limit" | "host_error"
                ),
                _ if matches!(module, "tcp" | "tcp connection") => tcp::field(&field),
                _ if module == "http" => matches!(
                    field.as_str(),
                    "ok" | "status"
                        | "status_error"
                        | "count"
                        | "size_limit"
                        | "timeout"
                        | "host_error"
                        | "invalid_data"
                        | "missing"
                        | "transport_error"
                ),
                "ok" | "count" | "offset" | "read" | "close" | "permission_denied" | "timeout"
                | "interrupted" | "host_error" | "size_limit" => true,
                "scalars" | "invalid_data" | "truncated" => module == "utf8",
                "closed" | "stdin" | "eof" => module != "file",
                "write" | "flush" | "zero_progress" => module != "utf8",
                "open" | "missing" | "exists" | "commit" | "uncertain" | "published" => {
                    module == "file"
                }
                "invalid_state" => module == "store write",
                "stdout" | "stderr" => matches!(module, "stream" | "store write"),
                _ => false,
            };
            if !valid {
                let article = if module == "http" { "an" } else { "a" };
                return Err(self.error(&format!("expected {article} {module} outcome field")));
            }
            self.i += 1;
            return Ok(Expr::Transfer(name, field));
        }
        if self.transfer_call() {
            return Err(self.error(&format!(
                "bind a {} outcome with `let` before using it in a pure expression",
                self.peek()
            )));
        }
        if self.peek() == "clock" && self.tokens[self.i + 1].text == "." {
            return Err(
                self.error("bind a clock reading with `let` before using it in a pure expression")
            );
        }
        if self.peek() == "output" && self.tokens[self.i + 1].text == "." {
            return Err(self.error("output calls are not allowed in a pure expression"));
        }
        if self.eat("(") {
            let e = self.expr(1)?;
            self.expect(")")?;
            return Ok(e);
        }
        if self.peek().starts_with(|c: char| c.is_ascii_digit()) {
            return Ok(Expr::Number(self.number()?));
        }
        let op = self.peek().to_owned();
        if op == "refusal" && self.tokens[self.i + 1].text == "(" {
            let at = self
                .refusal
                .ok_or_else(|| self.error("refusal() requires a buffer failure block"))?;
            self.i += 2;
            self.expect(")")?;
            return Ok(Expr::Refusal(at));
        }
        if matches!(op.as_str(), "len" | "capacity") && self.tokens[self.i + 1].text == "(" {
            self.i += 2;
            let name = self.peek().to_owned();
            self.check_buffer(&name)?;
            self.access(&name, self.tokens[self.i].start, Access::Read)?;
            self.i += 1;
            self.expect(")")?;
            if op == "capacity"
                && let Some(collection) = self.lists.get(&name)
            {
                return Ok(Expr::Binary(
                    "/".into(),
                    Box::new(Expr::BufferSize(name, "cap")),
                    Box::new(Expr::Number(self.records[&collection.element].size as u64)),
                    atom_start..self.tokens[self.i - 1].start + 1,
                ));
            }
            return Ok(Expr::BufferSize(
                name,
                if op == "len" { "len" } else { "cap" },
            ));
        }
        if matches!(
            op.as_str(),
            "byte" | "length" | "find" | "matches" | "line_number"
        ) && !self.lines
        {
            return Err(self.error("line operation outside lines"));
        }
        if matches!(
            op.as_str(),
            "json_kind" | "json_size" | "json_bits" | "json_hash"
        ) {
            if !self.json {
                return Err(self.error("JSON value outside json"));
            }
            self.i += 1;
            return Ok(Expr::Json(op[5..].to_string()));
        }
        if self.eat("wrapping_add") {
            self.expect("(")?;
            let a = self.expr(1)?;
            self.expect(",")?;
            let b = self.expr(1)?;
            self.expect(")")?;
            return Ok(Expr::Binary(
                op,
                Box::new(a),
                Box::new(b),
                atom_start..self.tokens[self.i - 1].start + 1,
            ));
        }
        if self.eat("length") {
            return Ok(Expr::Length);
        }
        if self.eat("line_number") {
            return Ok(Expr::Call(
                "line_number".into(),
                Box::new(Expr::Number(0)),
                None,
            ));
        }
        if self.eat("matches") {
            self.regex = true;
            self.expect("(")?;
            let n = self.number()?;
            self.expect(")")?;
            return Ok(Expr::Call(op, Box::new(Expr::Number(n)), None));
        }
        if self.eat("arg") {
            let start = self.tokens[self.i - 1].start;
            self.expect("(")?;
            let index = self.expr(1)?;
            self.expect(")")?;
            let end = self.tokens[self.i - 1].start + 1;
            return Ok(Expr::Arg(Box::new(index), start..end));
        }
        if self.eat("byte") || self.eat("arg_is") || self.eat("find") {
            self.expect("(")?;
            let a = self.expr(1)?;
            let extra = if matches!(op.as_str(), "arg_is" | "find") {
                self.expect(",")?;
                Some(self.string()?)
            } else {
                None
            };
            self.expect(")")?;
            return Ok(Expr::Call(op, Box::new(a), extra));
        }
        let at = self.tokens[self.i].start;
        let value = self.variable()?;
        self.access(&op, at, Access::Read)?;
        Ok(value)
    }
    fn expr(&mut self, min: u8) -> Parsed<Expr> {
        self.expression(min, false)
    }
    fn expression(&mut self, min: u8, output: bool) -> Parsed<Expr> {
        self.enter()?;
        let start = self.i;
        let mut lhs = self.atom()?;
        if lhs.is_string_key() && (!output || self.peek() != ")") {
            let field = self.tokens[self.i - 1];
            return Err(Diagnostic::new(
                "runtime",
                "expected an integer, found a string key",
                field.start,
                field.start + field.text.len(),
            ));
        }
        let mut count = 0;
        loop {
            let op = self.peek();
            let prec = crate::syntax::PRECEDENCE(op);
            if prec == 0 || prec < min {
                break;
            }
            count += 1;
            if count > 128 || self.i - start > 512 {
                return Err(self.error("split this expression into smaller statements"));
            }
            let op = op.to_owned();
            self.i += 1;
            let rhs = self.expr(prec + 1)?;
            let last = self.tokens[self.i - 1];
            lhs = Expr::Binary(
                op,
                Box::new(lhs),
                Box::new(rhs),
                self.tokens[start].start..last.start + last.text.len(),
            );
        }
        self.depth -= 1;
        Ok(lhs)
    }
}
