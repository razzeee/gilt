# Encode Pixelflut commands

`pixelflut.frame.encode` takes blocks of straight RGBA8 pixels in row order.
It writes commands into a caller-owned `std.v1.store`. The package needs
neither an image decoder nor a network connection.

Use the Cargo compiler's Linux native C runtime. The installed compiler,
direct backend, verified builds and task tracing do not support local
runtime packages.

## Try one pixel

Create a sibling directory beside `pixelflut`. Save this as `gilt.json`
in that directory:

```json
{
  "edition": 1,
  "sources": ["src"],
  "verify": {"contracts": "contracts.json", "proof": "required"},
  "dependencies": [{"name": "pixelflut", "path": "../pixelflut"}]
}
```

Save this as `src/main.gilt`:

```gilt
program {
    import pixelflut.frame.encode;
    import std.v1.store;
    import std.v1.stream;
    let frame = store.create(54);
    assert(frame.ok);
    bytes rgba[4];
    rgba[0] = 18;
    rgba[1] = 171;
    rgba[2] = 3;
    rgba[3] = 254;
    let size = 4;
    let width = 1;
    let height = 1;
    let left = 9;
    let top = 99;
    let pixels = 0;
    let last = 1;
    let ok = 0;
    let written = 0;
    encode(frame, rgba, size, width, height, left, top, pixels, last, ok, written);
    assert(ok);
    let sent = stream.write(frame, 0, written);
    assert(sent.ok);
    let done = store.release(frame);
    assert(done.ok);
}
```

Run these commands beside the consumer's manifest:

```sh
gilt runtime src/main.gilt --out build
./build/program
```

Expect `PX 9 99 12ab03fe` followed by a newline. Alpha zero skips a pixel.
Alpha 255 produces six RGB digits. Other values append two alpha digits.
Inspect `build/build.json` for the package hash and interface under
`dependency_graph`, the required services and the I/O limits.

## Encode several blocks

Start with a fresh store and `pixels = 0`. Keep the same store, dimensions,
offsets and pixel counter throughout the frame. Give each parameter a
distinct variable. The width and height must be positive. The pixel count
and largest coordinates must fit unsigned 64-bit integers.

Pass the first `size` bytes of the fixed `rgba` array on each call.
Split only between pixels, including within a row. The encoder advances
`pixels` for every pixel, including transparent ones. Set `last = 0` until
the input is complete. After validating the end of input, set `last = 1`
on the final block or pass a final empty block.

Check `ok` after each call. On failure the encoder releases the store.
Discard the counter and stop. A successful final call seals the store
only if the pixel count matches the rectangle. `written` is zero until
then. A fully transparent frame seals with zero bytes. Release the store
after use or if you stop before the final call.

Allow up to 54 bytes per visible pixel for two 20-digit coordinates and
eight color digits. A smaller capacity works if the actual commands fit.
