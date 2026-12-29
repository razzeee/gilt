import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';

async function load(dir) {
    const js = await import(`./${dir}/program.mjs`);
    const bytes = readFileSync(`${dir}/program.wasm`);
    const {instance: {exports: wasm}} = await WebAssembly.instantiate(bytes);
    return {js, wasm};
}

function exchange({js, wasm}, [tag, value]) {
    const pair = js.exchange([tag, value]);
    assert.equal(js.agrees([tag, value], pair), true);
    const raw = wasm.exchange(tag, value);
    assert.equal(wasm.agrees(tag, value, ...raw), 1);
    assert.equal(raw.length, 2);
    const [kind, bits] = raw;
    return [pair, [kind, kind === 1 ? BigInt.asUintN(64, bits) : bits]];
}

const good = await load('good');
const {js, wasm} = good;

for (const [tag, value] of [
    [0, -9223372036854775808n], [0, -9007199254740993n], [0, -1n],
    [0, 7n], [0, 9223372036854775807n], [1, 7n],
    [1, 9007199254740993n], [1, 18446744073709551615n],
]) {
    const expected = [tag, value];
    for (const actual of exchange(good, expected)) assert.deepEqual(actual, expected);
}

for (const [dir, expected, faulty] of [
    ['truncated', [1, 9007199254740993n], [1, 1n]],
    ['swapped', [1, 7n], [0, 7n]],
]) {
    const modules = await load(dir);
    for (const actual of exchange(modules, expected)) {
        assert.deepEqual(actual, faulty);
        assert.notDeepEqual(actual, expected);
    }
    assert.equal(modules.js.agrees(expected, expected), false);
    assert.equal(modules.wasm.agrees(...expected, ...expected), 0);
}

for (const pair of [[0, 9223372036854775808n], [1, -1n], [1, 18446744073709551616n]]) {
    assert.throws(() => js.exchange(pair), TypeError);
}
for (const pair of [[0, -32768], [0, 32767], [1, 18446744073709551615n]]) {
    assert.deepEqual(js.mixed([...pair]), pair);
    const [tag, value] = pair;
    const bits = BigInt.asIntN(64, BigInt(value));
    assert.deepEqual(wasm.mixed(tag, bits), [tag, bits]);
}
for (const pair of [[0, 0n], [1, -2147483648], [1, 2147483647]]) {
    assert.deepEqual(js.optional([...pair]), pair);
    const [tag, value] = pair;
    assert.deepEqual(wasm.optional(tag, Number(value)), [tag, Number(value)]);
}
for (const pair of [[0, 32768], [0, -32769], [0, 1n], [1, 1], [1, -1n], [2, 0n]]) {
    assert.throws(() => js.mixed(pair), TypeError);
}
for (const pair of [[0, 32768n], [0, -32769n], [2, 0n]]) {
    assert.throws(() => wasm.mixed(...pair), WebAssembly.RuntimeError);
}
assert.throws(() => js.optional([0, 1n]), TypeError);
assert.throws(() => wasm.optional(0, 1), WebAssembly.RuntimeError);
