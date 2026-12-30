# Compare clean builds of a private gilt trial

Use the [release trust policy](release-policy.md) before exchanging any
files. Keep all three builds and their reports private. Public verification
uploads require redistribution review. Keep signatures and attestations
separate from the unsigned files.

Run the comparison tools from a trusted checkout that contains the candidate
commit and the exact source packaging scripts and instructions used for the
trial. Set `checkout` to a clean, trusted checkout of the candidate revision.
The build runs that checkout's `scripts/package_trial.py`. Verify the revision
and scripts before execution. Put the manifest's GCC, assembler, linker and
Z3 versions on `PATH`. Use the same Python and zlib versions on all builders.

Set `private` to an existing private directory outside both checkouts. On a
Linux host with unprivileged user namespaces, run:

```sh
umask 077
unshare --user --map-user=2001 --map-group=2001 --net \
  python3 scripts/reproduce_trial.py build "$checkout" "$private/one"
unshare --user --map-user=2002 --map-group=2002 --net \
  python3 scripts/reproduce_trial.py build "$checkout" "$private/two"
```

These runs vary the effective UID on one machine. Each uses a fresh home
and temporary directory, the C locale, UTC and `SOURCE_DATE_EPOCH=0`.
The packagers sort entries, set permissions and use zero timestamps for
tar and gzip. Each output directory must be new. It contains the binary
archive, its JSON manifest, the source archive and a private `build.json`
receipt with the hashes, tool versions, revision, effective UID, temporary
directory name and a hash of the machine identity.

Set `binary` and `source` to the independently retained trial archives.
Keep the original `.json` manifest next to the binary archive.

```sh
python3 scripts/reproduce_trial.py compare "$binary" "$source" \
  "$private/one" "$private/two" > "$private/local.json"
```

Two matches give `clean_rebuild: passed` and `independent_rebuild: pending`.
The command exits 1. A third local build cannot supply hosted job evidence.

## Compare private job outputs

The [job template](../.github/trial-builds.yml.in) is inactive. It requires a
private repository and a reviewed Linux x86-64 OCI image with Python, Git,
the build tools, Z3 and the runtime inspection tools. The primary job runs
two fresh containers as users 2001 and 2002. A separate GitHub-hosted job
runs the third as user 2003. Each mounts only the clean checkout read-only
and builds offline in its own writable layer. The runner copies each result
into `$RUNNER_TEMP/trial` under the numeric user ID.

The jobs have no transfer step. Their files expire with the runners.
Hosted verification still needs a reviewed image digest, an authorized
private collection method and authenticated GitHub records for both jobs.
Keep the raw receipts and comparison report private even after review of
the archives. They contain runner and build identifiers.

For collected outputs, create `expected.json` independently of the receipts.
Use the reviewed image reference and the selected workflow run and commit.
All five values are strings. For example:

```sh
cat > "$private/expected.json" <<EOF
{
  "repository": "$repository",
  "run": "$run_id",
  "attempt": "$run_attempt",
  "revision": "$commit_sha",
  "image": "$image_name@sha256:$image_digest"
}
EOF
```

Keep each build directory intact. Compare against the retained candidate:

```sh
python3 scripts/reproduce_trial.py compare "$binary" "$source" \
  "$private/2001" "$private/2002" "$private/2003" \
  --expect "$private/expected.json" > "$private/comparison.json"
```

Exit 0 means `private_comparison: passed`. The comparison checks the binary
archive, manifest and source archive in that order. `mismatch.offset` is
the first differing byte in the file, counted from zero. For a changed tar
member, `tar_offset` counts bytes in the uncompressed stream and `entry`
names the expected member. A compression change alone also fails.
The receipts alone cannot authenticate a GitHub run. Even a match leaves
`independent_rebuild: pending`. The hosted check requires separate jobs
with isolated state. It makes no claim about physical machines and needs
no second operator.
