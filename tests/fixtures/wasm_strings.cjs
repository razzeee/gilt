const assert = require('node:assert/strict');
const bytes = require('node:fs').readFileSync('out/program.wasm');
const p = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
const memory = new Uint8Array(p.memory.buffer);
const encode = s => new TextEncoder().encode(s);
const read = ([ptr, len]) => memory.slice(ptr, ptr + len);
const text = encode('e\u0301\0😀');
memory.set(text, 7);
const saved = p.label(7, text.length);
memory.fill(0, 0, 65536);
assert.deepEqual(read(saved), text);
const trap = fn => {
    assert.throws(fn, WebAssembly.RuntimeError);
    assert.deepEqual(read(saved), text);
};
for (const [ptr, len] of [[memory.length, 1], [memory.length + 1, 0],
                         [-1, 2], [1, -1], [1048575, 2], [0, 1048577]]) {
    trap(() => p.label(ptr, len));
}
for (const bad of [[0x80], [0xc0, 0x80], [0xc1, 0xbf], [0xc2],
                   [0xe0, 0x9f, 0xbf], [0xed, 0xa0, 0x80], [0xf0, 0x8f, 0xbf, 0xbf],
                   [0xf4, 0x90, 0x80, 0x80], [0xf5, 0x80, 0x80, 0x80],
                   [0xf0, 0x9f, 0x98], [0x61, 0xe2, 0x82, 0x41], [0xff]]) {
    memory.set(bad);
    trap(() => p.label(0, bad.length));
}
for (const s of ['', '\0', '😀', '\u007f\u0080\u07ff\u0800\ud7ff\ue000\uffff\u{10000}\u{10ffff}']) {
    const bytes = encode(s);
    const start = 1048576 - bytes.length;
    memory.set(bytes, start);
    assert.equal(p.scalars(start, bytes.length), BigInt([...s].length));
    assert.equal(p.size(start, bytes.length), BigInt(bytes.length));
    const last = p.last(start, bytes.length);
    assert.deepEqual(read(last), encode([...s].at(-1) ?? ''));
    p.gilt_release(last[0]);
    const empty = p.terminal(start, bytes.length);
    assert.deepEqual(read(empty), encode(''));
    p.gilt_release(empty[0]);
    const result = p.label(start, bytes.length);
    assert.deepEqual(read(result), bytes);
    p.gilt_release(result[0]);
}
const live = Array.from({length: 7}, () => p.greeting());
trap(() => p.label(0, 0));
trap(() => p.gilt_release(saved[0] + 1));
trap(() => p.gilt_release(0));
for (const result of live.reverse()) {
    assert.deepEqual(read(result), encode('λ😀'));
    p.gilt_release(result[0]);
}
for (let i = 0; i < 128; i++) {
    const next = p.greeting();
    assert.deepEqual(read(next), encode('λ😀'));
    p.gilt_release(next[0]);
}
assert.deepEqual(read(saved), text);
p.gilt_release(saved[0]);
assert.throws(() => p.gilt_release(saved[0]), WebAssembly.RuntimeError);
