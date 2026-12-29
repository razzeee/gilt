# 09: Diagnose unsupported requests

**What to build:** Define the trial capability list and a stable code for each known unsupported operation or limit. Include dependency and proof requirements by command.
**Requirements:** REQ-scope, REQ-gates
**Blocked by:** 08: Reject legacy source paths
**Status:** ready-for-agent

- [ ] Exercise supported and unsupported file and project requests, flags and backends. Check codes, explanation, status and completion across human, JSON and supported JSONL output.
- [ ] Request a stronger proof than supported and force a solver timeout. Distinguish unsupported and incomplete outcomes. Preserve prior outputs and execute no fallback.
