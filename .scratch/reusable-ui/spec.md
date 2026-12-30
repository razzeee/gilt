# Reusable native UI for gilt

Status: Draft

Build a small UI package that gilt programs can share. Like Blood, gilt
would own its widgets and talk to the Linux window system without GTK.
The first counter draws its widgets on the GPU with `wgpu-native` over
Vulkan and presents frames to a Wayland surface.

- [REQ-package] Two independent gilt programs, a counter and a toggle, use the same package and supply their own state and update functions.
- [REQ-headless] Layout, focus, and activation tests run without a display or GPU. Live and simulated input use the same code.
- [REQ-gpu] Both examples use the shared `wgpu-native` renderer to draw widgets on a hardware Vulkan adapter. If only software rendering is available, report that hardware rendering is unavailable.
- [REQ-wayland] Each example opens a resizable Wayland window, draws a visible button label, accepts pointer and keyboard activation, and closes cleanly. The build and executable do not depend on GTK.
- [REQ-native-call] The self-hosted compiler's C backend lets a gilt program declare and call an external C function and link a prebuilt native library. A small gilt program reads the version from `wgpu-native` without a window or GPU.
- [REQ-native-build] Documented self-hosted gilt commands build the probe and examples without Cargo or rustc using a prebuilt `wgpu-native` library. The native adapter manages Wayland surfaces and GPU resources. Applications do not call C, Wayland, or `wgpu-native` directly.

The application supplies an initial state, a view, and an update function.
The package maps input to application messages. It uses the same scene for
headless tests and native rendering. First verify native linking with a
version probe. Then run the counter on Wayland. The toggle demonstrates
reuse and adds keyboard support to both apps.

The first release targets one Linux window per process. X11,
screen reader integration, and text input are outside this milestone.
Keyboard activation is required but does not establish screen reader support.
