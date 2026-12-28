# 28: Relocate an installed compiler

**What to build:** Run transfer after removing the original installation.

**Requirements:** REQ-portability, REQ-tools

**Blocked by:** 09: Ship the transfer workflow

**Status:** done

- [x] Resolve host tools at the destination.
- [x] Move remaining result parsing, witness handling and diagnostic formatting from shell and awk into gilt.
- [x] Move the stage to a path containing spaces and remove a required utility. Report the affected operation before publication.
