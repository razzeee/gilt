FILE_CHECKS = {
    "test FILE --json (passing example)": "Run test typical { true } alone. Require exit 0, one passing example, no functions and no diagnostics.",
    "test FILE --json (repaired identity)": "Replace the faulty branch with x. Keep the contract and example at 7. Require exit 0, all 256 inputs verified and one passing example.",
    "check FILE (repaired identity)": "Keep the contract and example, replace the faulty branch with x. Require exit 0, 256 admitted of 256 and zero tests run.",
    "check FILE --json (byte witnesses)": "For each byte i require x != i on identity. Expect witness i and i + 1 admitted inputs.",
    "check FILE --json (arithmetic)": "Check x+1, y-1 and 1/z on bytes. Require arithmetic spans and witnesses x=255, y=0 and z=0 with counts 256, 1 and 1.",
    "check FILE --json (domains)": "Check ordered byte pairs, Boolean negation, an empty contract, three arguments with 131072 inputs, u64 and Option<u8>. Require counts 32896 and 2, vacuity, two limits and an unsupported domain.",
    "check --json FILE": "With a broken sibling test, select src/main.gilt. Require only its passing types phase.",
    "check FILE --json (project)": "Select the same src/main.gilt with a broken sibling test. Require exhaustive-verification evidence and exit 0.",
    "check FILE (arithmetic budget exhausted)": "Set GILT_ARITHMETIC_WORDS=1 for byte identity ensuring result+1>x. Require exit 2, empty stdout and an incomplete check diagnostic.",
    "check FILE (i8 and invalid i7)": "Verify signed identity on all 256 i8 inputs. Separately reject i7 with exit 2, empty stdout and an invalid parameter type at bytes 7..9.",
    "unsupported exhaustive domain": "Check Option<u8> identity. Require unsupported-domain and inconclusive status with zero admitted inputs.",
    "build --source FILE --json (missing solver)": "Build src/main.gilt with GILT_Z3=missing-z3. Require exit 3, incomplete JSON status and no output directory.",
}

