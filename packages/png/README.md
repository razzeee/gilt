# Decode a static PNG

Use the Cargo compiler's Linux C runtime with GCC, `readelf`, libpng 1.6
and its development headers. The adapter runs with the program's privileges.
Review the C source and library before trusting them. The installed compiler,
verified execution, task tracing and the direct backend do not support this
package.

## Prepare a local copy

Run these commands from the repository root. The library stays outside the
repository.

```sh
mkdir png-demo
cp -r packages/png png-demo/png
cd png-demo
cp "$(gcc -print-file-name=libpng16.so.16)" png/
sha256sum png/adapter.c png/libpng16.so.16
```

Compare both hashes with `png/gilt.json`. The library pin identifies one
build of libpng 1.6.59. For another trusted build, review its provenance
and change `library_sha256` in the local copy. Check `sha256sum png/gilt.json`
and use that digest in the application's `trusted_native` entry. Keep the
pins fixed during builds.

Save this application manifest as `gilt.json`:

```json
{
  "edition": 1,
  "sources": ["main.gilt"],
  "dependencies": [{"name": "png", "path": "png"}],
  "trusted_native": {
    "png": "b9e58d7f0e560b2f2252572d534a2dca69dfe6bdf0f7596d928d19ac6027beba"
  }
}
```

Save this as `main.gilt`:

```gilt
program {
    import png.image.decode;
    import png.image.block;
    import std.v1.stream;
    budget(67108864);
    buffer pixels[67108864,67108864] {
        let width = 0;
        let height = 0;
        let status = 0;
        decode(pixels,width,height,status);
        assert(status == 0);
        bytes rgba[65536];
        let pos = 0;
        let size = 0;
        while pos < width * height * 4 {
            block(pixels,width,height,pos,rgba,size);
            assert(size > 0);
            let part = stream.write(rgba,0,size);
            assert(part.ok);
            pos = pos + size;
        }
    } else { assert(0); }
}
```

```sh
gilt runtime main.gilt --out build
./build/program image.png > image.rgba
```

The output contains four bytes per pixel in red, green, blue, alpha order,
starting at the top left. The decoder preserves straight color samples,
including RGB under zero alpha. It expands packed grayscale and palette
entries and applies `tRNS` transparency. It performs no gamma correction.
Keep the copied library beside `build/program`. Check the package identity
and limits in `build/build.json` before using it with `--review`.

## Use the decoded pixels

`decode` reads the regular file named by argument 1. Keep the file stable:
`file.read_at` reopens it for each 64 KiB read. Decode before creating a
store or connecting to a server. The decoder needs two free handles during
file reads. It releases its native arena before returning.

The encoded limit is 32 MiB. The 36 MiB arena holds the input, decoder
state and libpng allocations. Each dimension can reach 16,384 pixels.
The decoded image must fit both 64 MiB and the caller's `pixels` length.
The caller can use a smaller buffer and program budget.

Check `status` before reading the buffer:

| Status | Meaning |
| --- | --- |
| 0 | All rows, checksums and the end marker passed. |
| 1 | Invalid data, a libpng warning, truncation or bytes after IEND. |
| 2 | Interlacing, 16-bit samples or an animation control chunk. |
| 3 | Input, dimensions, decoded size, allocation or I/O budget exceeded. |
| 6 | File or host failure. |

On failure both dimensions are zero. Discard the buffer because it can
contain partial rows. On success pass the returned dimensions and a byte
offset starting at zero to `block`. Use a fixed `bytes rgba[65536]`.
Each call fills the first `size` bytes with complete pixels and can split
a row. Advance by `size` until the offset reaches `width * height * 4`.
For Pixelflut, pass each block to `pixelflut.frame.encode` and set `last`
on the final block. Connect only after the encoder seals a nonempty frame.
