# Retire Rust before Python

Freeze new language features in the Rust compiler. Keep correctness fixes
and compatibility maintenance available while self-hosted gilt reaches
parity. Establish independent regression coverage before replacing the
remaining Rust tools.

Before parity, add a language feature to self-hosted gilt only when
replacing an existing Rust tool requires it. Test that feature against
independent expectations. Keep the existing parity checks intact.

Keep Python automation through [Rust retirement](0002-self-hosted-development.md)
so the existing checks can test the replacements. Performance measurements
inform development. Retirement has no separate benchmark requirement.
The [release policy](0003-release-authorization.md) still applies to the
required self-hosted release.

Require replacements for every supported production capability across
Linux, macOS and Windows. A successful GNU/Linux trial establishes the
release milestone. It cannot establish parity on the other platforms.

Once all retirement checks pass, remove the Rust implementation, Cargo
files and vendored Rust dependencies through the normal merge process.
Use ordinary Git history to retrieve the last verified reference revision.
This avoids maintaining a separate archive or permanent tag. Retirement
requires no additional approval. Release and repository protections
continue to apply.

Then move required Python workflows to gilt. Record missing language and
standard library capabilities as requirements encountered during migration.
Keep historical experiments reproducible with their original tools.

Keep a supported C seed for a clean bootstrap. Limit other C code to the
runtime and necessary platform integration. Use small shell scripts and
platform configuration where they simplify integration.
