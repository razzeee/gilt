#!/bin/sh
set -eu
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
unset WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY
export VK_DRIVER_FILES=/nonexistent
for app in counter toggle; do
    cpp -P -I"examples/wayland/$app" - >"$out/updates.gilt" <<'EOF'
#include "update.gilt"
program {
    let first = appUpdate(0, 1);
    let unchanged = appUpdate(first, 0);
    let second = appUpdate(unchanged, 1);
    assert(first == 1 && unchanged == 1);
    print(second);
}
EOF
    "${GILT:-./stage/gilt-driver}" runtime "$out/updates.gilt" --backend c --out "$out/$app-updates"
    expected=2
    if [ "$app" = toggle ]; then expected=0; fi
    test "$("$out/$app-updates/program")" = "$expected"
done
examples/wayland/build.sh counter "$out" headless
button='[144 178 192 52 12083487 10][144 178 192 48 16767563 10]'
focused="[137 171 206 66 13212415 17][140 174 200 60 1379881 14]$button"
wide='[224 228 192 52 12083487 10][224 228 192 48 16767563 10]'
wideFocused="[217 221 206 66 13212415 17][220 224 200 60 1379881 14]$wide"
"$out/bin/program" 480 300 240 210 239 200 10 10 end >"$out/actual"
diff -u - "$out/actual" <<EOF
COUNTER 0 $button + ADD ONE
COUNTER 1 $button + ADD ONE
COUNTER 2 $button + ADD ONE
COUNTER 2 $button + ADD ONE
EOF
"$out/bin/program" 640 400 224 228 416 229 415 279 230 280 resize 480 300 240 210 end >"$out/actual"
diff -u - "$out/actual" <<EOF
COUNTER 0 $wide + ADD ONE
COUNTER 1 $wide + ADD ONE
COUNTER 1 $wide + ADD ONE
COUNTER 2 $wide + ADD ONE
COUNTER 2 $wide + ADD ONE
COUNTER 2 $button + ADD ONE
COUNTER 3 $button + ADD ONE
EOF
set --
for n in 1 2 3 4 5 6 7 8 9 10; do set -- "$@" 240 210; done
"$out/bin/program" 480 300 "$@" end >"$out/actual"
test "$(tail -1 "$out/actual")" = "COUNTER 10 $button + ADD ONE"
"$out/bin/program" 192 192 tab space end >"$out/actual"
small='[0 117 192 66 13212415 17][3 120 186 60 1379881 14][7 124 178 52 12083487 10][7 124 178 48 16767563 10]'
test "$(tail -1 "$out/actual")" = "COUNTER 1 $small + ADD ONE"
"$out/bin/program" 480 300 space tab resize 640 400 space enter blur enter end >"$out/actual"
diff -u - "$out/actual" <<EOF
COUNTER 0 $button + ADD ONE
COUNTER 0 $button + ADD ONE
COUNTER 0 $focused + ADD ONE
COUNTER 0 $wideFocused + ADD ONE
COUNTER 1 $wideFocused + ADD ONE
COUNTER 2 $wideFocused + ADD ONE
COUNTER 2 $wide + ADD ONE
COUNTER 2 $wide + ADD ONE
EOF
examples/wayland/build.sh toggle "$out/toggle" headless
"$out/toggle/bin/program" 480 300 240 210 10 10 240 210 enter tab space resize 640 400 enter 10 10 space end >"$out/actual"
diff -u - "$out/actual" <<EOF
TOGGLE OFF $button TURN ON
TOGGLE ON $button TURN OFF
TOGGLE ON $button TURN OFF
TOGGLE OFF $button TURN ON
TOGGLE OFF $button TURN ON
TOGGLE OFF $focused TURN ON
TOGGLE ON $focused TURN OFF
TOGGLE ON $wideFocused TURN OFF
TOGGLE OFF $wideFocused TURN ON
TOGGLE OFF $wide TURN ON
TOGGLE OFF $wide TURN ON
EOF
