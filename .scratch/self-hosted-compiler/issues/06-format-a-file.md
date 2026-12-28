# 06: Format a file

**What to build:** Let users check or rewrite a source file through the gilt driver.

**Requirements:** REQ-driver, REQ-cli, REQ-language

**Blocked by:** 05: Run samples from gilt

**Status:** done

- [x] Check and format equivalent .gilt and .proof inputs. Match production output and status on the second check.
- [x] Verify precise diagnostics on invalid input and preserve the original bytes after a write failure.
- [x] Exercise long input and a path containing spaces on both bootstrap routes.
