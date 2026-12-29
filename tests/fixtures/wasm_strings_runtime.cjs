const assert = require('node:assert/strict');
const bytes = require('node:fs').readFileSync('out/program.wasm');
const p = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
const memory = new Uint8Array(p.memory.buffer);
const input = new TextEncoder().encode('😀e\u0301\0é');
memory.set(input);
assert.equal(p.carrier(-128, 0, input.length, -1n), -1n);
assert.equal(p.carrier(127, 0, input.length, -1n), 5n);
assert.throws(() => p.carrier(128, 0, input.length, -1n), WebAssembly.RuntimeError);
assert.throws(() => p.carrier(-1, 0, 1, -1n), WebAssembly.RuntimeError);
assert.equal(p.same(4, 3, 8, 2), 0);
assert.equal(p.same(4, 3, 4, 3), 1);
assert.equal(p.same(5, 2, 8, 2), 0);
assert.throws(() => p.same(4, 3, 4, 2), WebAssembly.RuntimeError);
const [ptr, len] = p.cut(0, input.length, 1n, 3n);
for (const [start, count] of [[5n, 1n], [6n, 0n], [-1n, 1n], [1n, -1n]]) {
    assert.throws(() => p.cut(0, input.length, start, count), WebAssembly.RuntimeError);
}
memory.fill(65, 0, 1048576);
for (let i = 0; i < 16; i++) {
    assert.throws(() => p.copy(0, 524286, 5n), WebAssembly.RuntimeError);
    const copy = p.copy(0, 524286, 4n);
    assert.deepEqual(memory.slice(copy[0], copy[0] + copy[1]), Uint8Array.of(65, 65, 65, 65));
    p.gilt_release(copy[0]);
}
assert.throws(() => p.join(0, 1048576, 0, 1), WebAssembly.RuntimeError);
const full = p.join(0, 524288, 0, 524288);
assert.equal(full[1], 1048576);
assert.equal(memory[full[0] + full[1] - 1], 65);
p.gilt_release(full[0]);
assert.deepEqual(memory.slice(ptr, ptr + len), new TextEncoder().encode('e\u0301\0'));
p.gilt_release(ptr);
