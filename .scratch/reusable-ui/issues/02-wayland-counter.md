# 02: Run a gilt counter on Wayland

**What to build:** A gilt counter draws its labeled button and count on the GPU using `wgpu-native` over Vulkan in a resizable Wayland window. Clicking the button increments the count.
**Blocked by:** 01: Native library integration for self-hosted gilt
**Status:** ready-for-agent
**Requirements:** REQ-headless, REQ-gpu, REQ-wayland, REQ-native-build

- [ ] Document the prebuilt `wgpu-native` dependency and Vulkan driver requirement. Build the counter from a clean checkout with the self-hosted compiler and no Rust toolchain.
- [ ] Record the selected Vulkan device name and type. Verify that the renderer submits widget draws to a hardware GPU and presents the updated frame after a click and a resize.
- [ ] With only a software Vulkan adapter available, verify that the counter reports hardware rendering is unavailable.
- [ ] In a Wayland session, verify that each click on the button increments the count once, the window redraws on resize, and it closes cleanly.
- [ ] Without a display or GPU, test the same layout, pointer activation, and update code. Verify that clicking outside the button leaves the count unchanged.
- [ ] Verify that the build and executable have no GTK dependency.
- [ ] Exercise failure when the Wayland display is unavailable.
