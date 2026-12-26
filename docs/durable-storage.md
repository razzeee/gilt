# Concrete durable transfer store

The bounded implementation is a two-account, append-only journal. Each committed
record contains both balances, the request identity, authorization decision, and
the hash of the preceding record. There is no separately updated account file:
readers reconstruct the pair from the validated journal while holding the same
exclusive OS file lock as writers. This directly avoids torn pair visibility.

Protocol: acquire `.lock`; validate the complete committed prefix; write the next
record to `.pending`; sync that file; rename it to its sequence-numbered committed
name; sync the directory; acknowledge. Only committed filenames participate in
recovery. An interrupted pending file is ignored. After rename but before directory
sync the outcome is uncertain: retry the same request identity. Repeating an
identical request returns its original result without applying it again; reusing
an identity with different parameters fails. Rejected requests are recorded too.

Recovery rejects gaps, malformed records, hash failures, predecessor mismatches,
invalid transitions and duplicate request identities. Hashes detect accidental
corruption, not malicious rewriting or loss of an entire valid suffix. There is no
garbage collection: retaining request identities is necessary for retry safety.

Platform assumptions: a private, already durably created directory on a local
filesystem providing atomic same-directory rename, truthful file/directory fsync,
and cooperative OS file locking. All access uses this API; adversarial directory
modification, malicious authorization inputs, disk rollback, network filesystems,
and hardware violating flush semantics are outside the claim. Authorization is a
trusted caller decision. Errors during publication may mean the request committed.

This protocol realizes the pure recovery model's intact-journal, commit-record,
isolation and paired-visibility assumptions under those filesystem assumptions.
Its Rust implementation is tested against the policy; the SMT model does not
prove Rust, the OS, or physical power-loss behavior.

CLI: `gilt store <existing-directory> init 100 20`, then
`gilt store <existing-directory> transfer request-1 30 true` and
`gilt store <existing-directory> read`. The boolean is the trusted authorization
decision, not an authentication mechanism. The API holds its lock for the lifetime
of a `Store` handle. Mutations consume the handle so uncertain failures require
reopening and revalidating the journal. A retry returns the original outcome,
which can differ from the current state after later requests.

Tests exercise all six publication boundaries with both injected I/O errors and
actual subprocess exits, 20 concurrent writers, persistent rejected requests,
identity conflicts, corruption (including recomputed checksums), gaps, and
250 boundary-policy combinations compared with `examples/recovery.proof`.
