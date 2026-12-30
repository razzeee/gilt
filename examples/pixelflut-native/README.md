# Send a PNG to a Pixelflut server

The Linux client decodes one PNG, prepares the commands in memory and
replays them on one plaintext TCP connection. It needs no Python at runtime.
Use the existing Python client for hostnames or other image formats.

## Build

Install Rust with Cargo, GCC, binutils and the libpng 1.6 development
package. On Fedora the library package is `libpng-devel`. Run these
commands from the repository root in a fresh directory for the example:

```sh
cargo build --locked --bin gilt
cp -r examples/pixelflut-native png-client
cp -r packages/png packages/pixelflut png-client/
cd png-client
cp "$(gcc -print-file-name=libpng16.so.16)" png/
sha256sum png/adapter.c png/libpng16.so.16 png/gilt.json
```

Review the adapter and library. Both run with your privileges. Check their
hashes against `png/gilt.json` and the manifest hash against `trusted_native`
in `gilt.json`. The example pins one build of libpng 1.6.59. For another
trusted build, follow the [PNG package instructions](../../packages/png/README.md)
to update both pins in your copy.

```sh
../target/debug/gilt runtime main.gilt --out build
```

Keep the published library beside `build/program`. Check `build/build.json`
for dependency identities, services and limits. This example uses runtime
checks in the Cargo compiler's native C backend. The installed self-hosted
compiler, direct backend, verification and task tracing are unsupported.

## Send

Use only a receiver you have permission to send to. With a local server
listening on port 1234, run one pass or twenty passes:

```sh
./build/program image.png 127.0.0.1 1234 0 0 1
./build/program image.png 127.0.0.1 1234 100 50 20
```

Supply the PNG path, numeric IPv4 or IPv6 address, port from 1 to 65535,
horizontal offset, vertical offset and pass count in that order. Use
unsigned decimal integers. Zero passes repeats until Ctrl+C or a failure.
Coordinates start at the top left and must fit unsigned 64-bit integers.

Keep the input file stable while the decoder reads it. Use a static,
noninterlaced PNG with at most 8 bits per sample, 32 MiB on disk, 16,384
pixels per dimension and 64 MiB of decoded RGBA. The decoder uses a
36 MiB arena. After decoding, the client creates a memory file for up to
64 MiB of commands and uses a 64 KiB buffer for appends. Long coordinates
and partial transparency take more space.

Fully transparent pixels produce no command. Opaque pixels use six RGB
digits. Partial transparency requires a server that accepts eight-digit
`RRGGBBAA` with straight alpha. The client checks the complete PNG and
seals the frame before connecting. It skips an empty frame.

The connection and each pass have separate ten-second deadlines. On a
failure the client exits with status 2 without reconnecting. Look on
stdout for the client diagnostic and stderr for the runtime error. A
failed write reports the bytes accepted locally in that pass. Even a
successful write cannot confirm that the server displayed the image.

## Replay on Linux

The client uses `store.memfd` and `sendfile` by default. If the kernel
rejects `sendfile` with `EINVAL`, `ENOSYS` or `EOPNOTSUPP`, the runtime
reads the remaining bytes through the 64 KiB buffer and sends them under
the same deadline. Failure to create or seal the file stops the client
before it connects.

### Loopback results

These are medians of nine trials per case on a Ryzen 5 3600XT running
Linux 7.3.8, GCC 16.2.1, libpng 1.6.59, Python 3.15.3 and Pillow 12.3.0.
The receiver ran on CPU 1 and the sender on CPU 2. The test rotated the
starting case each round. Rates use decimal GB.

| Image | Sender | Cold ms | Replay GB/s | CPU ms | Peak RSS MiB |
| --- | --- | ---: | ---: | ---: | ---: |
| Opaque | Python | 528.9 | 4.920 | 591.7 | 54.2 |
| Opaque | `memfd` with `sendfile` | 282.8 | 4.094 | 340.5 | 10.8 |
| Opaque | `store.create` | 275.9 | 4.094 | 431.8 | 47.4 |
| Opaque | Buffered fallback | 284.4 | 2.590 | 524.0 | 10.8 |
| Sparse | Python | 128.7 | 4.421 | 140.8 | 54.3 |
| Sparse | `memfd` with `sendfile` | 161.1 | 4.425 | 164.9 | 10.8 |
| Sparse | `store.create` | 159.8 | 4.202 | 170.7 | 13.2 |
| Sparse | Buffered fallback | 160.8 | 2.608 | 177.2 | 10.8 |

`sendfile` matched or exceeded both native alternatives on replay and
used less CPU. Python prepared the sparse image 32 ms faster. On the
opaque image both native stores replayed 17% slower than Python.

To isolate the cost of extra passes, repeat with `PASSES = 1` and
`ROUNDS = 5`. Subtracting the one-pass CPU medians from the table gives
roughly 47 ms for Python, 49 ms for native `sendfile`, 145 ms for
`store.create` and 222 ms for buffered replay of 19 more opaque frames.
`store.create` sends the bytes from user memory. The fallback also
reads the file into that memory at least 589 times per opaque pass
and 41 times per sparse pass. Both `sendfile` clients avoid that copy.

The opaque `sendfile` gap was 15% on a repeat. Swapping CPU assignments
reduced it to 9% but increased the sparse gap to 14%. Python polls for
writability before each transfer. The native runtime waits when the
socket would block. A separate nine-round test that waited before every
native `sendfile` call left gaps of 9% opaque and 4% sparse on the
original cores. These runs do not isolate a single cause or establish
a consistent benefit from extra polling. Loopback measures local TCP
delivery. Network capacity, server load and rendering remain untested.

### Repeat the loopback test

Use the `png-client` directory prepared above, Python with Pillow, GNU
time and `taskset`. Set `CLIENT` to the directory containing the original
Python client. Check the two source hashes before running the test.
Choose two CPU IDs on different physical cores for the receiver and
sender, respectively:

```sh
sha256sum "$CLIENT/send.py" "$CLIENT/encode.gilt"
python3 ../tests/pixelflut_throughput.py ../target/debug/gilt "$CLIENT" 1 2
```

```text
1d6c64dc34db0983019c045fdd617dddbab3e1a5c729d2236df85221873f0cde  send.py
51eeeabaee3f0aa96214c85dd378c28306c4e00ef4aca325d391f42da2fe7dc9  encode.gilt
```

The test generates two 1920 by 1080 PNGs at offset 100,50. The opaque
frame contains 38,580,000 command bytes. The sparse frame contains
2,670,451 bytes. One pixel in sixteen has alpha 127 and the rest have
alpha zero. Before timing, the receiver compares all 20 passes through
EOF with commands derived directly from the pixel formula. Each native
write must report the full frame size. The test requires all bytes to
use `sendfile` in the default build and zero in the other two builds.
It forces buffered replay with `-DGILT_DISABLE_SENDFILE`.

Each trial launches a fresh sender. Cold time runs through TCP accept,
including startup, decoding, encoding and connection setup. The file
cache stays warm. Replay measures 20 cached passes on one connection
from accept through the last byte received. Timed runs check length and
EOF. CPU is user plus system time for the whole run via `wait4`, including
`taskset`, GNU time and the Python encoder subprocess where applicable. GNU time
reports the largest individual sender process RSS. This excludes the
receiver and does not count unmapped memory file pages.
