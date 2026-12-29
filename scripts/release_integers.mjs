import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";

const byteOnly = process.argv[2] === "--byte";
const subset = process.argv[2] === "--subset";
const checked = [];
const module = await import(pathToFileURL(process.argv[byteOnly || subset ? 3 : 2]));
for (const width of byteOnly ? [8] : [8, 16, 32, 64]) {
  for (const signed of byteOnly ? [false] : [false, true]) {
    if (subset && (signed || width === 32)) continue;
    const name = byteOnly ? "identity" : `id_${signed ? "i" : "u"}${width}`;
    const identity = module[name];
    const limit = 1n << BigInt(signed ? width - 1 : width);
    const min = signed ? -limit : 0n;
    const max = limit - 1n;
    const value = width === 64 ? BigInt : Number;
    const wrongType = width === 64 ? Number : BigInt;
    const inputs = width === 8
      ? Array.from({ length: 256 }, (_, i) => min + BigInt(i))
      : [min, min + 1n, 0n, 1n, max - 1n, max];
    for (const x of inputs) {
      const result = identity(value(x));
      assert.equal(result, value(x), `${name}(${x})`);
      if (byteOnly) console.log(result);
    }
    for (const x of [wrongType(1), value(min - 1n), value(max + 1n), 0.5, "1"]) {
      assert.throws(() => identity(x), `${name} accepted ${typeof x} ${x}`);
    }
    checked.push(name);
  }
}
if (process.argv.at(-1) === "--report") console.log(checked.join(" "));
