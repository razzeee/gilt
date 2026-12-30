#!/bin/sh
set -eu
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
unset WAYLAND_SOCKET
for app in counter toggle; do
    examples/wayland/build.sh "$app" "$out/$app"
    program="$out/$app/bin/program"
    ldd "$program" >"$out/dependencies"
    grep -F libwgpu_native.so "$out/dependencies"
    if grep -iE 'gtk|not found' "$out/dependencies"; then exit 1; fi
    if WAYLAND_DISPLAY="$out/missing" "$program" 2>"$out/error"; then exit 1; fi
    grep -F 'Wayland display unavailable' "$out/error"
    if VK_DRIVER_FILES="${LAVAPIPE:?Set LAVAPIPE to the software Vulkan ICD JSON}" \
        "$program" 2>"$out/error"; then exit 1; fi
    grep -F 'hardware rendering unavailable' "$out/error"
done
