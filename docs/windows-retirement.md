# Check a standalone gilt build on Windows

Windows coverage remains open. The standalone compiler still needs native
Windows stages and Windows output support. Run each command on its matching
architecture once those stages are available. A Linux cross-build alone
cannot establish either result.

Use a clean checkout of the selected revision, native Python, Git and a
standalone stage built for that revision. Keep Rust and Cargo off `PATH`.
Set `GILT_DRIVER` to the full path of `gilt-driver.exe` and
`GILT_DRIVER_SHA256` to its independently recorded SHA-256 digest. Keep
the stage and any redirected output outside the checkout.

On x86-64, use an x64 MSVC developer prompt with Clang and `lld-link`:

```powershell
python -m scripts.retirement_windows windows-x86_64 $env:GILT_DRIVER $env:GILT_DRIVER_SHA256
```

On ARM64, use native ARM64 Python:

```powershell
python -m scripts.retirement_windows windows-arm64 $env:GILT_DRIVER $env:GILT_DRIVER_SHA256
```

Both runs build and execute a console program with unsigned 64-bit limits
and malformed inputs. ARM64 also checks an 8-bit input boundary. On x86-64,
MSVC links the [C caller](../tests/windows_dll/client.c) with `program.lib`.
This import library requires `program.dll` at runtime. The check compares
exports and imports, then runs the caller to check ABI version, status
codes, unchanged output on errors and recovery. Neither Windows target
advertises a standalone static library.

Keep the JSON records private. A failure exits nonzero without a record.
Pass both records, the full selected Git revision and independently pinned
artifact hashes to `scripts.retirement_windows.validate_windows`. Key the
hashes by target and then by each check in `REQUIREMENTS`. Any returned
error leaves coverage incomplete. A record alone cannot authenticate its
builder or establish the origin of the supplied stage.
