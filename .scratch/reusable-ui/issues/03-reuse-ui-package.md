# 03: Use the same UI package in a second app

**What to build:** A toggle app supplies its own state and update function to the counter's UI package. Both apps support visible keyboard focus and keyboard activation.
**Blocked by:** 02: Run a gilt counter on Wayland
**Status:** ready-for-agent
**Requirements:** REQ-package, REQ-headless, REQ-gpu, REQ-wayland, REQ-native-build

- [ ] Build both examples with the documented self-hosted command and no Rust toolchain. Neither example calls the native adapter directly.
- [ ] Verify that both apps use the same `wgpu-native` renderer on a hardware Vulkan device, including when drawing keyboard focus.
- [ ] Run headless checks for pointer activation, keyboard focus and activation, and a missed click. Test the same update functions the examples use on Wayland.
- [ ] Run both examples on Wayland. Verify that resize preserves layout, the focused button is visible, each activation applies one update, and the window closes cleanly.
