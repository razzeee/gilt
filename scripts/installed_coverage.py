CHECKS = {
    "usage": "Compare exit status and streams with reviewed help, version and diagnostic text.",
    "editor": "Replay open, broken edit and repair. Check reply IDs, ranges and cleared diagnostics.",
    "workspace": "Edit and repair an imported module. Check changed indices and diagnostics on every JSON line.",
    "init": "Create a project in an empty directory. Check the manifest, example and trusted contracts.",
    "doc": "Document two exported functions. Compare names, types and prose with the source.",
    "induction": "Break the inductive step while preserving initialization. Check the failing obligation.",
    "project": "Use a two-file project and a nested selection. Check file IDs, phases and final status.",
    "domain": "Use a byte identity wrong only at 255. Check the input count, witness and source span.",
    "examples": "Select passing and failing examples. Check exact IDs, output and retry after repair.",
    "bench": "Count selected workloads and samples. Reject an incorrect answer before saving results.",
    "format": "Check the exact diff, unchanged input in check mode and idempotent second write.",
    "lint": "Change one reviewed comment. Check diagnostic code, span and exit under the selected policy.",
    "proof": "Break and repair a callee under fixed contracts. Check proof scope and replay the witness.",
    "contract": "Weaken one clause under fixed examples. Check the changed clause and distinguishing input.",
    "edit": "Change one body under a pinned baseline. Check output bytes and refuse a stale input.",
    "store": "Transfer once and retry the same ID. Check both balances and the persisted transaction count.",
    "history": "Replay two recorded events. Check order, values and final counts against the input.",
    "audit": "Use a weak byte inequality and a skipped non-byte function. Check the hint and both name lists.",
    "certificate": "Check the Boolean obligation, then alter a certificate step and require replay failure.",
    "build": "Build byte identity under pinned contracts. Check artifact set, ABI and validation scope.",
    "validation": "Alter one byte result in a built program. Require rejection with the differing input.",
    "native": "Compare the compiled identity with all 256 expected byte results and check the reported count.",
    "runtime": "Run a guarded increment. Check output at zero and the trap at overflow on each backend.",
    "reject": "Violate only the named rule. Check exit, diagnostic and unchanged output against a valid control.",
    "seed": "Rebuild twice offline and run the relocated second stage after removing the first.",
    "cache": "Compare warm and clean diagnostics after changing a modular callee and then repairing it.",
    "publication": "Interrupt a staged build and remove a required tool. Check cleanup and prior output bytes.",
}


