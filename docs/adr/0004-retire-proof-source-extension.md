# Use .gilt as the only source extension

With no known external projects requiring a transition period, migrate every
tracked `.proof` source once, including fixtures and archived copies. The
first trial release will reject legacy source paths explicitly, including
during project discovery, so a rename cannot silently reduce verification
scope. We will not ship a migration command.

## Evidence

Update path references and verify the original source hashes and contract
values. Stop on collisions or ambiguous mappings. Keep historical commits,
tags, signed or hash-bound records and frozen study protocols intact.
When a record binds an old filename, document its mapping to the renamed
file and verify the original bytes.

New evidence uses `source.gilt`. Evidence readers retain support for
`source.proof` in historical records. Names unrelated to source files,
such as the `verify.proof` policy, keep their meaning.
