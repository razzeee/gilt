# 03: Open the counter on Linux

**What to build:** Build the counter as a Linux x86-64 executable that opens a native window without a browser, webview or local UI server.

**Requirements:** REQ-project, REQ-desktop, REQ-access

**Blocked by:** 01: Run a typed counter

**Status:** done

- [x] Launch the generated executable, activate the named button by keyboard and pointer and observe exactly one increment per action.
- [x] Resize the window, confirm the count and visible focus survive, then close and verify clean exit.
- [x] Document required system libraries and check that startup without a display explains how to recover.
