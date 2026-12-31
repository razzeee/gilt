# Standalone gilt trial

The [capability inventory](../bootstrap/capabilities.json) describes the
standalone driver. It records supported requests, including ones that need
extra tools. It makes no claim about a particular installation. Run
`gilt build --list-targets` to check local tools. Keep the driver and its
siblings together. See [the standalone workflow](profiling.md#standalone-compiler)
for build and relocation instructions.

## Try the selected compiler offline

Use the full path to the standalone executable for `gilt` in these examples.
Run `gilt --version` to identify it, `gilt --help` for the synopsis and
`gilt skills` for the [standalone skill](../skills/gilt-standalone/SKILL.md).
Save its example as `keep.gilt`. Run `gilt samples keep.gilt` for one
example and `gilt check keep.gilt --json` for all 256 inputs. These commands
need no checkout, solver or development tools.

## Choosing a check

With the repository examples available, run:

```sh
gilt check examples/transfer.gilt --edition 1 --json
gilt samples examples/transfer.gilt
gilt prove examples/transfer.gilt --baseline examples/transfer.contracts.json --json
```

The first command checks types. The second runs the named examples. The
third uses Z3 to prove the source against reviewed contracts. Put `z3` on
`PATH` or set `GILT_Z3`. Inline JSON reports and witness hashes need
`sha256sum`. A successful modular JSON proof does not need it.
Without `--edition 1`, the first command attempts exhaustive verification.
The transfer functions take `u64` inputs, so that check stays inconclusive.

Where supported, use `--json` for a single document and `--jsonl` for
project events. Omit `--json` for `runtime`. Adding it returns an `invalid`
JSON report with `unsupported-option` and exits 2.
Require a final summary with exit 0 and check the reported scope.
`gilt check FILE --json` enumerates inputs. `gilt check FILE --jsonl`
checks types only. Use `gilt --cli-version 2 check PATH` to list selected
files and skipped checks. Version 2 separates symbolic proof, enumeration
and examples. Review the selected policy before relying on a result.

An unsupported request normally reports `invalid` and exits 2. Unsupported
replay functions exit 1. An exhaustive check exits 1 with status `failed`
if a function exceeds the input limit or has an unsupported input type.
The function's status is `inconclusive` in both cases.

For `unsupported-limit`, check the status. One replay certificate requires
a single source, so a multi-file replay request is `invalid`. Exhausting the
arithmetic budget during `check` leaves the result `incomplete`. Both exit 2.

Human diagnostics show codes in brackets when available. A runtime
`cannot prove` diagnostic has no code. It may include an abstract model
that gilt has not replayed.

When `runtime` hashes proof inputs, compiler components or build evidence,
`sha256sum` exit 126 or 127 means `missing-dependency`. Exit 124 gives
`proof-incomplete` with a hash timeout message. Other hash errors give
`proof-incomplete` with a hash failure message. In each case gilt reports
`incomplete` and exits 2.

Read the JSON `status` for the overall result. For `prove`, a Z3 version
timeout or an inline hash timeout gives `proof-incomplete`. An inline
solver timeout or `unknown` gives
`proof-inconclusive`. Both codes mean `incomplete` and exit 2. See the
[outcome table under Diagnostics](#diagnostics) for other checks.
Never treat missing output as proof.

Where to find a JSON diagnostic code:

- Read `diagnostics[].code` for argument errors and file checks or proofs.
- Read the top-level `code` for missing build tools, translation validation
  failures and standalone `obligation` replay failures.
- For a build, read `source_proof.diagnostics[].code` for source proof
  errors and `replay.code` for replay errors. An unsupported replay function
  sets `status` and `replay.status` to `invalid`. A replay timeout, a hash
  timeout or a missing `sha256sum` during replay sets both to `incomplete`.
  Other hash execution errors set both to `failed` without a code.
  All these cases exit 1 and set `certificate_replay` to `failed`.
- For projects, read `results[].code` next to `detail` or
  `results[].diagnostic.code` for a nested diagnostic. In a JSONL diagnostic
  event, read `result.diagnostic.code`.

## Building

Select Linux ARM64, macOS and Windows targets individually. For a single file,
repeat `--target` to combine `native`, `web` and `wasm`. The standalone
driver excludes cross-builds from `all`. Omit `--backend` for web,
Wasm and mixed groups. The driver publishes the group only after every
target passes its checks. Source proof does not verify generated code.
Request replay or translation validation explicitly and inspect each
result separately. Each timeout option requires its corresponding check.

When the translation checker exits 1, the build exits 2. Read `checker_output`
for the checker's response. If it violates the refusal format in the build
checks table, the build reports `failed` without a diagnostic code.

Run `python3 scripts/check_trial_capabilities.py` to check this guide.
Use `--write-guide` to update the guide after reviewing the inventory.

## Operations

GNU/Linux x86-64, glibc 2.44 or later, /proc/self/exe and /proc/self/fd. Solver and hash timeouts need pidfd_open.

Exhaustive checks cover bool, u8, i8, u16, i16, Option<bool>, Option<u8>, Option<i8>, Result<bool,bool>, Result<bool,u8>, Result<bool,i8>, Result<u8,bool>, Result<u8,u8>, Result<u8,i8>, Result<i8,bool>, Result<i8,u8>, Result<i8,i8> with at most 65,536 combinations per function before preconditions.

- `GILT_TOKEN_BYTES`: Positive byte limit for token text.
- `GILT_ARITHMETIC_WORDS`: Positive word limit for mathematical integers during example execution.

| Request | Formats | Tools and inputs | Scope | Limits |
| --- | --- | --- | --- | --- |
| `--help` | human | none | none | Also -h. Use --help after init, check, test, verify, workspace or build for the same synopsis. |
| `--version` | human | none | none | Print the compiler version. |
| `-V` | human | none | none | Same as --version. |
| `skills` | human | none | none | Print the standalone guide and offline example. |
| `init [PATH]` | human, json, jsonl | none | none | Create an edition 1 project with sample contracts and trusted examples. |
| `init DIR --app counter\|checklist\|catalog` | human | Node.js | none | Create a new directory with the selected application and reviewed contracts. |
| `check FILE` | human, json | none | exhaustive | Put the file first. Skip named examples. |
| `test FILE` | human, json | none | exhaustive and examples | Put the file first. Passing examples cannot complete an inconclusive check. |
| `check [PATH]` | human, json, jsonl | none | types only | Select an edition 1 project or part of it. For one file use --edition 1, --jsonl or check --json FILE. |
| `--cli-version 2 check [PATH]` | human, json, jsonl | none | types only | Report the selected file, selection or project and list the skipped checks. |
| `--cli-version 2 prove [PATH]` | human, json, jsonl | Z3 | inline symbolic proof | Skip examples and baseline checks. An incomplete proof exits 3. |
| `--cli-version 2 exhaustive [PATH]` | human, json, jsonl | none | exhaustive | Skip examples. Domains above 65536 inputs leave verification incomplete. |
| `exhaustive [PATH]` | human, json, jsonl | none | exhaustive | Skip examples. Domains above 65536 inputs leave verification incomplete. |
| `--cli-version 2 test [PATH]` | human, json, jsonl | none | examples only | Select source and independent examples with --filter or --exact. Use --examples for one file without configured examples. |
| `--cli-version 2 build [PATH]` | human, json, jsonl | Z3, sha256sum, selected build tools | source proof against reviewed contracts | Require --out and a new directory. Use --baseline for a file and the contract map for projects. |
| `--cli-version 2 verify [PATH]` | human, json, jsonl | Z3, Git | protected project verification | Require --trusted-ref. Pin contract helpers and check scalar induction. Use --allow-compatible for integer and Boolean contracts. Protected builds require exact contracts and replay or direct executable validation. |
| `test [PATH]` | human, json, jsonl | none | examples only | Use --edition 1 or --jsonl for a file. Choose one of --filter TEXT, --exact ID or --failed. Trusted examples still run for selected files. --list skips execution. --show-output adds details. |
| `verify [PATH]` | human, json, jsonl | Z3, Git for --trusted-ref REF | format, types, lint, examples and inline proof against the contract map | Edition 1 only. A file or subdirectory verifies a selection. Require project scope for the whole project. No modular verification. The only supported verify.proof policy is required. |
| `docs [PROJECT]` | human, json | Node.js, Z3 for proofs, xdg-open for --open | inline proof of current source contracts | Edition 1 package exports only. Preview generation can succeed with failed or incomplete proofs. |
| `package consumer [PROJECT] --store DIR --workspace MODULES.json --locked VERSION --baseline TRUSTED.gilt` | human, json | Node.js, Z3 | inline and modular caller proofs | One locked module and one direct caller module with independent requirements. |
| `package api [PROJECT]` | human, json | Node.js | types only | Inspect explicit function exports of an edition 1 package with a stable semantic version. |
| `package baseline [PROJECT] --store DIR` | human, json | Node.js, Z3 | project verification against candidate contracts | Read a trusted local history and check a candidate without publishing. |
| `package diff [PROJECT] --store DIR` | human, json | Node.js, Z3 | candidate verification, public layouts and scalar contract comparison | Unsupported promises and inconclusive proofs block a version recommendation. |
| `package bump [PROJECT] --store DIR` | human, json | Node.js, Z3 | candidate verification, public layouts and scalar contract comparison | Only changes package.version after a complete comparison. |
| `package publish [PROJECT] --store DIR` | human, json | Node.js, Z3, flock, GNU mv --exchange --no-copy | candidate verification, public layouts and scalar contract comparison | Requires local publisher approval and atomic directory exchange. |
| `replay PROJECT [BUTTON ...]` | jsonl | Node.js, Z3 and sha256sum for live search | execution only for local data. Live search first proves the ticket policy | One application source. Emit the initial frame and each committed update. At most 65536 messages per activation. |
| `build PROJECT --target native --out DIR` | human, json | Node.js, Z3, GCC, pkg-config, GTK 4 development files, sha256sum, libcurl 7.68 and JSON-GLib 1.10 development files for live search | project verification before native compilation | Linux x86-64. Add --target web to publish native/ and web/ together in a new directory. |
| `build PROJECT --target web --out DIR` | human, json | Node.js, Z3, sha256sum for live search | project verification before web publication | One application entry with controls, layouts and local or live lists. Serve the new output directory over HTTP. |
| `build PROJECT --target server --out DIR` | human, json | Node.js, Z3, sha256sum for live search | project verification before server publication | Local or live catalog with an http_status handler. Run server.mjs on loopback. |
| `samples SOURCE` | human | none | examples only | Check contracts only on calls the examples make. |
| `fmt SOURCE` | human | none | none | Refuse comments. Use --check to avoid rewriting the file. |
| `baseline SOURCE --out FILE` | human | Z3 | inline | Write new JSON contracts after proof. Add --pin-dependencies to record helper definitions and bindings. Review independently before use. |
| `prove SOURCE` | human, json | Z3, sha256sum for inline JSON and witness hashes | inline or --modular against callee contracts | Optional --baseline FILE pins signatures and contracts. A reviewed source also pins examples. --recheck SOURCE requires --modular. String proofs require inline mode and exclude calls in preconditions. Use string lengths or bounds. Only examples can compare content. |
| `obligation SOURCE --function NAME --baseline TRUSTED.json --replay PROOF.json` | human, json | sha256sum on PATH, GILT_REPLAY_PRODUCER_SHA256 | certificate replay only | Replay boolean-split-v1 for call-free Boolean expressions. At most 12 parameters, 4194304 certificate bytes and 8388608 violation bytes times cases. No generation or executable check. |
| `preview FILE --function NAME --baseline FILE --expect SHA256 --body EXPR` | json | sha256sum | static checks only | Use a JSON baseline. Repeat --body for more attempts. Add --workspace MODULES.json for imports. --no-replay is optional. No --prove. |
| `workspace MODULES.json` | jsonl | none | incremental type checks | One response per notification. No project summary. |
| `lsp` | json-rpc | Node.js for application bindings | editor diagnostics | Open documents only. Run prove separately. |
| `build --list-targets` | human | none | none | Reports tool availability. Does not build a program. |
| `build SOURCE --baseline FILE --out DIR` | human, json | Z3, sha256sum, selected build tools | inline against reviewed source or JSON | Use a fresh directory. Source baselines also pin examples. No --trusted-ref. |
| `build --source FILE --out DIR` | human, json | Z3, sha256sum, selected build tools, Git for --trusted-ref REF | whole project verification before building one source | Run at the project root with an exact project-relative source ID and a fresh directory. The project supplies the baseline. |
| `runtime SOURCE --out OUTPUT` | human | sha256sum, CC or GCC with assembler and linker for C | runtime checks only | Choose --backend c or direct. Both accept fixed u64 arrays and exclude bytes, slice, budget and task scopes. No library output. Only C builds without --verify accept --library FILE for external u32 calls. Successful builds are silent and write program and build.json. With --verify, build.json includes the proof in source_proof. Otherwise its status is not-run. Failures send human diagnostics to stderr and exit 2. |
| `runtime SOURCE --emit module --out DIR` | json | sha256sum, Clang with Wasm multivalue, wasm-ld, Node.js | runtime checks only | Export pure functions supported by both module targets. No contracts, generics, recursion, --verify or --backend. Success prints build.json and publishes program.mjs and program.wasm together. |
| `runtime SOURCE --emit sharedlib --out DIR` | json | sha256sum, Linux x86-64 C compiler and linker | runtime checks only | Export pure functions over bool, u8, u64, records and variants of 1 to 1024 words. No contracts, generics, recursion, --verify or direct backend. Check gilt_abi_version() == 2 before calling gilt_v2_*. |
| `runtime SOURCE --verify` | human, json | Z3, sha256sum | runtime source obligations | Optional --baseline FILE must be a separate source. Supply at least one obligation. Excludes growing tables, unannotated loops, quantified invariants, file input and string arguments. Without --out, success writes JSON to stdout automatically. Failures send human diagnostics to stderr and exit 2. Add --out OUTPUT for a silent checked build with the usual backend requirements. |
| `bootstrap [STAGE] OUTPUT` | human | CC or GCC, binutils, libc headers, GNU sed, Z3 | scanner rules | Use a fresh directory and the bundled C seed or a previous compiler executable. |
| `rebuild OUTPUT` | human | Z3, CC or GCC, binutils, libc headers and GNU sed for C | scanner rules | Use a fresh directory. --backend c compiles the launcher. --backend direct copies the installed launcher. |

## Build routes

- `--target`: native, web, wasm, windows-x86_64, windows-arm64, macos-arm64, macos-x86_64, linux-arm64, all
- `--backend`: c, direct, llvm
- `--emit`: exe, object, staticlib, sharedlib, module

| Target, output and backend | Extra tools | Limits |
| --- | --- | --- |
| `native exe c` | CC or GCC, assembler, linker | Default. Run examples at startup. Only this route builds string labels. C callers must satisfy preconditions. |
| `native exe llvm` | Clang 15 or newer, ld.bfd | Functions over bool and signed or unsigned 8, 16, 32 or 64-bit integers. No requires or decreases. Clang lowers the checked C expressions to program.ll. Check startup with empty input. |
| `native exe direct` | none | Up to 256 functions. Check startup with empty input. Run examples separately. |
| `native object direct` | none | One bool or u8 identity or literal, or a tagged identity with bool, u8 or u64 payloads. Only u8 accepts requires x > N with N below 255. No execution. |
| `native staticlib direct` | none | One or more functions with the same restrictions as native object direct. Link libprogram.a after the caller objects. No execution. |
| `native sharedlib direct` | ld | Same functions as native staticlib direct. Load libprogram.so and check gilt_abi_version() == 1 before calling gilt_v1_*. No execution. |
| `native sharedlib llvm` | Clang 15 or newer, ld.bfd | One Option or Result input with bool, u8 or u64 payloads. Return it unchanged or match it and construct each result with a bound payload, a literal or None. No requires or decreases. Check gilt_abi_version() == 1 before calling gilt_v1_*. No execution. |
| `native sharedlib c` | CC or GCC, assembler, linker | Functions over bool and signed or unsigned 8, 16, 32 or 64-bit integers. Call gilt_c_v1_* with int64_t for signed values and uint64_t otherwise. Pass the output pointer last. No execution. |
| `macos-arm64 exe direct` | Clang 15 or newer, ld64.lld | One unary u8 arithmetic function without requires. Select this target alone. No execution. |
| `macos-x86_64 exe direct` | Clang 15 or newer, ld64.lld | One unary u8 arithmetic function without requires. Select this target alone. No execution. |
| `macos-arm64 sharedlib llvm` | Clang 15 or newer, ld64.lld | One bool or u8 identity or literal. Optional requires x for bool or requires x > N for u8 with N below 255. Select this target alone. No execution. |
| `linux-arm64 exe direct` | none | One unary u8 arithmetic function without requires. Single target only. No execution. |
| `linux-arm64 object direct` | none | One bool, u8 or u64 identity or literal of the same type. For u64 omit requires or use requires x > 0. Single target only. No execution. |
| `linux-arm64 sharedlib direct` | none | One or more functions with the linux-arm64 object limits. Check gilt_abi_version() == 1. Single target only. No execution. |
| `windows-x86_64 exe direct` | none | One u8 or u64 identity or literal of the same type without requires. Single target only. No execution. |
| `windows-arm64 exe direct` | none | One u8 or u64 identity or literal of the same type without requires. Single target only. No execution. |
| `windows-x86_64 sharedlib llvm` | Clang 15 or newer, lld-link | One bool or u8 identity or literal of the same type. Optional requires x for bool or requires x > N for u8 with N below 255. Single target only. Link program.lib and load program.dll. No execution. |
| `web module javascript` | Node.js | Load and run examples. Use Number through 32 bits and BigInt for 64-bit integers. Tagged payloads support bool, u8 or u64. |
| `wasm module c` | Clang with Wasm multivalue, wasm-ld, Node.js | No preconditions or string signatures. Validate the module without running it. |

- `--target all`: native exe c, web module javascript, wasm module c
- `--target all --emit exe`: native exe c
- `--target all --emit module`: web module javascript, wasm module c
- `--target all --emit object`: native object direct
- `--target all --emit staticlib`: native staticlib direct
- `--target all --emit sharedlib`: native sharedlib direct

Timeouts accept 0 to 60,000 milliseconds. The default is 10,000 milliseconds.

| Check | Timeout | Requirements | Scope | Limits |
| --- | --- | --- | --- | --- |
| `--require-replay FILE` | `--replay-timeout-ms` | GILT_REPLAY_PRODUCER_SHA256, sha256sum | fresh certificate replay after source proof | One source with one call-free Boolean function. Use the obligation replay limits. If set, GILT_REPLAY_CHECKER must be an absolute path to identical driver bytes. |
| `--require-translation-validation` | `--translation-timeout-ms` | GILT_TRANSLATION_CHECKER pointing to an absolute path to an independent checker | simulate all 256 inputs of one total u8 function returning u8 or bool | One native direct executable only. This check does not execute the program. To refuse validation, the checker must write one UTF-8 JSON object to stdout and exit 1. Use unique keys and at most 128 fields per object, including nested objects. Set the top-level `translation_validation` to `"unsupported"`. Omit `inputs_checked` or set it to integer zero at the top level. |

## Diagnostics

| Code | Unsupported requests |
| --- | --- |
| `unsupported-command` | `help`, `explain`, `bench`, `lint`, `doc`, `induction`, `contract-alternatives`, `contract-compare`, `contract-quality`, `chunk`, `merge`, `bench-workflow`, `native-check`, `validate-translation`, `store`, `audit`, `history` |
| `unsupported-option` | `fmt --diff`, `build --view`, `test --examples`, `samples --json`, `baseline --json`, `runtime --json`, `obligation --out`, `verify --changed-since`, `verify --reviewed-comments` |
| `unsupported-target` | `both`, `linux-x86_64` |
| `unsupported-backend` | `runtime llvm`, `web with explicit backend`, `wasm with explicit backend`, `native object c`, `native staticlib c`, `native object llvm`, `native staticlib llvm` |
| `unsupported-emit` | `native module`, `web exe`, `wasm exe`, `web object`, `wasm object`, `web sharedlib`, `wasm sharedlib`, `web staticlib`, `wasm staticlib`, `runtime module with --verify or --backend`, `prove --emit` |
| `unsupported-proof` | `preview --prove`, `verify --modular`, `verify.proof other than required`, `unsupported runtime verification`, `runtime verification without obligations`, `baseline --modular`, `obligation --generate`, `obligation --check`, `build --modular`, `translation outside native exe direct`, `Boolean translation input`, `replay outside the Boolean fragment`, `string content reasoning` |
| `unsupported-limit` | `multi-file replay`, `arithmetic budget exhausted` |

| Request or result | Status | Function status | Exit | Code | `certificate_replay` | `translation_validation` |
| --- | --- | --- | --- | --- | --- | --- |
| unsupported request by default | invalid |  | 2 | see above |  |  |
| exhaustive domain above 65536 | failed | inconclusive | 1 | verification-limit |  |  |
| unsupported exhaustive domain | failed | inconclusive | 1 | verification-limit |  |  |
| prove Z3 version timeout | incomplete |  | 2 | proof-incomplete |  |  |
| prove inline timeout or unknown | incomplete |  | 2 | proof-inconclusive |  |  |
| prove modular timeout or unknown | incomplete |  | 2 | incomplete |  |  |
| prove missing Z3 | incomplete |  | 2 | missing-dependency |  |  |
| prove inline missing sha256sum | incomplete |  | 2 | missing-dependency |  |  |
| prove inline hash error | incomplete |  | 2 | incomplete |  |  |
| prove inline hash timeout | incomplete |  | 2 | proof-incomplete |  |  |
| verify missing Z3 | incomplete |  | 3 | missing-dependency |  |  |
| verify.proof other than required | invalid |  | 2 | unsupported-proof |  |  |
| build missing C compiler or Node.js | incomplete |  | 2 | missing-dependency |  |  |
| runtime --json | invalid |  | 2 | unsupported-option |  |  |
| unsupported runtime verification | invalid |  | 2 | unsupported-proof |  |  |
| runtime verification without obligations | invalid |  | 2 | unsupported-proof |  |  |
| runtime solver timeout or unknown | incomplete |  | 2 | proof-incomplete |  |  |
| runtime malformed solver response | incomplete |  | 2 | proof-incomplete |  |  |
| runtime model extraction failure | incomplete |  | 2 | proof-incomplete |  |  |
| runtime missing or unexecutable Z3 | incomplete |  | 2 | missing-dependency |  |  |
| runtime missing or unexecutable C compiler | incomplete |  | 2 | missing-dependency |  |  |
| runtime missing or unexecutable sha256sum | incomplete |  | 2 | missing-dependency |  |  |
| runtime hash timeout | incomplete |  | 2 | proof-incomplete |  |  |
| runtime other hash error | incomplete |  | 2 | proof-incomplete |  |  |
| multi-file replay | invalid |  | 2 | unsupported-limit |  |  |
| check arithmetic budget exhausted | incomplete |  | 2 | unsupported-limit |  |  |
| unsupported translation route | invalid |  | 2 | unsupported-proof |  |  |
| Boolean translation input | invalid |  | 2 | unsupported-proof |  |  |
| valid translation refusal | invalid |  | 2 | unsupported-proof |  | unsupported |
| malformed translation refusal | failed |  | 2 | none |  | failed |
| string content reasoning | invalid |  | 2 | unsupported-proof |  |  |
| unsupported replay function | invalid |  | 1 | unsupported-proof | failed |  |
| replay missing sha256sum | incomplete |  | 1 | missing-dependency | failed |  |
| replay hash timeout before deadline | incomplete |  | 1 | proof-incomplete | failed |  |
| replay hash error before deadline | failed |  | 1 | none | failed |  |
| replay timeout | incomplete |  | 1 | proof-incomplete | failed |  |
| translation timeout | incomplete |  | 2 | proof-incomplete |  |  |

- `missing-dependency`: Install the required tool or configure its path before retrying.
- `proof-incomplete`: The Z3 version check, hashing, replay or translation validation timed out. Runtime verification also uses this code for solver timeouts, unknown answers, malformed responses, failed model extraction and other hash errors.
- `proof-inconclusive`: An inline timeout or unknown answer leaves the proof incomplete. Project proofs also use this code for undecided obligations.
- `incomplete`: The modular solver timed out or answered unknown, or hashing failed during inline proof.
- `contract-insufficient`: The caller needs a stronger callee guarantee.
- `verification-limit`: The input count exceeds the exhaustive limit.
- `legacy-source`: Rename the file to use the .gilt extension.
