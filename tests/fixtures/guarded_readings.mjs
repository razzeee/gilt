import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import * as js from './program.mjs';

const wasm = new WebAssembly.Instance(new WebAssembly.Module(readFileSync('program.wasm'))).exports;
const view = new DataView(new ArrayBuffer(8));
for (const [bits, expected] of [
    ['bf800000', null], ['bf7fffff', 0], ['80000000', 0],
    ['437fffff', 255], ['43800000', null],
    ['7f800000', null], ['ff800000', null], ['7fc00001', null],
    ['c060200000000000', null], ['c0601fffffffffff', -128],
    ['bffc000000000000', -1], ['8000000000000000', 0],
    ['405fffffffffffff', 127], ['4060000000000000', null],
    ['7ff0000000000000', null], ['fff0000000000000', null], ['7ff8000000000001', null]
]) {
    const single = bits.length === 8;
    const type = single ? 'f32' : 'f64';
    const wire = JSON.stringify({type, bits: '0x' + bits});
    if (single) view.setUint32(0, Number('0x' + bits));
    else view.setBigUint64(0, BigInt('0x' + bits));
    const x = single ? view.getFloat32(0) : view.getFloat64(0);
    for (const [index, name, result] of [
        single ? [0, 'unsigned', expected ?? 42] : [1, 'signed', expected ?? 42],
        single ? [2, 'raw32', expected] : [3, 'raw64', expected]
    ]) {
        const c = spawnSync('./program', {input: `${index} ${wire}\n`, encoding: 'utf8'});
        if (result === null) {
            assert.equal(c.status, 3, wire);
            assert.throws(() => js[name](x), RangeError);
            assert.throws(() => wasm[name](x), WebAssembly.RuntimeError);
        } else {
            assert.equal(c.status, 0, wire);
            assert.equal(c.stdout, `${result}\n`, wire);
            assert.equal(js[name](x), result, wire);
            assert.equal(wasm[name](x), result, wire);
        }
    }
}
