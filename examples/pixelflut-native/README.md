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
36 MiB arena. After decoding, the client allocates a separate 64 MiB
command buffer. Long coordinates and partial transparency take more space.

Fully transparent pixels produce no command. Opaque pixels use six RGB
digits. Partial transparency requires a server that accepts eight-digit
`RRGGBBAA` with straight alpha. The client checks the complete PNG and
seals the frame before connecting. It skips an empty frame.

The connection and each pass have separate ten-second deadlines. On a
failure the client exits with status 2 without reconnecting. Look on
stdout for the client diagnostic and stderr for the runtime error. A
failed write reports the bytes accepted locally in that pass. Even a
successful write cannot confirm that the server displayed the image.
