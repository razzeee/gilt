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
| Opaque | Python with gilt encoder | 527.8 | 4.888 | 589.9 | 54.2 |
| Opaque | `memfd` with `sendfile` | 283.5 | 4.482 | 340.2 | 10.8 |
| Opaque | `store.create` | 277.1 | 4.072 | 431.9 | 47.5 |
| Opaque | Buffered fallback | 281.7 | 2.626 | 523.3 | 10.8 |
| Sparse | Python with gilt encoder | 127.7 | 4.982 | 139.9 | 54.3 |
| Sparse | `memfd` with `sendfile` | 161.9 | 4.125 | 166.1 | 10.8 |
| Sparse | `store.create` | 163.1 | 4.149 | 174.2 | 13.2 |
| Sparse | Buffered fallback | 160.2 | 2.623 | 177.0 | 10.8 |

`sendfile` used the least CPU of the native variants on both images.
It replayed the opaque frame 10% faster than `store.create`. Their sparse
rates differed by less than 1%. Compared with the Python client, native
`sendfile` replay was 8% slower for opaque frames and 17% slower for
sparse frames.

To estimate the cost of extra passes, repeat with `PASSES = 1` and
`ROUNDS = 5`. Subtracting the one-pass CPU medians from the table gives
roughly 48 ms for Python, 49 ms for native `sendfile`, 143 ms for
`store.create` and 223 ms for buffered replay of 19 more opaque frames.
`store.create` sends the bytes from user memory. The fallback also
reads the file into that memory at least 589 times per opaque pass
and 41 times per sparse pass. Both `sendfile` clients avoid that copy.

Two five-round repeats used 20 passes. With the CPU assignments swapped,
native `sendfile` trailed Python by 17% on opaque frames and 9% on sparse
frames. Back on the original cores, native `sendfile` led by 19% on
opaque frames and the sparse rates differed by less than 1%. The gap
varies even on the same cores. These runs do not isolate a single cause.
Loopback measures local TCP delivery. Network capacity, server load and
rendering remain untested.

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
from accept through the last byte received. The sender can queue bytes
before accept returns, so this boundary can overstate replay rates.
Timed runs check length and EOF. CPU is user plus system time for the
whole run via `wait4`, including `taskset`, GNU time and the Python
client's gilt encoder subprocess where applicable. GNU time reports the
largest individual sender process RSS. This excludes the receiver and
unmapped memory file pages. It cannot establish total memory use across
processes.
