# Release trust policy

Run the local policy cases with:

```sh
python3 -m unittest discover -s scripts -p test_release_policy.py
```

The cases exercise [the release decisions](../scripts/release_policy.py)
with synthetic evidence. They confer no rights to share or sign files.
The [existing Linux archive and manifest review](../scripts/linux_notices.py)
still applies before transfer.

## What the caller must verify

Run the policy from an independently trusted checkout. Supply `Policy` with
the authorized human reviewers, tag creators and exact GitHub publisher,
repository and workflow path. Keep these settings outside candidate control.
Only a trusted caller may construct `Review`, `Result` and `Tag` records after
authenticating their origin and contents. These types perform no authentication.
Never deserialize candidate claims into those records. Reject duplicate or
conflicting evidence before creating the check map.

Read `VERSION` at the expected full Git revision. Compute the candidate's
SHA-256 digests over the actual binary archive, matching source archive,
manifest and repository inventory. Check the target against the manifest.
Each result must cover its own check name, the entire candidate identity and
the trusted workflow. A failed decision raises `ValueError`. Stop on any error.

## Decisions

1. `require_distribution` applies even to expiring unsigned verification
   uploads. A human must approve the exact machine-readable inventory.
   Include components, dependency versions, licenses, grants, terms, notices
   and source obligations. Distinguish external prerequisites. Any change to
   the inventory requires fresh review. For every build, `inventory` must
   reconcile both archives and linked components with that inventory.
   `matching_source` must establish that the source and notices meet all
   obligations. An ordinary edit can reuse unchanged inventory approval,
   but both checks must cover the new bytes.
2. `require_qualification` also requires the self-hosted and Rust reference
   checks, compatibility and performance decisions, clean and independent
   rebuilds, a native host run and an upgrade check. Each must report
   `passed`. A performance decision covers the applicable release policy.
   It does not establish a performance claim.
3. `require_signing` also requires an authorized maintainer's protected
   `vVERSION` tag in that repository at the tested revision on `main` or
   reachable from it. The tag cannot replace human review.
4. `require_publication` also requires `provenance` to pass offline
   verification of GitHub artifact attestations for the tested bytes.

## Reference checks

Ordinary pushes and pull requests run the C seed, smoke and standalone
tests. Invoke [Rust reference](../.github/workflows/reference.yml) separately
for every release and host default promotion. The native platform workflows
still run on `native-builds` and by manual dispatch.

The reference workflow builds both compilers at the same revision. To
repeat the comparison locally with a fresh output directory, run:

```sh
cargo build --locked --bin gilt
scripts/dev build ./stage
python3 scripts/check_reference.py target/debug/gilt ./stage/gilt-driver
```

Both compilers must match the reviewed results for the repaired identity,
every byte witness, arithmetic failures, a vacuous contract and input limits.
The alpha exception `unsupported exhaustive domain` covers only exhaustive
checking of `Option<u8>` identity. Rust verifies 257 inputs. The standalone
compiler must report `unsupported-domain` and an inconclusive function.

Only record `rust_reference` as passed after the entire workflow succeeds.
Repeat the comparison with the installed candidate. Bind its `differences`
to the `compatibility` result as a tuple. A checkout run alone cannot
qualify an archive. Before default promotion, call `require_promotion_checks`
with fresh results for that host and candidate. It rejects every difference,
including the alpha exception. These checks do not authorize a default change.

## Pending external prerequisites

- Repository administrators must designate reviewers and tag creators,
  protect `main` and workflow changes, require checks without bypass,
  restrict release tag creation and prevent tag changes or deletion.
- Redistribution reviewers must supply authenticated approval. Build and
  host operators must provide independent evidence for the actual candidate.
- Release maintainers must pin GitHub identities and provision offline trust
  roots independently. They must verify tag history and ancestry, restrict
  signing and publication permissions to the protected workflow and enable
  immutable releases. Retry only infrastructure failures on unchanged inputs
  and the same immutable tag. Source changes require a new version.

These settings and live service checks remain unverified.
