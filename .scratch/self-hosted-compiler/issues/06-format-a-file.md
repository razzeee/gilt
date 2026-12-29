# 06: Format a file

**What to build:** Let users check or rewrite a source file through the gilt driver.

**Requirements:** REQ-driver, REQ-cli, REQ-language

**Blocked by:** 05: Run samples from gilt

**Status:** done

- [x] Check and format `.gilt` inputs. Match production output and status on the second check.
- [x] Verify precise diagnostics on invalid input and preserve the original bytes after a write failure.
- [x] Exercise long input and a path containing spaces on both bootstrap routes.

The original comparison included equivalent `.proof` inputs. The [trial](../../standalone-release/spec.md)
must reject legacy paths without rewriting the files.
