#!/bin/sh
set -eu
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
unset WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY
export VK_DRIVER_FILES=/nonexistent
examples/wayland/build.sh counter "$out" headless
"$out/bin/program" 480 300 240 210 239 200 10 10 end >"$out/actual"
diff -u - "$out/actual" <<'EOF'
COUNTER 0 + ADD ONE 144 178 192 52
COUNTER 1 + ADD ONE 144 178 192 52
COUNTER 2 + ADD ONE 144 178 192 52
COUNTER 2 + ADD ONE 144 178 192 52
EOF
"$out/bin/program" 640 400 224 228 416 229 415 279 230 280 resize 480 300 240 210 end >"$out/actual"
diff -u - "$out/actual" <<'EOF'
COUNTER 0 + ADD ONE 224 228 192 52
COUNTER 1 + ADD ONE 224 228 192 52
COUNTER 1 + ADD ONE 224 228 192 52
COUNTER 2 + ADD ONE 224 228 192 52
COUNTER 2 + ADD ONE 224 228 192 52
COUNTER 2 + ADD ONE 144 178 192 52
COUNTER 3 + ADD ONE 144 178 192 52
EOF
set --
for n in 1 2 3 4 5 6 7 8 9 10; do set -- "$@" 240 210; done
"$out/bin/program" 480 300 "$@" end >"$out/actual"
test "$(tail -1 "$out/actual")" = 'COUNTER 10 + ADD ONE 144 178 192 52'
