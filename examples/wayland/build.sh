#!/bin/sh
set -eu
root=$(dirname "$0")
app=$root/$1
mkdir -p "$2"
out=$(realpath "$2")
case ${3:-native} in
    headless)
        cpp -P -DHEADLESS -I"$app" "$root/ui/window.gilt" >"$out/source.gilt"
        set --
        ;;
    native)
        wgpu=$(realpath "${WGPU:?Set WGPU to the unpacked wgpu-native release}")
        xml=$(pkg-config --define-prefix --variable=pkgdatadir wayland-protocols)/stable/xdg-shell/xdg-shell.xml
        wayland-scanner client-header "$xml" "$out/xdg-shell.h"
        wayland-scanner private-code "$xml" "$out/xdg-shell.c"
        flags=$(pkg-config --cflags --libs wayland-client wayland-cursor)
        "${CC:-gcc}" -std=c11 -O2 -Wall -Wextra -Wno-unused-parameter -fPIC -shared \
            -I"$out" -I"$wgpu/include" "$out/xdg-shell.c" "$root/ui/wayland.c" "$root/ui/gpu.c" \
            -L"$wgpu/lib" -Wl,-rpath,"$wgpu/lib" -Wl,-z,defs -lwgpu_native $flags -o "$out/libui.so"
        cpp -P -I"$app" "$root/ui/window.gilt" >"$out/source.gilt"
        set -- --library "$out/libui.so"
        ;;
    *) exit 2 ;;
esac
"${GILT:-./stage/gilt-driver}" runtime "$out/source.gilt" --backend c "$@" --out "$out/bin"
