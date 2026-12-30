# Release trust policy

Run the local policy cases with:

```sh
python3 -m unittest discover -s scripts -p test_release_policy.py
```

The cases exercise [the release decisions](../scripts/release_policy.py)
with synthetic evidence. They confer no rights to share or sign files.
The [Linux reference archive review](../scripts/linux_notices.py) still
applies to the Rust package. The C trial requires separate approval.

## Check redistribution of a C trial

Human approval is pending. Keep the trial private, including CI artifacts.
The [inventory](trial-inventory.json) describes one version of gilt. The
seed, runtime, examples and rebuild files share its declared grant. The
host supplies glibc and the listed tools. The archives contain no separate
dependency packages. `flattened` files lose their directory prefix in the
binary archive. The build appends `native_io_suffix` and the contents of
`native_strings.h` and `native_strings.c` to `native_io.c`.

Run this private check before requesting review. Set `trial` and `source`
to the binary and source archive paths. Keep the manifest beside the binary.

```sh
PYTHONPATH=scripts python3 -c '
from pathlib import Path
import sys
from trial_review import check_inventory
check_inventory(Path(sys.argv[1]), Path(sys.argv[2]))
' "$trial" "$source"
```

Success means the files match the inventory. It grants no permission to
upload them. A measured glibc requirement of 2.38 meets the supported
minimum of 2.44 but falls outside an inventory that records 2.44 as the
measured requirement. Keep that build private until a human reviews the
changed scope.

Before any public transfer, including an expiring upload:

1. Have the designated reviewer check the grant, notices, build inputs,
   linked code and source obligations. Resolve all questions first.
   The approval is a detached OpenSSH signature over the exact inventory
   bytes in namespace `gilt-redistribution-approved-v1`. Administrators
   must supply an independent allowed signers file with an exact principal
   and public key for each authorized human. Use one principal per line.
   The gate ignores wildcards and lists of principals. Remove revoked keys.
2. Verify the [offline rebuild](rebuild-trial.md) against the intended
   revision. Check the diff for embedded third-party code, static libraries,
   new notices and changes to terms. ELF dependency names cannot establish
   those facts. Require a new inventory and approval for any change of
   scope. Obtain the authenticated `matching_source` result for these exact
   bytes only after checking all source obligations.
3. Check both archives, including their member names, metadata and contents,
   the manifest and the inventory in private. Record their digests in a
   `Candidate` from that review. Keep it independent of the files submitted
   for transfer. Never use a candidate's own digest list as the review.
4. In the trusted workflow call
   [`require_transfer`](../scripts/trial_review.py) with the policy, binary
   and source paths, that result, reviewer principal, allowed signers path
   and signature path. Pass the reviewed candidate, proposed public output
   and private values as shown below. It checks both archives, the manifest,
   the project grant and every executable's dynamic dependencies. Stop on
   any error.
   Transfer only the immutable files identified by the returned inventory
   result. Offer the source and manifest with the binary at no extra charge.
   Repeat for each transfer. Release signing still requires qualification.

```python
from trial_review import public_output, require_transfer

output = public_output(reviewed, policy.workflow)
result = require_transfer(
    policy, trial, source, matching_source, reviewer, signers, signature,
    reviewed=reviewed, output=output, private_values=private_values)
```

Use the public names `gilt-VERSION-HOST.tar.gz`, its `.json` manifest and
`gilt-VERSION-source.tar.gz`. Keep the working directory private. Supply
`private_values` as a tuple of nonempty byte strings from the private build
configuration. Include local paths, machine and operator identifiers, network
addresses and credentials. Literal checks cannot identify unknown values or
arbitrary encodings. Review the bytes before recording their digests.

Keep all commands and their diagnostics in private logs. After the check
passes, emit only `output["workflow"]` to the public job log. Use the exact
`receipt.json` and `release-notes.md` bytes in `output` for those files.
The receipt identifies the candidate and trusted GitHub workflow. Raw build
receipts, host reports, signer lists and configuration stay private.
Never upload the whole working directory.

Exercise the gate privately with `ssh-keygen` and `readelf` on `PATH`.
Set `trial` and `source` to the archive paths and `revision` to the
expected full Git commit. The tests use a disposable key and simulated
workflow evidence. They grant no distribution rights.

```sh
GILT_TRIAL_ARCHIVE="$trial" GILT_TRIAL_SOURCE="$source" \
  GILT_TRIAL_REVISION="$revision" \
  python3 -m unittest discover -s scripts -p test_trial_review.py
```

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
   obligations. `privacy` must cover the exact reviewed bytes and workflow.
   An ordinary edit can reuse unchanged inventory approval, but all three
   checks must cover the new bytes.
2. `require_qualification` also requires the self-hosted and Rust reference
   checks, compatibility, clean and independent rebuilds, a native host run
   and an upgrade check. Each must report `passed`.
3. `require_signing` also requires an authorized maintainer's protected
   `vVERSION` tag in that repository at the tested revision on `main` or
   reachable from it. The tag cannot replace human review.
4. `require_publication` also requires `provenance` to pass offline
   verification of GitHub artifact attestations for the tested bytes.

## Performance claims

Release, default promotion and Rust retirement require no benchmark receipt,
idle approval or performance budget. Missing, inconclusive and over-budget
measurements leave these decisions unchanged.

