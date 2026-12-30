#!/bin/sh
set -eu
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
examples/wayland/build.sh counter "$out"
ldd "$out/bin/program" >"$out/dependencies"
grep -F libwgpu_native.so "$out/dependencies"
if grep -iE 'gtk|not found' "$out/dependencies"; then exit 1; fi
unset WAYLAND_SOCKET
if WAYLAND_DISPLAY="$out/missing" "$out/bin/program" 2>"$out/error"; then exit 1; fi
grep -F 'Wayland display unavailable' "$out/error"
if VK_DRIVER_FILES="${LAVAPIPE:?Set LAVAPIPE to the software Vulkan ICD JSON}" \
    "$out/bin/program" 2>"$out/error"; then exit 1; fi
grep -F 'hardware rendering unavailable' "$out/error"
