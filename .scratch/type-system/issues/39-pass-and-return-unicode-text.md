# 39: Pass and return Unicode text

**What to build:** Run pure string literals, calls and branches. Preserve an identifier named string, reject malformed escapes and refuse unbounded exhaustive checking.

**Requirements:** REQ-string-type, REQ-context, REQ-extended-scope

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Return Unicode literals through branches and calls with quotes, backslashes, tabs, line breaks and zeroes intact. Preserve string as an identifier.
- [ ] Reject bad escapes, surrogate code points and malformed UTF-8 at their source. An exhaustive request reports incomplete.
