const assert = require('node:assert/strict');
const bytes = require('node:fs').readFileSync('out/program.wasm');
const raw = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;

function call(fn, type, value) {
    if (arguments.length !== 3 || fn.length !== 1) throw new RangeError('arity');
    const bits = Number(type.slice(1));
    const signed = type.startsWith('i');
    const limit = 1n << BigInt(signed ? bits - 1 : bits);
    if (!(bits === 64 ? typeof value === 'bigint' : Number.isInteger(value))
        || value < (signed ? -limit : 0n) || value >= limit) {
        throw new RangeError(type);
    }
    return fn(value);
}

for (const x of [0, 2147483647, 2147483648, 4294967295]) {
    assert.equal(call(raw.widen, 'u32', x), BigInt(x));
    assert.equal(raw.high(x), +(x >= 2147483648));
}
assert.equal(raw.maximum() >>> 0, 4294967295);
assert.equal(raw.widen(-1), 4294967295n);
assert.throws(() => call(raw.widen, 'u32'), RangeError);
assert.throws(() => call(raw.widen, 'u32', 1, 2), RangeError);
for (const x of [-1, 2 ** 32, 1.5, NaN, Infinity, 1n, '1', null]) {
    assert.throws(() => call(raw.widen, 'u32', x), RangeError);
}
assert.equal(raw.signed(-2147483648), -2147483648n);
for (let x = -128; x <= 127; ++x) {
    assert.equal(raw.byte(x), Math.trunc(x / 2) || 0);
    assert.deepEqual(raw.mixed(0, BigInt(x)), [0, BigInt(x)]);
}
assert.equal(raw.word(-32768), -2);
assert.equal(raw.narrow(127), 127);
assert.equal(raw.narrow(65535), -128);
for (const [fn, lo, hi] of [[raw.byte, -128, 127], [raw.word, -32768, 32767],
                            [raw.narrow, 0, 65535]]) {
    for (const x of [lo - 1, hi + 1]) assert.throws(() => fn(x), WebAssembly.RuntimeError);
}
assert.throws(() => raw.mixed(0, 255n), WebAssembly.RuntimeError);
assert.deepEqual(raw.mixed(1, -1n), [1, -1n]);
const min = -(1n << 63n);
for (const x of [min, min + 1n, -1n, 0n, -min - 1n]) {
    assert.equal(call(raw.reflect, 'i64', x), x === min ? min : -x);
}
for (const x of [0n, 9007199254740993n, 1n << 63n, (1n << 64n) - 1n]) {
    assert.equal(BigInt.asUintN(64, call(raw.unsigned, 'u64', x)), x);
}
for (const x of [min - 1n, -min, 0]) assert.throws(() => call(raw.reflect, 'i64', x), RangeError);
for (const x of [-1n, 1n << 64n, 0]) assert.throws(() => call(raw.unsigned, 'u64', x), RangeError);
