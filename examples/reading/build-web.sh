set -eu
src=$(dirname "$0")
out=${1:?provide a new output directory}
(cd "$src" && sha256sum --check --quiet browser.sha256)
"${GILT:-gilt}" build "$src/policy.gilt" --baseline "$src/policy.contracts.json" \
    --view "$src/records.gilt" --target web --out "$out"
cp "$src/browser.mjs" "$out/"
