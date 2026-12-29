# Release, install and upgrade gilt reproducibly

**Status:** ready-for-agent

## Problem Statement

The Linux packaging workflow compares two clean builds on one runner, verifies the archive checksum and exercises the extracted compiler. A developer downloading a release also needs to know who produced it, whether it works on a clean machine, which tools each command needs and how to recover from a failed upgrade.

## Solution

Prepare the opt-in [standalone release](../standalone-release/spec.md) for GNU/Linux x86-64. Ship the C route's ready-to-run self-hosted compiler without a Rust compiler or fallback. Verify the archive and its provenance independently, install it without administrator rights, run a reviewed example and rehearse upgrade and rollback.

## User Stories

1. As a developer, I want to select a compatible download, so that I can install gilt without building it.
2. As a user, I want to verify the publisher and exact archive, so that I can detect substitution before installation.
3. As a maintainer, I want to rebuild from identified inputs, so that I can investigate a differing artifact.
4. As a distributor, I want an inventory of shipped components and notices, so that I can review redistribution obligations.
5. As a user, I want installation under my own prefix, so that I do not need administrator access.
6. As a compiler user, I want dependencies listed by operation, so that I can install only the tools I need.
7. As an offline developer, I want the installed examples and help to work locally, so that I can check the package without a network connection.
8. As a verifier user, I want a missing solver to stop a required proof, so that an incomplete installation cannot claim success.
9. As a bootstrap maintainer, I want the packaged sources to reproduce a working stage, so that a checkout cannot conceal a missing file.
10. As a team lead, I want two versions installed together, so that I can compare behavior before upgrading.
11. As a user, I want an interrupted upgrade to preserve my current compiler, so that I can continue working.
12. As a project owner, I want rollback to preserve my contracts and source files, so that tool changes cannot rewrite reviewed inputs.
13. As a release owner, I want missing platform evidence visible, so that cross-compilation alone cannot qualify an advertised host.
14. As a researcher, I want historical results kept separate from release payloads, so that packaging cleanup cannot invalidate earlier studies.

## Implementation Decisions

- [REQ-identity] Read both compilers' `YYYY.M.PATCH` version and optional prerelease suffix from the committed `VERSION`. Start the release month at patch zero and alpha one. Rebuilds retain that version. Bind each artifact to the version, source revision, target triple, minimum runtime requirements, toolchain versions, locked dependencies and enabled capabilities. Check package name, compiler version, manifest and release metadata for agreement. Distinguish the compiler host from generated application targets.
- [REQ-content] Maintain an explicit package inventory with relative paths, file types, permissions, sizes and digests. Include the compiler, runnable examples, required bootstrap inputs, guidance and notices. Exclude local experiments, caches, private trials and machine paths. Audit stale experimental references separately and preserve archived evidence.
- [REQ-licenses] Keep a machine-readable inventory of shipped source, linked dependencies, runtime components and bundled tools with versions, grants, notices and redistribution terms in the repository. Distinguish external prerequisites. Require human review of the inventory and renew it when covered inputs or terms change. Before any public upload, check the candidate against the reviewed inventory and satisfy all source obligations. This permits public unsigned verification artifacts, even before release authorization. Unresolved obligations block distribution.
- [REQ-reproduce] Retain the same-host clean rebuild comparison. Repeat on an independent clean host with the same declared inputs, distinct directories and controlled locale, timestamps and archive ordering. Compare unsigned payloads byte for byte and report the first differing entry. Record differences in external attestations separately. Limit reproducibility claims to successful comparisons.
- [REQ-provenance] Bind the manifest and exact release artifacts to GitHub artifact attestations. Verify the digests, independently configured publisher, repository, workflow and expected revision offline before installation. Document offline verification inputs. A colocated checksum establishes file consistency only. Use test identities for rehearsals.
- [REQ-install] Support manual extraction and a versioned user-owned installation prefix without global configuration changes. Validate archive entries, permitted destinations and available space before activation. Reject escaping paths, unexpected links, collisions and incompatible hosts. Preserve unrelated files and permissions.
- [REQ-smoke] On a clean supported host without the checkout or build caches, run version, help and bundled guidance without development tools. Exercise samples, a reviewed positive and negative proof and a supported native application with their declared prerequisites. Accept only `.gilt` source files. Require explicit rejection of `.proof` inputs and projects that discover them. Exercise the packaged C seed and two successive installed stages with their declared dependencies. Verify stage contents and scanner data.
- [REQ-dependencies] Publish prerequisites separately for execution, verification, native and web builds, bootstrap and optional backends. Test missing dependencies one at a time. Preserve supported commands, report the operation that needs the tool and never change a requested backend or proof scope.
- [REQ-upgrade] Install side by side, smoke-test the candidate privately and switch the active version atomically. Serialize competing activations. On interruption retain one complete active version. Support explicit rollback and removal of a selected version. Separate incompatible caches and preserve user projects, trusted inputs and unrelated installations.
- [REQ-platforms] Qualify each host independently. Record real host, emulated, translated, cross-built and unavailable results separately. Require a successful clean installation and run on the advertised host for the exact release candidate. Keep older CI evidence dated and visible.
- [REQ-publish] Rehearse locally with synthetic files. An authorized maintainer creates a protected tag matching `v` plus `VERSION` on a commit reachable from `main`. Automate signing and publication only after every required check passes for the exact tested bytes, without overrides. Publish the binary, matching source archive, manifest, checksums, verification material and release notes together on GitHub Releases. Include the support matrix, changes and limits. Mark alphas as prereleases and exclude them from stable selection. Verify downloads independently. Retry infrastructure failures on the same immutable tag. Source changes and replacements require new versions. Record withdrawals permanently, warn users and exclude withdrawn versions from automatic installation. Retain the assets unless legal or security requirements force removal.

## Testing Decisions

Treat the archive and documented commands as the public interface. Extend the existing Linux package workflow and installed bootstrap comparisons. Use an independent manifest reader and fresh installation roots.

1. Rebuild in paths containing spaces under distinct users. Introduce a timestamp difference, a missing bootstrap input and an unexpected file separately. Require localized failures.
2. Change archive bytes and update the adjacent checksum. Reject the result against the original authenticated manifest. Also reject a wrong publisher, release revision or target.
3. Install offline on a clean host. Remove Z3, the native toolchain and optional web tools separately. Confirm the documented command matrix and unchanged prior artifacts.
4. Interrupt each upgrade phase, simulate insufficient space and race two local activations. Run the active compiler after each case and compare project and baseline digests before and after rollback and removal.
5. Complete a local publication rehearsal with one platform unavailable. Verify that only qualified platforms appear and that no public service receives an upload.

## Out of Scope

Choosing a new project license, changing signing credentials, automatic background updates, system package manager integration, mobile stores and mandatory releases for every application target.

## Further Notes

Completed checks on older packages remain historical evidence. Qualify the exact trial package separately. Record archive reproducibility, bootstrap agreement, successful execution and source proof separately. This specification grants no publication authority.
