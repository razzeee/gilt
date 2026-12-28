# 31: Audit remaining differences

**What to build:** Give maintainers a list of production behaviors still missing from the migration.

**Requirements:** REQ-scope, REQ-release

**Blocked by:** 01: Compare installed commands

**Status:** ready-for-agent

- [ ] Map each command, option, format, target and rejection case to a reviewed test and ticket or an explicit gap. Include standalone-only workflows separately.
- [ ] For each gap, propose an independently testable follow-up and identify whether it blocks shell retirement or default promotion. Keep unresolved gaps visible to the relevant check.
- [ ] Demonstrate that an untested combination cannot count as passing.