Before signing and again before publication, the trusted caller must review
the release material and pass each performance claim verbatim in the
`performance_claims` tuple. For example, `performance_claims=("Cold builds took 4 s",)`
requires a passing `performance_claim:Cold builds took 4 s` result for the
same candidate and workflow. Issue that result only after verifying that
the measurements support the wording, workload and conditions. Keep
cross-language comparisons in [Split](https://github.com/razzeee/language-benchmarks).
Remove unsupported claims before proceeding. Omit the argument for a release
without claims.

## Verify a trial offline

The release workflow must attest all tested files together with GitHub
Actions OIDC and GitHub artifact attestations. It needs no stored signing
key. Use one SLSA provenance v1 statement with a distinct basename and
SHA-256 for each subject: the binary archive, its `.json` manifest, the
matching source archive and each additional release file, including the
inventory, checksums and release notes. Keep the bundle separate.

Use a trusted checkout, Python 3.11 or later and GitHub CLI with offline
attestation support. The local tests use `gh` 2.101.0. Provision the trusted
root JSONL file and its expected SHA-256 through a trusted channel before
going offline. Obtain the expected publisher, repository, workflow path,
full commit, version and target independently of the download. Never use
the fixture root for a release.

Keep the files in a private directory. Before extraction or execution, run:

```sh
trial() {
  python3 scripts/verify_release.py "$archive" "$source" \
    --bundle "$bundle" --root "$root" --root-sha256 "$root_sha256" \
    --publisher "$owner" --repository "$owner/$repo" \
    --workflow .github/workflows/release.yml --revision "$commit" \
    --version "$version" --target x86_64-unknown-linux-gnu \
    --asset inventory.json --asset SHA256SUMS --asset release-notes.md "$@"
}
trial
```

Use the approved workflow path and list each additional subject with
`--asset`. The verifier expects the signing workflow in the same repository
at `refs/tags/vVERSION` and checks both source and signer revisions.
It checks the manifest's version, host, revision, C route and archive
digest. It prints a JSON map of verified filenames to SHA-256 digests.
Stop on any error. Use only those exact bytes for installation. A checksum
beside the download cannot authenticate it. The signing policy separately
checks tag protection, maintainer authority and reachability from `main`.

Run the local rehearsal on Linux with user namespaces enabled:

```sh
unshare -Urn python3 -m unittest discover -s scripts -p test_verify_release.py
```

The fixture uses a local certificate authority and an OpenSSL timestamp
over a test signature. The archives contain opaque test bytes. This
exercise checks the offline decision. Real GitHub signing and verification
remain pending.

## Install and select a trial

The GNU/Linux x86-64 trial requires glibc 2.44 or later. Check your host
with `getconf GNU_LIBC_VERSION`. Even if `runtime.glibc_required` reports
2.38, the installer rejects glibc 2.43. Only a clean native run on glibc
2.44 can qualify the trial. A change to `runtime.glibc_min` requires
explicit review of the support policy and a new inventory approval.

On GNU/Linux x86-64, use the function above with a directory you own.
Use mode `0700`. The installer rejects group or other access, including
read-only access. Keep each download, its attestation bundle and the
independent trust inputs for later switches. Installation, activation and
removal each repeat offline verification.

```sh
prefix=$(mktemp -d "$HOME/gilt-trials.XXXXXXXX") || exit 1
compiler=$(trial --prefix "$prefix") || exit 1
"$compiler" --version
```

This extracts one version without running it or changing `PATH`. Use the
printed executable path to try it directly. Leave cache variables unset
for direct runs. To select it for calls through `"$prefix/gilt"`, run:

```sh
trial --prefix "$prefix" --activate && "$prefix/gilt" --version
```

The installer checks installed files and runs the version check and seven
transfer examples in a temporary directory before replacing the link.
These examples do not prove the contracts. The launcher separates existing
`GILT_NATIVE_CACHE` and `GILT_PROOF_CACHE` directories by archive digest.

For a second version, set the download and verification variables for that
version and reuse the same prefix. Extract it first, then activate it.
To roll back, restore the previous version's inputs and repeat `--activate`.
If activation stops before the atomic link replacement, the previous
selection stays active. Run `"$prefix/gilt" --version` to check which
version the link selects before retrying.
To remove an inactive version, select its inputs and run
`trial --prefix "$prefix" --remove`. The installer refuses to remove the
active version or a directory with changed or extra files.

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

The [transfer workflow check](../scripts/check_workflow.py) requires all
three rounds of example, cold proof and session proof results. Both proof
methods must reject all three seeded defects. The example tests miss them.
The modular check also replays solver queries and checks that a leaf refactor
preserves caller obligations. These checks use no timing thresholds.

Only record `rust_reference` as passed after the entire workflow succeeds.
Repeat the comparison with the installed candidate. Bind its `differences`
to the `compatibility` result as a tuple. A checkout run alone cannot
qualify an archive.

## Assess a host default

Keep the trial prefix off `PATH`. Selecting `"$prefix/gilt"` changes only
the private link. A successful trial leaves the host default in place.

Choose the host target and a unique run ID before collecting fresh
`self_hosted`, `rust_reference`, `compatibility` and `native_host` results.
Use that ID as `Result.promotion_run` on each authenticated result. Keep
the expected ID independent of the reports. Never reuse an ID or relabel
release results for promotion.

```python
policy.require_promotion_checks(candidate, checks, host=target, run=run_id)
```

The policy rejects results for another run, host, candidate or workflow.
Every compatibility difference blocks promotion, including the alpha
exception. Benchmark outcomes have no effect. Passing these checks neither
changes the default nor establishes Rust retirement readiness.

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
