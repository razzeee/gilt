# Run the Wayland counter and toggle

On Linux x86-64, build the standalone compiler at the checkout root and
run both apps' tests. You need Python 3, Z3, GCC with `cpp`, and the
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
examples/wayland/build.sh toggle toggle-out
GILT_UI_TRACE=1 ./counter-out/bin/program
GILT_UI_TRACE=1 ./toggle-out/bin/program
```

Use a new output directory. Keep it and `wgpu` in place. The script
builds `libui.so`, combines the gilt files into `source.gilt` with
`cpp`, and runs this command:

```sh
./stage/gilt-driver runtime counter-out/source.gilt --backend c \
  --library "$PWD/counter-out/libui.so" --out counter-out/bin
```

The counter starts at 0. Click **+ ADD ONE** twice to reach 2.
Press Tab to focus the button. Resize the window and check that the
lavender outline stays around the centered button. Space should change
the count to 3 and Enter to 4. Click the background to clear focus.
Space should now leave the count at 4. Close the window through the
compositor to start the toggle.

The toggle starts at **OFF**. Click **TURN ON**, then **TURN OFF**.
Press Tab, Space and Enter to repeat the same round trip. Both apps use
physical Linux key codes for these keys, including keypad Enter.

Each program prints the Vulkan device name and type on
stderr. `GILT_UI_TRACE` adds the rectangle count and frame size after
each successful GPU submission and presentation.

To check both startup failures, install Mesa's Lavapipe software driver.
Set `LAVAPIPE` to its Vulkan ICD file and run this in the Wayland session:

```sh
LAVAPIPE=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json examples/wayland/test-native.sh
```

The test checks each executable's dependencies with `ldd`. It then
requires a nonzero exit and a diagnostic for a missing Wayland display
and for software-only Vulkan.

## How the apps share the button

The standalone runtime compiles one `program`. The shared loop in
`ui/window.gilt` includes three files from the selected app directory:

* `initial.gilt` defines `appInitial()` and declares the title and label.
* `view.gilt` defines `appView(state)`. It sets `action` to the button's
  message and fills the `display` and `label` arrays. The view sets
  `titleLength`, `displayLength` and `labelLength` in ASCII characters.
* `update.gilt` defines the button message and `appUpdate(state, message)`.
  The counter returns the next count. The toggle returns the opposite
  state. Both leave the state unchanged for other messages.

These are function-like `cpp` macros. The tests call each update in a
separate gilt program without the window loop.

The loop activates the button on a left press inside its bounds or
on Space or Enter while focused. A pointer press or loss of keyboard
focus clears the outline. The native adapter passes events to gilt
and submits the scene as instanced rectangles to a Vulkan render pass.

The headless build reads the window size, pointer coordinates and
keyboard events from arguments. It prints the glyphs and each rectangle
in draw order as `[x y width height rgb radius]`. When the button has
focus, the outline and gap precede the button base and face.

```sh
examples/wayland/build.sh counter replay-out headless
./replay-out/bin/program 480 300 240 210 10 10 tab resize 640 400 space enter blur end
```

The first click changes the count to 1. The miss leaves it at 1.
The resize moves the button's top left corner to `224 228`.
Space and Enter raise the count to 3. `blur` simulates the window
losing keyboard focus.
