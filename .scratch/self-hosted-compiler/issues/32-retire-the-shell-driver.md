# 32: Retire the shell driver

**What to build:** Let the installed gilt executable handle every existing standalone workflow without delegating to a shell driver or Rust.

**Requirements:** REQ-driver, REQ-cli, REQ-language

**Blocked by:** 08: Run selected tests; 10: Run exhaustive file tests; 12: Prove modular calls; 17: Build a project source; 18: Build a native library; 22: Publish multiple targets; 25: Verify bounded loops; 26: Preview workspace edits; 28: Navigate and format; 30: Rebuild through gilt; 31: Audit remaining differences

**Status:** ready-for-agent

- [ ] Run the standalone inventory on relocated C and direct installations with the old driver and Rust unavailable. Resolve every retirement blocker first.
- [ ] Check help, invalid arguments, supported streams, missing tools and interrupted publication. Preserve the documented seed launcher.
- [ ] Remove the old installed driver only after all callers migrate. Document external tools and verify no fallback remains.
