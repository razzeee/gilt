# Check gilt on a Mac

Use a clean checkout of the same revision on each Mac. Run the first command
on Apple silicon and the second on Intel. Keep stdout and stderr private.
Redirect them outside the checkout.

```sh
python3 scripts/retirement_macos.py macos-arm64
python3 scripts/retirement_macos.py macos-x86_64
```

Use a native Python 3, the macOS SDK and command line tools. Put Z3 and the
GNU versions of `mv`, `mktemp`, `dirname` and `sed` on `PATH` under those
names for the C seed. The ARM64 library build also needs Clang and `ld64.lld`.
The command builds a fresh standalone compiler in a temporary directory.
It refuses cross-builds and Rosetta before starting the build.

Both Macs must run the direct executable against all 256 byte inputs and
reject malformed requests. On Apple silicon the C client also loads the LLVM
dylib and checks the ABI, errors, unchanged output and recovery. The checks
verify existing signatures. They do not sign files.

Read `blockers` in the JSON report and the tool diagnostics on stderr.
The standalone driver still lacks the explicit Mac targets and LLVM route.
Only a complete set of local checks produces a `record`. Compare both records
with `scripts.retirement_macos.validate_macos(records, revision, artifacts)`.
Supply the full Git revision and independently pinned SHA-256 values for
`exe` on each target and `dylib` on `macos-arm64`, grouped by target.

The command exits with status 1 while the static caller requirement remains
open. Neither Mac target advertises static libraries. The ARM64 dylib check
cannot satisfy that requirement.
