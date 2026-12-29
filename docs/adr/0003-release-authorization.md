# Separate redistribution review from release publication

Public verification artifacts let independent builders compare unsigned
bytes, so their contents and source obligations need review before upload.
Reuse human review while the covered inventory and terms remain unchanged.
A maintainer's release tag authorizes automated signing and publication of
the tested artifacts only after every required check passes, with no override.

## Release controls

Keep the reviewed inventory in the repository in a machine-readable form.
Check it before sharing any distributable artifact, including temporary
verification builds. Ordinary edits within reviewed components can reuse
the decision while the grants, notices and obligations remain unchanged.

Only authorized maintainers may create protected release tags on commits
reachable from `main`. The tag must be `v` followed by the exact value in
`VERSION`. Use GitHub artifact attestations so that verifiers can check the
publisher and build identity offline without a long-lived CI signing key.

Publish the binary, matching source, manifest, checksums, verification
material and release notes together on GitHub Releases. Mark alphas as
prereleases and exclude them from stable selection. Record withdrawals
permanently and issue replacements under new versions.

Retry an infrastructure failure against the same immutable tag. Any source
change requires a new version. Keep withdrawn releases available with a
warning and exclude them from automatic installation unless legal or
security requirements force removal.

An alpha may document known compatibility differences outside its advertised
scope. New regressions, silent fallbacks and incorrect verification results
block publication. A confirmed performance budget breach warrants a warning
for an alpha and blocks a stable release. Inconclusive measurements prevent
performance claims while ordinary development can continue.