def follow_up():
    production = {}

    def command(task, name, flags=""):
        production[name] = task
        if flags:
            for flag in flags.split("|"):
                production[f"{name} {flag}"] = task

    for name in ("(no arguments)", "--help", "--version", "-V", "skills"):
        command("usage", name)
    command("usage", "help", "COMMAND|--json|COMMAND --json")
    command("editor", "lsp (JSON-RPC)")
    command("workspace", "workspace MANIFEST (JSONL)")
    command("domain", "check FILE", "--json")
    command("project", "check FILE --edition 1 --json")
    command("domain", "test FILE", "--json")
    command("examples", "samples FILE", "--json")
    command("bench", "bench FILE", "--json")
    command("format", "fmt FILE", "--check")
    command("lint", "lint FILE",
            "--json|--deny-comments|--deny-implementation-comments|--changed-since REF|--")
    command("proof", "prove FILE", "--baseline FILE|--emit DIR|--modular|--json")
    command("contract", "baseline FILE", "--out FILE|--pin-dependencies|--modular|--json")
    command("edit", "preview FILE (JSON)",
            "--function NAME|--baseline FILE|--expect SHA256|--body EXPR|--prove|--no-replay|--json")
    command("contract", "contract-alternatives FILE", "--examples FILE|--json")
    command("contract", "contract-compare OLD NEW", "--function NAME|--json")
    command("contract", "contract-quality FILE", "--strict|--json")
    for name in ("chunk BASE CANDIDATE", "merge BASE CHUNK..."):
        command("edit", name, "--baseline FILE|--out FILE|--modular|--json")
    command("bench", "bench-workflow MANIFEST", "--out FILE|--rounds N|--json")
    command("native", "native-check FILE (JSON)", "--out DIR")
    command("validation", "validate-translation SOURCE EXECUTABLE (JSON)")
    for action in ("init SENDER RECIPIENT", "read", "transfer ID AMOUNT BOOL"):
        command("store", f"store DIR {action} (JSON)")
    command("audit", "audit FILE (JSON)")
    command("history", "history FILE", "--json|--jsonl")
    command("certificate", "obligation FILE",
            "--function NAME|--baseline FILE|--out FILE|--check FILE|--generate FILE|--replay FILE|--json")
    build = ("--target TARGET|--out DIR|--backend BACKEND|--emit KIND|--require-translation-validation|"
             "--translation-timeout-ms N|--require-replay FILE|--replay-timeout-ms N")
    command("build", "build --list-targets")
    command("build", "build FILE", "--baseline FILE|--view FILE|--target TARGET ...|" + build)
    command("runtime", "runtime FILE",
            "--verify (JSON)|--baseline FILE|--backend c|--backend direct|--out DIR|--emit sharedlib|--emit module")
    def project(task, name, options):
        flags = ["--edition 1", *options.split("|")] if options else ["--edition 1"]
        command(task, name, "|".join(flags))
        for format_flag in ("--json", "--jsonl"):
            production[f"{name} {format_flag}"] = task
            for flag in flags:
                production[f"{name} {flag} {format_flag}"] = task

    for task, name, options in (
        ("init", "init [PATH]", ""),
        ("usage", "explain CODE", ""),
        ("project", "check [PATH]", ""),
        ("domain", "exhaustive [PATH]", ""),
        ("examples", "test [PATH]", "--list|--filter TEXT|--exact ID|--failed|--show-output"),
        ("bench", "bench [PATH]", "--list|--filter TEXT|--exact ID|--target interpreter|"
         "--target native|--target wasm|--samples N|--save FILE|--compare FILE"),
        ("format", "fmt [PATH]", "--check|--diff"),
        ("lint", "lint [PATH]", "--deny-warnings|--deny-comments|--deny-implementation-comments|"
         "--changed-since REF|--reviewed-comments REF"),
        ("proof", "verify [PATH]", "--changed-since REF|--reviewed-comments REF|--trusted-ref REF|--modular"),
        ("doc", "doc [PATH]", ""),
        ("induction", "induction FILE", ""),
    ):
        project(task, name, options)
        command("usage", name + " --help", "--json")
    for task, name, options in (
        ("project", "check", ""), ("proof", "prove", ""), ("domain", "exhaustive", ""),
        ("examples", "test", "--filter TEXT|--exact ID|--examples FILE"),
        ("build", "build", "--baseline FILE|" + build),
        ("proof", "verify", "--trusted-ref REF|--allow-compatible|" + build),
    ):
        project(task, f"--cli-version 2 {name} [PATH]", options)

    targets = {"linux-x86_64 alias native", "native exe c", "native exe llvm",
               "windows-x86_64 sharedlib llvm", "macos-arm64 sharedlib llvm",
               "web module javascript", "wasm module wasm", "all"}
    for emit in ("exe", "module", "object", "staticlib", "sharedlib"):
        targets.add(f"all --emit {emit}")
    executables = ("native", "linux-arm64", "macos-arm64", "macos-x86_64",
                   "windows-arm64", "windows-x86_64")
    targets.update(f"{host} exe direct" for host in executables)
    targets.update(f"{host} {emit} direct" for host in ("native", "linux-arm64")
                   for emit in ("object", "sharedlib"))
    targets.add("native staticlib direct")
    rejections = {
        "linux-x86_64 module", "web exe", "wasm exe", "web or wasm with explicit backend",
        "unsupported target/emit/backend tuple", "--target both", "--view without scalar web",
        "file build without baseline", "existing output",
        "repeated option except repeatable targets and preview bodies",
        "timeout without required check", "unsupported or incomplete required translation",
        "stale or invalid replay", "multi-file replay", "changed protected input",
        "protected verify without trusted ref", "protected build without output or required check",
        "protected build with compatible review", "runtime baseline without verify",
        "runtime baseline same as source", "runtime module with verify or backend",
        "runtime sharedlib with verify or direct", "runtime backend without output",
        "runtime verification of JSON operations", "runtime module contracts, generics or recursion",
        "runtime sharedlib contracts, recursion or values above 1024 words",
        "Wasm preconditions", "Wasm non-scalar source", "ABI v1 named records or enums",
        "Linux arm64 or macOS executable outside unary byte arithmetic without preconditions",
        "Windows executable outside unary byte or u64 identity or constant without preconditions",
        "LLVM cross-library outside Boolean or byte identity or constant",
        "generic symbolic proof or export", "workspace import of named enum",
        "exhaustive domain above 65536", "unsupported symbolic domain", "vacuous precondition",
        "unsupported certificate fragment", "examples with multiple files", "empty test selection",
        "unknown edition or CLI version", "--json with --jsonl", "conflicting test selectors",
        "--check with --diff", "conflicting comment policies", "--changed-since with --reviewed-comments",
        "lint --changed-since without policy",
    }
    rejections.update(f"{host} module" for host in executables)
    standalone = {
        "-h": "usage", "workspace --help": "usage", "build --help": "usage",
        "bootstrap OUTPUT": "seed", "bootstrap STAGE OUTPUT": "seed", "rebuild OUTPUT": "seed",
        "rebuild OUTPUT --backend c": "seed", "rebuild OUTPUT --backend direct": "seed",
        "prove SOURCE --modular --recheck SOURCE": "cache", "prove SOURCE --baseline SOURCE": "proof",
        "build SOURCE": "build", "build SOURCE --baseline SOURCE": "build",
        "build SOURCE --baseline JSON": "build", "build SOURCE --target TARGET ...": "build",
        "build SOURCE --json": "build", "build --source FILE": "build", "wasm module c": "build",
        "all (native web wasm)": "build", "all --emit exe (native)": "build",
        "all --emit module (web wasm)": "build", "missing tool": "publication",
        "interrupted publication": "publication", "reject --recheck without --modular": "reject",
        "reject exhaustive test FILE": "reject",
        "reject --require-translation-validation": "reject", "reject --require-replay": "reject",
        "reject invalid arguments": "reject", "reject repeated option": "reject",
        "reject unknown command": "reject", "reject runtime without output": "reject",
        "reject unsupported target or backend": "reject",
    }
    for prefix in ("build --source FILE", "build SOURCE"):
        for option in ("--target all", "--target web --target wasm", "--target web",
                       "--target wasm", "--backend direct", "--backend c"):
            standalone[f"{prefix} {option}"] = "build"
            standalone[f"{prefix} {option} --json"] = "build"
    for flag in ("--trusted-ref REF", "--json", "--target TARGET", "--target TARGET ...",
                 "--emit KIND", "--backend BACKEND", "--out DIR"):
        standalone["build --source FILE " + flag] = "build"
    return {"production": production, "targets": dict.fromkeys(sorted(targets), "build"),
            "rejections": dict.fromkeys(sorted(rejections), "reject"), "standalone": standalone}
