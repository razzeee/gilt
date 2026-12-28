# 13: Report what a build checked

**What to build:** Let users identify the artifact produced by a file or project build and the checks that apply to it.

**Requirements:** REQ-scope, REQ-evidence, REQ-executable

**Blocked by:** 09: Select consistent type checks

**Status:** ready-for-agent

- [ ] Identify selected sources, target, entry point and exact artifact. Report source proof, certificate replay and executable validation separately with assumptions and bounds.
- [ ] Show a source-only success with executable validation omitted. Reject an unsupported requested combination. Compare human and supported machine output.
