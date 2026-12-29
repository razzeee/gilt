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
The command exits 1. Have an independent builder run `build` once on a
separate clean host with the same inputs. Authenticate the builder, host,
build procedure and receipt through a trusted channel. A machine ID hash
can detect reuse but cannot prove independence. After private transfer,
include the complete third directory:

```sh
python3 scripts/reproduce_trial.py compare "$binary" "$source" \
  "$private/one" "$private/two" "$private/third" > "$private/comparison.json"
```

Exit 0 requires all three builds to match. The comparison checks the binary
archive, manifest and source archive in that order. `mismatch.offset` is
the first differing byte in the file, counted from zero. For a changed tar
member, `tar_offset` counts bytes in the uncompressed stream and `entry`
names the expected member. A compression change alone also fails.
Byte equality leaves host qualification, contract verification and release
authorization to their separate checks.
