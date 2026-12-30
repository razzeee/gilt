# 05: Build both targets together

**What to build:** Let an author request both counter outputs in one public build and keep the last working pair when either target fails.

**Requirements:** REQ-project, REQ-build, REQ-effects

**Blocked by:** 03: Open the counter on Linux; 04: Open the counter in a browser

**Status:** ready-for-agent

- [ ] Compare separate and combined builds. Run both outputs and check matching source identity, compiler, targets, services, limits and proof outcomes.
- [ ] Request a native-only service on web. Check a failing exit status, source location and human and structured diagnostics before publication.
- [ ] Verify both prior outputs remain byte-identical and runnable after a failed combined build.