FIXTURES = {
    "package api": "Export byte identity and keep its helper private. Check the signature, range and dependencies.",
    "package baseline": "Verify 1.0.0 against an empty external history. Reject a partial restore of its published docs.",
    "package diff": "Narrow the discount limit from 50 to 30. Require a major change and a witness between 31 and 50.",
    "package bump": "Widen the limit from 50 to 100 at 1.0.0. Expect only a version edit to 1.1.0 and no second edit.",
    "package publish": "Publish an approved 1.0.0. Reject version reuse and compare all stored bytes with the first publication.",
    "package consumer": "Reduce a limit to 30. Check callers capped at 30 and 31. Expect success and upgrade failure respectively.",
    "docs": "Check the discount signature, description, example and proof scope against the public source.",
    "usage": "Compare both streams and exit with the reviewed command synopsis, including option spelling.",
    "--version": "Compare the printed version with the pinned release and require empty stderr.",
    "-V": "Require identical version text and exit status to the reviewed long form.",
    "skills": "Compare the bundled guidance byte for byte with the reviewed skill.",
    "explain CODE": "Explain postcondition. Check the code, cause and repair against the reviewed diagnostic.",
    "check FILE --edition 1 --json": "Type-check the boundary fault. Expect one passing types result and exit 0.",
    "editor": "Replay open, broken edit and repair. Check reply IDs, ranges and cleared diagnostics.",
    "workspace": "Edit and repair an imported module. Check changed indices and diagnostics on every JSON line.",
    "init": "Create a project in an empty directory. Check the manifest, example and trusted contracts.",
    "doc": "Document two exported functions. Compare names, types and prose with the source.",
    "induction": "Break the inductive step while preserving initialization. Check the failing obligation.",
    "project": "Use a two-file project and a nested selection. Check file IDs, phases and final status.",
    "domain": "Use a byte identity wrong only at 255. Check the input count, witness and source span.",
    "file-test": "Use an example passing at 7 and identity wrong at 255. Require exit 1, one passing example, the span and witness 255.",
    "samples": "Run only the passing example at 7 on identity wrong at 255. Require one pass and no exhaustive claim.",
    "examples": "Use tests/a.gilt::one returning true and tests/b.gilt::two returning false. Check IDs and selected counts.",
    "bench": "Run byte identity and negation benchmarks. Check workload IDs, sample counts and results against the inputs.",
    "format": "Format fn f(x:u8)->u8{x}. Compare bytes with reviewed formatting and check a second pass is clean.",
    "lint": "Change one reviewed comment. Check diagnostic code, span and exit under the selected policy.",
    "proof": "Break and repair a callee under fixed contracts. Check proof scope and replay the witness.",
    "modular": "Give an identity callee only a tautological guarantee. Require contract-insufficient in the caller, then prove it with result == x.",
    "verify": "Edit a protected contract and matching example together. Require refusal against the trusted revision and pass after restoration.",
    "baseline": "Reject a false guarantee, a failing example and a missing solver without creating a file. Record verified contracts and reject a changed guarantee on reuse.",
    "workspace-preview": "Change an imported byte identity to return bool, then restore it. Preview the same call twice. Check the type error, pending proof and unchanged files.",
    "alternatives": "Give byte identity a single example at zero. Check that each alternative admits the example and differs on another input.",
    "compare": "Weaken byte identity to result >= x. Check the changed clause and validate a distinguishing input and result.",
    "quality": "Compare a tautological guarantee with byte identity. Require a weakness diagnostic only for the tautology.",
    "preview": "Replace identity with zero under a pinned baseline. Check the failing input and unchanged source bytes.",
    "chunk": "Edit one of two bodies. Check only that body enters the chunk and a contract edit fails.",
    "merge": "Merge two disjoint body edits and check both output bodies. Reject conflicting edits to one function.",
    "store-init": "Initialize balances 9 and 2. Read back both values and an empty transaction history.",
    "store-read": "Read twice after a transfer of 3 out of 9 to a recipient with 2. Require balances 6 and 5 and unchanged store bytes.",
    "store-transfer": "Transfer once and retry the same ID. Check both balances and the persisted transaction count.",
    "history": "Replay two recorded events. Check order, values and final counts against the input.",
    "audit": "Use a weak byte inequality and a skipped non-byte function. Check the hint and both name lists.",
    "certificate": "Export Boolean negation. Check its obligation against both inputs and the selected function name.",
    "build": "Build byte identity under pinned contracts. Inspect the requested artifact format and check all 256 results.",
    "targets": "Compare target, format and backend tuples with the reviewed target list. Require no artifacts.",
    "validation": "Alter one byte result in a built program. Require rejection with the differing input.",
    "native": "Compare the compiled identity with all 256 expected byte results and check the reported count.",
    "runtime": "Run a guarded increment. Check output at zero and the trap at overflow on each backend.",
    "seed": "Rebuild twice offline and run the relocated second stage after removing the first.",
    "cache": "Break a modular callee, then repair it. Compare each cache result with a clean proof. Check caller invalidation and unrelated hits.",
    "missing tool": "Remove the C compiler from PATH. Require a named tool error and no partial executable.",
    "interrupted publication": "Interrupt a staged multi-target build after the first output. Require cleanup and unchanged prior output bytes.",
}

