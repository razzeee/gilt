set -eu
src=$(dirname "$0")
out=${1:?provide a new output directory}
(cd "$src" && sha256sum --check --quiet host.sha256)
mkdir -- "$out"
"${GILT:-gilt}" build "$src/policy.gilt" --baseline "$src/policy.contracts.json" \
    --view "$src/records.gilt" --backend c --emit sharedlib --out "$out/policy"
"${GILT:-gilt}" runtime "$src/io.gilt" --out "$out/io"
gcc -std=c11 -Wall -Werror -fPIC -shared "$src/adapter.c" -I"$out/policy" \
    -L"$out/policy" -lprogram -Wl,-rpath,'$ORIGIN/policy' -o "$out/adapter.so"
cp "$src/run.py" "$out/"
