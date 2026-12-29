# Use calendar versions for gilt

The committed `VERSION` file sets `YYYY.M.PATCH` and an optional prerelease
suffix for both compilers and their release artifacts. This keeps rebuilds
identifiable without tying language editions, CLI compatibility or artifact
ABIs to a release date.

Choose the first alpha's year and month when preparing the release. Start
at patch zero and alpha one, for example `2026.12.0-alpha.1` for December
2026. A later rebuild reads the committed version regardless of its date.