OPTIONS = {
    "--": "Use a file named -input.gilt and compare its diagnostics with an ordinary filename.",
    "--allow-compatible": "Compare a compatible revision with a weakened guarantee. Reject the weakening.",
    "--backend": "Check the reported backend and remove its required tool to exclude silent fallback.",
    "--baseline": "Repeat after changing a protected clause. Require a mismatch against the original baseline.",
    "--body": "Supply zero as the replacement expression and check the preview span.",
    "--cli-version": "Check the version 2 command and status fields against the pinned output.",
    "--deny-warnings": "Introduce one warning and require a failing exit.",
    "--emit": "Inspect the requested output files and reject extra artifacts.",
    "--examples": "Add a separate example at the upper boundary and confirm it constrains the result.",
    "--function": "Select one of two named functions and exclude the other from the result.",
    "--modular": "Check the recorded modular scope and callee contract dependencies.",
    "--out": "Use a fresh destination and compare the written files with the reviewed outputs.",
    "--rounds": "Request two rounds and count two measurements per workflow.",
    "--target": "Check the reported target against the request and exclude unrequested targets.",
    "--verify": "Break a runtime assertion. Require a failed verification result with the violating input.",
    "--view": "Attach a scalar web view and check its exported function binding.",
    "--exact": "Select tests/a.gilt::one and exclude ::two.",
    "--filter": "Filter for one and exclude ::two.",
    "--failed": "Record ::two as failing, repair it and select only ::two.",
    "--list": "Check listed IDs without execution or retry-state changes.",
    "--show-output": "Check the detail field or text for true on ::one or repaired ::two.",
    "--check": "Check exit 1 for unformatted input and unchanged bytes.",
    "--diff": "Compare the exact patch and require unchanged bytes.",
    "--edition": "Compare edition 1 results with the project defaults.",
    "--samples": "Request three samples and count three measurements per workload.",
    "--compare": "Compare a saved run with itself and check matched workload IDs.",
    "--save": "Reload the saved file and check every workload ID and sample count.",
    "--deny-comments": "Reject a newly added comment at its exact span.",
    "--deny-implementation-comments": "Reject a body comment and accept a permitted contract comment.",
    "--changed-since": "Use two commits and check only newly introduced violations.",
    "--reviewed-comments": "Preserve a reviewed comment, then edit its text and require a diagnostic.",
    "--trusted-ref": "Pin the parent commit and reject a changed protected input.",
    "--pin-dependencies": "Change a pinned helper and require a dependency mismatch.",
    "--expect": "Supply a stale digest and require refusal.",
    "--prove": "Require a proof failure with a replayable witness.",
    "--no-replay": "Require no claim of a replayed witness.",
    "--strict": "Check a nonzero exit for the weak guarantee.",
    "--generate": "Replay the generated certificate offline.",
    "--replay": "Alter one certificate step and require replay failure.",
    "--require-replay": "Alter one certificate step and require no publication.",
    "--replay-timeout-ms": "Force replay past its deadline and require no publication.",
    "--translation-timeout-ms": "Delay the independent checker past its deadline and require no publication.",
    "--require-translation-validation": "Alter an emitted instruction under the original proof and require no publication.",
    "--json": "Parse one JSON document and check its fields against the fixture.",
    "--jsonl": "Check event order and the final summary against the exit status.",
}


def current_check(group, entry, task):
    if entry == "check FILE --json (domains)":
        return ("Check ordered byte pairs and Boolean negation with counts 32896 and 2, vacuity, "
                "limits for 131072 inputs and u64, all 257 Option<u8> witnesses, all 3 Option<bool> witnesses "
                "and all 4 Result<bool,bool> witnesses.")
    if entry == "unsupported exhaustive domain":
        return "Check an unbounded string input. Require unsupported-domain and inconclusive status with zero admitted inputs."
    return check_for(group, entry, task)


def check_for(group, entry, task):
    if entry in FILE_CHECKS:
        return FILE_CHECKS[entry]
    if entry.startswith("reject build "):
        return f"Use an initialized project and a fresh --out directory. {task} Require exit 2 and no new or overwritten output."
    if group == "rejections" or entry.startswith("reject "):
        return f"{task} Require a nonzero exit, the reviewed diagnostic and no new or overwritten output."
    if group == "targets":
        if entry.startswith("all"):
            return f"Build byte identity for {entry}. Compare the complete artifact list with the pinned target matrix."
        if "lib" in entry or "object" in entry:
            return f"Build byte identity for {entry}, link a client on the target and compare all 256 results."
        return f"Build byte identity for {entry}. Check the binary or module format and run all 256 inputs on that host."
    if task == "proof" and "--modular" in entry:
        task = "modular"
    text = FIXTURES[entry] if entry in FIXTURES else FIXTURES[task]
    if task == "docs":
        if "--store" in entry:
            text += " Check the introduction version and previous promise against release 1.0.0."
        if "--open" in entry:
            text += " Check that xdg-open receives the generated index."
        if "--include" in entry:
            text += " Find both packages in offline search."
    if group == "standalone" and entry.startswith(("build SOURCE", "build --source")):
        text += " Use a fresh --out directory."
        if "--source" in entry:
            text += " Select src/main.gilt and check the whole project against its manifest contracts."
        else:
            text += " Supply the reviewed --baseline in the selected format."
        if "--target all" in entry:
            if "--emit exe" in entry:
                text += " Expect native only."
            elif "--emit module" in entry:
                text += " Expect web and wasm only."
            else:
                text += " Expect native, web and wasm once each."
        if "--json" in entry:
            text += " Compare stdout with build.json."
    if "--require-replay" in entry:
        text = "Build one Boolean identity with its reviewed certificate. Check both results and replay status."
    if "--require-translation-validation" in entry:
        if "--require-replay" in entry:
            text = ("Use native direct with a valid Boolean certificate. Translation requires integer inputs. "
                    "Require rejection without publication. Repeat with byte identity and require replay refusal.")
        else:
            text += " Select native direct and require independent validation."
        if "--target TARGET ..." in entry:
            text += " Add web as a second target. Require rejection and publish neither output. Preserve prior bytes."
    if entry.startswith("--cli-version 2 verify") and "--require-" in entry:
        text += " Use --out and a trusted parent revision. Reject a changed contract."
    flags = entry.split()
    for flag, detail in OPTIONS.items():
        if flag in flags:
            if "--require-replay" in flags and flag == "--require-translation-validation":
                continue
            if "--require-replay" in flags and flag == "--translation-timeout-ms":
                detail = "Repeat with a zero translation budget. Require no publication."
            if task == "bench" and flag in ("--filter", "--exact"):
                detail = "Select identity by its workload ID and exclude negation."
            if task == "bench" and flag == "--list":
                detail = "List workload IDs without running measurements."
            if flag == "--show-output" and "--list" in flags:
                continue
            if flag == "--check" and entry.startswith("obligation"):
                detail = "Alter a certificate step and require rejection."
            if flag == "--check" and task == "docs":
                detail = "Break a guide link. Require exit 1, its byte range and unchanged project files."
            text += " " + detail
    return text


