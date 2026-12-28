# 17: Protect integer interfaces across edits

**What to build:** Change sign, width, conversion or tag order under fixed reviews. Compare project, workspace, preview and modular results with clean runs, including stale callers and weak contracts.

**Requirements:** REQ-review, REQ-reuse, REQ-symbolic, REQ-diagnostics

**Blocked by:** 14: Convert across integer signs and widths; 15: Match mixed integer payloads

**Status:** ready-for-agent

- [ ] Each protected type or conversion edit fails against unchanged trusted inputs. Alias-only changes retain current source spans.
- [ ] Compare edited, restored and clean checks including caller invalidation, weak-contract classification and final structured summaries.
