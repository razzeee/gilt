# Ship a standalone gilt trial for GNU/Linux x86-64

A contributor can build and check gilt with the C seed and no Rust installation.
A user can try a prebuilt `gilt` offline without changing the active compiler.
Maintainers keep the Rust reference available for independent checks until a
separate retirement decision.

Use the [glossary](../../GLOSSARY.md) and [ADRs 0001 through 0004](../../docs/adr/).
Reuse the checks in [release distribution](../release-distribution/spec.md),
[self-hosting](../self-hosted-compiler/spec.md) and [parity](../self-hosted-parity/spec.md).
For this trial the C route supplies the executable and ADR 0004 replaces the
older dual-extension requirements. Earlier package results describe earlier bytes.

## Migrate before enforcing the source rule

- [REQ-paths] Rename every tracked gilt source to `.gilt` once. Preserve bytes, contract values, expected results and verification scope. Check each old path and digest against the original revision. Stop on collisions, omissions or ambiguous mappings.
- [REQ-history] Preserve commits, tags, frozen protocols, bound records and measurements. Resolve historical `source.proof` through a documented, hash-checked mapping. Write `source.gilt` for new evidence.
- [REQ-consumers] Update maintained editor integrations and Split inputs. Track external revisions and missing evidence explicitly.
- [REQ-reject] Both compilers reject `.proof` source paths on explicit input and discovery, including mixed projects. Identify the path and suggest renaming to `.gilt`. Preserve unrelated names such as `verify.proof`. Ship no migration command.

## Develop and compare

- [REQ-version] Commit one `VERSION` for both compilers and artifacts. Use `YYYY.M.PATCH` with optional prerelease suffix. Choose the release month at preparation, start at `.0-alpha.1`, and keep rebuilds independent of wall time, editions, CLI compatibility and ABI.
- [REQ-smoke] Make the C seed, self-hosted tests and a short correctness smoke check the default local workflow without Rust, installed gilt or benchmark competitors.
- [REQ-ci] Run that workflow in default CI. Require a separate Rust reference check for every release and default promotion. Compare both compilers against independently reviewed expectations.
- [REQ-split] Use self-hosted gilt as the primary gilt entry in current Split comparisons with Blood, Rust and C compiled by GCC. Report the Rust gilt reference separately. Preserve historical study identities and protocols.
- [REQ-budget] Confirm a budget breach only in a second independent idle session. Warn on confirmed breaches for alphas and block stable releases. Inconclusive evidence precludes performance claims and leaves routine work available.

## Try the installed command

- [REQ-scope] Publish the supported commands, limits, proof scope and prerequisites by operation. Known unsupported requests return stable codes with actionable diagnostics. Never switch compiler, backend or verification scope silently.
- [REQ-guidance] Standalone help, version and bundled skills work offline without development tools and describe the actual capabilities of the installed version.
- [REQ-package] Deliver a relocatable C-built `gilt` for GNU/Linux x86-64 with no public `stage/gilt` path, Rust compiler, Rust toolchain dependency or reference fallback. Bind the exact payload to the revision, version, host, runtime floor, toolchain, inputs and capability list.
- [REQ-rebuild] Keep the C seed and direct rebuild routes operational from checkout and matching source. Verify two successive stages per route, scanner data and independent behavior after relocation.
- [REQ-install] Support manual extraction and side-by-side user installations. Require explicit trial selection and activation. Preserve the active compiler on failure and support atomic rollback without modifying projects or trusted inputs.
- [REQ-host] Qualify the exact candidate by clean installation, verification and execution on a real advertised host. Distinguish missing, cross-built, translated and emulated evidence.

## Control distribution

- [REQ-review] Check a machine-readable inventory against authenticated human redistribution review before any public artifact, including temporary verification uploads. Reuse approval only while components, dependencies, grants, terms, notices and obligations remain covered.
- [REQ-source] Pair each distributed binary with matching source, dependency sources, build instructions, licenses and notices sufficient for an offline rebuild with declared tools.
- [REQ-bytes] Compare unsigned payloads byte for byte across two clean same-host builds and an independent clean host with identical declared inputs. Report the first mismatch. Keep attestations separate.
- [REQ-gates] Bind required checks to the candidate. Missing or failed checks block release without override. Allow only documented alpha differences outside advertised capabilities. New regressions, false verification results and silent fallbacks always block.
- [REQ-tag] Only an authorized maintainer's protected `vVERSION` tag on a commit reachable from `main` authorizes automated signing and publication after checks. Retry only infrastructure failures on the unchanged tag. Source changes require a new version.
- [REQ-attest] Use GitHub artifact attestations for the tested bytes. Verify offline against independently configured trust roots, publisher, repository, workflow and expected revision before installation.
- [REQ-publish] Rehearse locally before authorized immutable GitHub Releases publication. Include binary, matching source, manifest, checksums, verification material and release notes together. Set `prerelease: true` for every alpha on GitHub Releases. Exclude prereleases from stable selection. Reject an unmarked alpha even if it cannot become the latest stable release.
- [REQ-withdraw] Record permanent withdrawal reasons and exclude withdrawn versions from automatic installation. Retain warned downloads unless legal or security requirements force removal. Replace only under a new version.
- [REQ-retire] Separate trial, host default promotion and Rust retirement. Require full parity, independent regressions, reproducible builds and a successful self-hosted release cycle before retirement. Preserve a verified historical reference.

## Evidence and authority

Start each change with a failing case at the agreed public interface. Recheck
the faulty variant against the same trusted inputs after the fix. Keep proof,
execution, compiler agreement and byte equality as separate results.

Tickets 01 through 07 can start together. Keep path edits in their assigned
areas. Apply shared workflow changes after migration. A ready ticket permits
planning local work only. This plan grants no external changes, real signing,
upload, tag creation, promotion or retirement. Record pending external checks
as missing until the responsible party supplies evidence. Fixture results
establish only rehearsal behavior.
