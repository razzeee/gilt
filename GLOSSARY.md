# gilt releases

## Language

**Compiler version**:
The calendar version shared by both compilers and their release artifacts.
It uses `YYYY.M.PATCH` with an optional prerelease suffix such as
`-alpha.1`. Rebuilding a revision preserves its version. Releases
happen when ready. The date implies no change to the language edition,
CLI version or artifact ABI.

**Release month**:
The year and month in a **compiler version**. Months run from 1 to 12
without leading zeroes. The first release line in a month starts at patch
zero, and alpha numbering starts at one.

**Trial release**:
An experimental release of the self-hosted gilt compiler that users explicitly
choose. Each trial has a distinct version and immutable artifacts.
It can support fewer workflows than the **reference compiler**.

**Prerelease**:
A version that users must select explicitly. An alpha is a prerelease and
cannot become the automatically selected stable version.

**Reference compiler**:
The Rust implementation of gilt used for independent comparisons with the
self-hosted compiler. A historical reference identifies a fixed revision
and its verified build.

**Trial package**:
The ready-to-run `gilt` command and supporting files for a **trial release**.
Help, version information and bundled guidance work without development tools.
The package contains no **reference compiler** and never falls back to one.

**Rust-free development**:
The default workflow for building, testing and benchmarking the self-hosted
compiler without a Rust toolchain.

**Rust retirement**:
The point at which no required development, build, verification or release
workflow needs a Rust toolchain on any supported platform. Git history
retains the last verified revision of the **reference compiler**.

**Python retirement**:
The point after **Rust retirement** at which contributors can develop,
build, test, verify, benchmark, package and release gilt without Python.
Historical experiments keep their original dependencies for replay.

**Supported runtime minimum**:
The oldest runtime version a **trial release** promises to support on a
given platform. It can be newer than the **binary runtime requirement**.

**Binary runtime requirement**:
The oldest runtime version that provides all versioned symbols required
by the executables in a **trial package**.

**C seed**:
The initial C source used to build a working compiler from a fresh checkout.
That compiler can then rebuild itself.

**Smoke check**:
A quick correctness check of the self-hosted compiler that requires no
other language implementation as a benchmark competitor.

**Cross-language comparison**:
A Split benchmark that compares the self-hosted gilt compiler with Blood,
Rust and C on the same workload. The Rust competitor is a program written
in Rust, distinct from the **reference compiler**.

**Reference check**:
A separate verification step that uses the **reference compiler** to compare
behavior against independent expectations.

**Rebuild route**:
The method used to build the self-hosted compiler. The C route produces
the compiler shipped in the **trial package**. The direct route provides
an independent way to rebuild it.

**Advertised capability**:
A workflow that a **trial release** promises to support within documented
limits. For a known but unsupported operation, the compiler explains the
limitation and provides a stable error code.

**Compatibility exception**:
A documented difference from the **reference compiler** outside the
capabilities advertised for an alpha. A new regression, a silent fallback
or an incorrect verification result cannot qualify.

**Confirmed performance regression**:
A performance budget breach reproduced in a second independent idle
session. A missing or contended run leaves the result inconclusive.

**Source migration**:
The one-time change from `.proof` to `.gilt` for all maintained sources,
fixtures and archived source copies. It preserves source bytes, contract
values, expected results and recorded measurements.

**Historical evidence**:
Records of a previous verification or measurement. A recorded legacy
filename can identify a migrated source without making that filename
valid as a new compiler input.

**Matching source archive**:
The sources, dependency sources, build instructions and applicable notices
that accompany a specific binary release.

**Default promotion**:
The decision to make a compiler the default on a specific host platform.
A **trial release** leaves that choice unchanged.

**Reviewed inventory**:
The components, dependencies, licenses, notices and distribution terms
covered by a human redistribution review. A change to any covered input
requires a new review.

**Verification artifact**:
An unsigned candidate shared for independent checks. Public access counts
as **public distribution**, even when the artifact expires.

**Reproducible build**:
A build whose unsigned payload matches byte for byte across clean builds
with the same declared inputs, including a build on an independent runner.

**Independent runner**:
A fresh build environment that receives the declared inputs and shares
no build outputs or writable state with the original builder. This
establishes isolation without making a claim about physical hardware.

**Self-hosted release cycle**:
Public distribution of a release built by the self-hosted compiler,
followed by installation, verification and execution of the published
**trial package**. A **trial release** can satisfy this milestone.

**Publication rehearsal**:
A local exercise that tests release, download, verification, withdrawal
and replacement without making a release public.

**Public distribution**:
Making a candidate or release available to the public. Its contents must
match the **reviewed inventory** and meet the applicable source obligations.

**Release tag**:
A protected tag created by an authorized maintainer for a revision on the
main branch. It authorizes publication once all required checks pass.

**Release attestation**:
Signed evidence linking the exact artifacts to the repository, workflow
and revision that produced them.

**Release publication**:
Making the verified and signed artifacts available under an immutable
version. A failed or missing required check blocks publication.

**Withdrawal**:
Permanently retiring a published version and recording the reason.
The version remains available with a warning and is excluded from automatic
installation. Legal or security requirements can require removal.
A replacement must have a new **compiler version**.