def retirement_cases(tasks):
    shared = {
        "--help", "workspace MANIFEST (JSONL)", "samples FILE", "baseline FILE without --out",
        "baseline FILE --out FILE", "native exe c", "native exe direct", "web module javascript",
        "native module", "web exe", "wasm exe", "existing output", "file build without baseline",
        "web or wasm with explicit backend", "--target both", "changed protected input",
        "conflicting test selectors", "--json with --jsonl", "empty test selection",
        "unsupported exhaustive domain", "exhaustive domain above 65536", "vacuous precondition",
        "timeout without required check", "unsupported or incomplete required translation",
        "build FILE --translation-timeout-ms N", "build FILE --replay-timeout-ms N",
        "stale or invalid replay", "multi-file replay",
    }
    for entry in tasks["production"]:
        if entry.startswith(("check ", "test ", "prove FILE", "build ", "fmt FILE", "runtime FILE")):
            if not entry.endswith(("--help --json", "--emit DIR", "--view FILE", "--verify (JSON)",
                                   "--emit sharedlib", "--emit module")) and entry != "runtime FILE --baseline FILE":
                shared.add(entry)
        if entry.startswith("verify [PATH]") and entry.removeprefix("verify [PATH]").strip() in {
            "", "--help", "--json", "--jsonl", "--edition 1", "--trusted-ref REF",
            "--edition 1 --json", "--edition 1 --jsonl", "--trusted-ref REF --json", "--trusted-ref REF --jsonl",
            "--edition 1 --trusted-ref REF", "--edition 1 --trusted-ref REF --json",
            "--edition 1 --trusted-ref REF --jsonl",
        }:
            shared.add(entry)
    return shared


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
    command("file-test", "test FILE", "--json")
    command("samples", "samples FILE", "--json")
    command("bench", "bench FILE", "--json")
    command("format", "fmt FILE", "--check")
    command("lint", "lint FILE",
            "--json|--deny-comments|--deny-implementation-comments|--changed-since REF|--")
    command("proof", "prove FILE", "--baseline FILE|--emit DIR|--modular|--modular --baseline FILE")
    for entry in list(production):
        if entry.startswith("prove FILE") and "--emit" not in entry:
            production[entry + " --json"] = "proof"
    for pin in ("", " --pin-dependencies"):
        for modular in ("", " --modular"):
            command("baseline", f"baseline FILE --out FILE{pin}{modular}", "--json")
    command("preview", "preview FILE (JSON)",
            "--function NAME|--baseline FILE|--expect SHA256|--body EXPR|--prove|--no-replay|--json")
    command("alternatives", "contract-alternatives FILE", "--examples FILE|--json")
    command("compare", "contract-compare OLD NEW", "--function NAME|--json")
    command("quality", "contract-quality FILE", "--strict|--json")
    for name in ("chunk BASE CANDIDATE", "merge BASE CHUNK..."):
        command(name.split()[0], name, "--baseline FILE|--out FILE|--modular|--json")
    command("bench", "bench-workflow MANIFEST", "--out FILE|--rounds N|--json")
    command("native", "native-check FILE (JSON)", "--out DIR")
    command("validation", "validate-translation SOURCE EXECUTABLE (JSON)")
    for action in ("init SENDER RECIPIENT", "read", "transfer ID AMOUNT BOOL"):
        command("store-" + action.split()[0], f"store DIR {action} (JSON)")
    command("audit", "audit FILE (JSON)")
    command("history", "history FILE", "--json|--jsonl")
    command("certificate", "obligation FILE",
            "--function NAME|--baseline FILE|--out FILE|--check FILE|--generate FILE|--replay FILE|--json")
    replay = "--require-replay FILE"
    validation = "--require-translation-validation"
    timed_replay = replay + " --replay-timeout-ms N"
    timed_validation = validation + " --translation-timeout-ms N"
    required = (replay, validation, timed_replay, timed_validation,
                f"{replay} {validation}", f"{replay} {timed_validation}",
                f"{timed_replay} {validation}", f"{timed_replay} {timed_validation}")
    build = "--target TARGET|--out DIR|--backend BACKEND|--emit KIND|" + "|".join(required)
    command("targets", "build --list-targets")
    command("build", "build FILE", "--baseline FILE|--view FILE|--target TARGET ...|" + build)
    command("build", "build FILE --target TARGET ...", "|".join(required))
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
        ("explain CODE", "explain CODE", ""),
        ("project", "check [PATH]", ""),
        ("domain", "exhaustive [PATH]", ""),
        ("examples", "test [PATH]", ""),
        ("bench", "bench [PATH]", "--list|--filter TEXT|--exact ID|--target interpreter|"
         "--target native|--target wasm|--samples N|--save FILE|--compare FILE"),
        ("format", "fmt [PATH]", "--check|--diff"),
        ("lint", "lint [PATH]", "--deny-warnings|--deny-comments|--deny-implementation-comments|"
         "--changed-since REF|--reviewed-comments REF"),
        ("verify", "verify [PATH]", "--changed-since REF|--reviewed-comments REF|--trusted-ref REF|"
         "--edition 1 --trusted-ref REF|--modular"),
        ("doc", "doc [PATH]", ""),
        ("induction", "induction FILE", ""),
    ):
        project(task, name, options)
        command("usage", name + " --help", "--json")
    for prefix in ("test [PATH]", "test [PATH] --edition 1"):
        for selector in ("", " --exact ID", " --filter TEXT", " --failed"):
            for mode in ("", " --list", " --show-output", " --list --show-output"):
                command("examples", prefix + selector + mode, "--json|--jsonl")
    for task, name, options in (
        ("project", "check", ""), ("proof", "prove", ""), ("domain", "exhaustive", ""),
        ("examples", "test", "--filter TEXT|--exact ID|--examples FILE"),
        ("build", "build", "--baseline FILE|" + build),
        ("verify", "verify", "--trusted-ref REF|--allow-compatible|" + build),
    ):
        project(task, f"--cli-version 2 {name} [PATH]", options)

    targets = {"linux-x86_64 alias native", "native exe c", "native exe llvm", "native sharedlib c",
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
    rejected = {
        "web or wasm with explicit backend": "Build byte identity for web and wasm separately with --backend direct.",
        "unsupported target/emit/backend tuple": "Request windows-arm64 staticlib direct.",
        "--target both": "Replace two valid target flags with --target both.",
        "--view without scalar web": "Add a valid web view to a native-only build.",
        "file build without baseline": "Remove --baseline from a working byte identity build.",
        "baseline FILE without --out": "Run baseline on valid byte identity without --out.",
        "existing output": "Build twice to the same output containing a sentinel file.",
        "repeated option except repeatable targets and preview bodies": "Pass two different --out paths to build.",
        "timeout without required check": "Pass each timeout flag alone with a budget of 1 ms.",
        "unsupported or incomplete required translation": "Require validation on web, then time out a direct check.",
        "stale or invalid replay": "Reuse a certificate after a body edit, then truncate a fresh one.",
        "multi-file replay": "Require one certificate for a project with two source files.",
        "changed protected input": "Weaken the reviewed contract and update the example in the same commit.",
        "protected verify without trusted ref": "Omit --trusted-ref on a protected project.",
        "protected build without output or required check": "Remove --out and the required check in separate builds.",
        "protected build with compatible review": "Add --allow-compatible to a protected verified build.",
        "runtime baseline without verify": "Supply a reviewed baseline in execution mode.",
        "runtime baseline same as source": "Verify using the candidate path as --baseline.",
        "runtime module with verify or backend": "Add --verify and --backend c separately to --emit module.",
        "runtime sharedlib with verify or direct": "Add --verify and --backend direct separately to --emit sharedlib.",
        "runtime backend without output": "Select --backend direct without --out.",
        "runtime verification of JSON operations": "Verify a program that reads a JSON field.",
        "runtime module contracts, generics or recursion": "Export a contracted, generic and recursive function separately.",
        "runtime sharedlib contracts, recursion or values above 1024 words":
            "Export a contracted function, a recursive call and a 1025-word value separately.",
        "Wasm preconditions": "Add requires x > 0 to byte identity and target wasm.",
        "Wasm non-scalar source": "Export a pair of bytes as a Wasm result.",
        "ABI v1 named records or enums": "Export a named pair and a named two-case enum separately under ABI v1.",
        "Linux arm64 or macOS executable outside unary byte arithmetic without preconditions":
            "Build a two-argument byte function for each direct target.",
        "Windows executable outside unary byte or u64 identity or constant without preconditions":
            "Build a byte increment for each Windows direct target.",
        "LLVM cross-library outside Boolean or byte identity or constant":
            "Build a u64 identity shared library for macos-arm64 with LLVM.",
        "generic symbolic proof or export": "Prove and export generic identity before specialization.",
        "workspace import of named enum": "Import a sibling module's named two-case enum.",
        "exhaustive domain above 65536": "Check two bytes and a Boolean. Expect verification-limit at 131072 inputs.",
        "unsupported symbolic domain": "Prove a function with a parameter outside the pinned solver domain.",
        "vacuous precondition": "Check Boolean identity with requires false. Expect vacuous-contract and zero admissions.",
        "unsupported certificate fragment": "Request Boolean replay for byte addition.",
        "examples with multiple files": "Pass one --examples file to a two-source project.",
        "empty test selection": "Select --exact tests/a.gilt::absent in a project containing only ::one.",
        "unknown edition or CLI version": "Try --edition 99 and --cli-version 99 separately.",
        "--json with --jsonl": "Request check --json --jsonl on a valid project.",
        "conflicting test selectors": "Combine --exact tests/a.gilt::one with --failed.",
        "--check with --diff": "Combine fmt --check --diff on an unformatted project.",
        "conflicting comment policies": "Combine --deny-comments with --deny-implementation-comments.",
        "--changed-since with --reviewed-comments": "Pass HEAD to both revision options on lint.",
        "lint --changed-since without policy": "Run lint --changed-since HEAD without a comment policy.",
    }
    for flag, required_check, other in (
        ("--translation-timeout-ms", validation, replay),
        ("--replay-timeout-ms", "--require-replay", validation),
    ):
        task = f"Pass {flag} 1 without {required_check} on a native direct build with a fresh --out."
        rejected[f"build FILE {flag} N"] = task
        for stream in ("", " --json", " --jsonl"):
            rejected[f"--cli-version 2 build [PATH] {flag} N{stream}"] = (
                task + " Check the diagnostic in the selected format."
            )
            rejected[f"--cli-version 2 verify [PATH] {flag} N{stream}"] = (
                "Use --trusted-ref REF for the reviewed parent and a fresh --out DIR. "
                f"Pass --target native --backend direct {other} and {flag} 1 without {required_check}. "
                f"Expect exit 2 and '{flag} requires {required_check}' in the selected format."
            )
    for host in (*executables, "linux-x86_64", "web", "wasm"):
        emit = "exe" if host in ("web", "wasm") else "module"
        rejected[f"{host} {emit}"] = f"Build byte identity with --target {host} --emit {emit}."
    standalone = {
        "-h": "usage", "workspace --help": "usage", "build --help": "usage",
        "preview FILE --workspace MODULES.json": "workspace-preview",
        "preview FILE --workspace MODULES.json --json": "workspace-preview",
        "bootstrap OUTPUT": "seed", "bootstrap STAGE OUTPUT": "seed", "rebuild OUTPUT": "seed",
        "rebuild OUTPUT --backend c": "seed", "rebuild OUTPUT --backend direct": "seed",
        "prove SOURCE --modular --recheck SOURCE": "cache",
        "build SOURCE": "build", "build SOURCE --baseline SOURCE": "build",
        "build SOURCE --baseline JSON": "build", "build SOURCE --target TARGET ...": "build",
        "build SOURCE --json": "build", "build --source FILE": "build", "wasm module c": "build",
        "all (native web wasm)": "build", "all --emit exe (native)": "build",
        "all --emit module (web wasm)": "build", "missing tool": "publication",
        "interrupted publication": "publication",
        "reject --recheck without --modular": "Recheck an edited callee in inline mode.",
        "reject invalid arguments": "Omit the output directory from rebuild.",
        "reject repeated option": "Pass --json twice to prove.",
        "reject unknown command": "Run gilt nonexistent.",
        "reject runtime without output": "Omit --out from a runtime build.",
        "reject unsupported target or backend": "Try --target unknown and --backend unknown separately.",
        "reject build without --source": "Omit both the positional source and --source.",
        "reject build SOURCE --source FILE": "Select src/main.gilt both positionally and by flag.",
        "reject build SOURCE --trusted-ref REF": "Pass a trusted revision with a positional source.",
        "reject build --source DIRECTORY": "Select src instead of src/main.gilt.",
        "reject build --source UNLISTED": "Select a copy of src/main.gilt outside the manifest source list.",
        "reject build --source ../src/main.gilt": "Select a path outside the project root.",
        "reject build --source FILE --source FILE": "Select src/main.gilt twice.",
        "reject build --source FILE --baseline FILE": "Override the manifest contract map with contracts.json.",
        "reject build --source FILE --trusted-ref MISSING": "Select src/main.gilt with an unresolved Git revision.",
    }
    standalone["prove SOURCE --modular --recheck SOURCE --json"] = "cache"
    for action in ("api", "baseline", "diff", "bump", "publish", "consumer"):
        request = f"package {action} [PROJECT]"
        if action != "api":
            request += " --store DIR"
        if action == "consumer":
            request += " --workspace MODULES.json --locked VERSION --baseline TRUSTED.gilt"
        for suffix in ("", " --json"):
            standalone[request + suffix] = f"package {action}"
    for store in ("", " --store DIR"):
        for suffix in ("", " --json", " --open", " --include PROJECT", " --check", " --json --check"):
            standalone[f"docs [PROJECT]{store}{suffix}"] = "docs"
    for baseline in ("SOURCE", "JSON"):
        for suffix in ("", " --json"):
            options = f"--baseline {baseline}{suffix}"
            standalone[f"prove SOURCE {options}"] = "proof"
            standalone[f"prove SOURCE --modular {options}"] = "proof"
            standalone[f"prove SOURCE --modular --recheck SOURCE {options}"] = "cache"
    native = ("", " --target native")
    modules = (" --target web", " --target wasm", " --target web --target wasm")
    routes = {
        "": [n + m + a for n in native for m in ("", *modules) for a in ("", " --target all")],
        " --emit exe": [n + a for n in native for a in ("", " --target all")],
        " --emit module": [*modules, " --target all", *(m + " --target all" for m in modules)],
    }
    for prefix in ("build --source FILE", "build --source FILE --trusted-ref REF",
                   "build SOURCE", "build SOURCE --baseline JSON", "build SOURCE --baseline SOURCE"):
        for emit, selections in routes.items():
            for selection in selections:
                entry = prefix + selection + emit
                command_options = ["", " --json"]
                if selection in native or emit == " --emit exe":
                    command_options.extend((" --backend direct", " --backend direct --json",
                                            " --backend c", " --backend c --json"))
                for option in command_options:
                    standalone[entry + option] = "build"
    for flag in ("--trusted-ref REF", "--json", "--target TARGET", "--target TARGET ...",
                 "--emit KIND", "--backend BACKEND", "--out DIR"):
        standalone["build --source FILE " + flag] = "build"
    for entry in FILE_CHECKS:
        if entry.startswith(("check FILE (arithmetic", "build --source", "check FILE (i8 ")):
            standalone[entry] = entry
        elif entry == "unsupported exhaustive domain":
            rejected[entry] = entry
        else:
            production[entry] = entry
    return {"production": production, "targets": dict.fromkeys(sorted(targets), "build"),
            "rejections": rejected, "standalone": standalone}
