# 02: Replay Boolean proofs offline

**What to build:** Generate a certificate and check each inference, contradiction and admission witness without the producer.

**Requirements:** REQ-replay, REQ-policy

**Blocked by:** 01: Export a Boolean obligation

**Status:** done

- [x] Reject truncated proofs and altered premises.
- [x] Remove an inference and corrupt an admission witness separately. Neither may pass replay.

**Checks:** At `761008d`, the implementer reported 11 passing focused tests, passing formatting and focused Clippy checks, and a successful Z3 transfer proof. Integration review confirmed the checker and mutation cases. `git diff --check` passed.
