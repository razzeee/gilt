# Run the Wayland counter

On Linux x86-64, build the standalone compiler at the checkout root and
run the counter tests. You need Python 3, Z3, GCC with `cpp`, and the
standard GNU command-line tools. The tests need no display or GPU.

```sh
scripts/dev build ./stage
examples/wayland/test.sh
```

For the window, install `pkg-config`, `wayland-scanner`, the Wayland
client and cursor development files, and `wayland-protocols` with the
stable xdg-shell XML. Use a Wayland session with a Vulkan loader and a
hardware Vulkan driver that supports Wayland presentation. The build
uses the prebuilt
[wgpu-native v29.0.1.1 release](https://github.com/gfx-rs/wgpu-native/releases/download/v29.0.1.1/wgpu-linux-x86_64-release.zip).
It needs no Cargo, rustc or GTK.

```sh
echo '95a4d90c071005a98d03eab348beaa6b07e16eb00d1dcdb9f8348f75eb97ec5a  wgpu-linux-x86_64-release.zip' | sha256sum -c -
unzip wgpu-linux-x86_64-release.zip -d wgpu
export WGPU="$PWD/wgpu"
examples/wayland/build.sh counter counter-out
GILT_UI_TRACE=1 ./counter-out/bin/program
```

Use a new output directory. Keep it and `wgpu` in place. The script
builds `libui.so`, combines the gilt files into `source.gilt` with
`cpp`, and runs this command:

```sh
./stage/gilt-driver runtime counter-out/source.gilt --backend c \
  --library "$PWD/counter-out/libui.so" --out counter-out/bin
```

The window starts at 0. Click **+ ADD ONE** twice. The count should
read 2. Click the background and resize the window. The count should
stay at 2 and the button should stay centered. Close the window through
the compositor. The program prints the Vulkan device name and type on
stderr. `GILT_UI_TRACE` adds the rectangle count and frame size after
each successful GPU submission and presentation.

To check both startup failures, install Mesa's Lavapipe software driver.
Set `LAVAPIPE` to its Vulkan ICD file and run this in the Wayland session:

```sh
LAVAPIPE=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json examples/wayland/test-native.sh
```

The test checks the executable's dependencies with `ldd`. It then
requires a nonzero exit and a diagnostic for a missing Wayland display
and for software-only Vulkan.

## How the counter handles a click

The standalone runtime compiles one `program`. The shared loop in
`ui/window.gilt` includes the app's `initial.gilt` once, runs
`update.gilt` on pointer presses and reads `view.gilt` for each frame.
The app supplies the count, the increment message and the ASCII glyphs.
The loop maps a press inside the button to that message. The native
adapter passes coordinates to gilt and submits the scene as instanced
rectangles to a Vulkan render pass.

The headless build reads the window size and pointer coordinates from
arguments. It prints the same glyphs and button bounds that the native
build draws. For example:

```sh
examples/wayland/build.sh counter replay-out headless
./replay-out/bin/program 480 300 240 210 10 10 resize 640 400 end
```

The first click changes the count to 1. The miss leaves it at 1.
The resize moves the button's top left corner to `224 228`.
