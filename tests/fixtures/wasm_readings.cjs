const assert = require("node:assert/strict");
const bytes = require("node:fs").readFileSync("out/program.wasm");
const p = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;

const cases = [
    [32, 2 ** 24, 2 ** -149, 0x4b800000, 0x3eaaaaab, 0x80000000],
    [64, 2 ** 53, 2 ** -1074, 0x4340000000000000n, 0x3fd5555555555555n, 0x8000000000000000n],
];
for (const [width, threshold, smallest, halfway, third, negativeZero] of cases) {
    const bits = width === 32
        ? x => new Uint32Array(new Float32Array([x]).buffer)[0]
        : x => new BigUint64Array(new Float64Array([x]).buffer)[0];
    const crosses = p[`crosses${width}`];
    assert.equal(crosses(threshold - 1), 0);
    assert.equal(crosses(threshold), 0);
    assert.equal(crosses(threshold + 2), 1);
    for (const x of [Infinity, -Infinity, NaN]) assert.equal(crosses(x), 0);

    const ratio = p[`ratio${width}`];
    const negate = p[`negate${width}`];
    assert.equal(bits(p[`increment${width}`](threshold)), halfway);
    assert.equal(bits(ratio(1, 3)), third);
    assert.equal(bits(ratio(2 * smallest, 2)), width === 32 ? 1 : 1n);
    assert.equal(bits(negate(0)), negativeZero);
    assert.equal(bits(negate(-0)), bits(0));
    assert.equal(ratio(1, 0), Infinity);
    assert.equal(ratio(1, -0), -Infinity);
    assert.ok(Number.isNaN(ratio(0, 0)));
    const epsilon = 2 / threshold;
    assert.equal(bits(p[`residual${width}`](1 + epsilon, 1 - epsilon)), bits(0));
    for (const x of [0, -0, smallest, threshold, Infinity, -Infinity, NaN]) {
        assert.equal(p[`infinite${width}`](x), +(Math.abs(x) === Infinity));
        assert.equal(p[`missing${width}`](x), +Number.isNaN(x));
    }
}
assert.equal(p.increment64(16777216), 16777217);
