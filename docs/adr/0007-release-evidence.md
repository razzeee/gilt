# Use isolated builds and a public release to establish compiler independence

Use separate, fresh GitHub-hosted runners with identical declared inputs
and a build image pinned by digest. Compare the unsigned binary archive,
matching source archive and manifest byte for byte. Isolation avoids the
need to operate private build machines or appoint a second operator.
It does not establish physical separation.

Keep benchmarks separate from release qualification. This replaces the
alpha warning and stable release block in [ADR 0003](0003-release-authorization.md).
Performance claims still require supporting measurements. Preserve the
correctness, compatibility, redistribution and publication checks.

A public alpha counts toward [Rust retirement](0002-self-hosted-development.md)
once the published package passes installation, verification and execution.
A rehearsal cannot satisfy this requirement. An alpha compatibility
exception remains a parity gap that must close before retirement.
