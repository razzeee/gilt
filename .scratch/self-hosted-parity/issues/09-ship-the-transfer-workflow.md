# 09: Ship the transfer workflow

**What to build:** Prove, test, build and run the unchanged policy on Linux x86-64 with Z3 and documented utilities only.

**Requirements:** REQ-transfer, REQ-tools, REQ-discovery

**Blocked by:** 02: Check arithmetic and guarded branches; 04: Reject invalid input records; 05: Read trusted snapshots without Node; 06: Run installed examples without Node; 07: Publish requested targets together

**Status:** done

- [x] Check a second policy and reject a faulty debit. Publish runnable instructions.
- [x] Check balance and capacity boundaries independently. A faulty debit must fail under the unchanged snapshot and leave no new executable.
