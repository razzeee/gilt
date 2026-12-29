import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import * as js from './program.mjs';

const wasm = process.argv[1] === 'cross-target'
    ? new WebAssembly.Instance(new WebAssembly.Module(readFileSync('program.wasm'))).exports
    : null;
const view = new DataView(new ArrayBuffer(8));
for (const [bits, unsigned, signed] of [
    ['c3010000', null, null], ['c300ffff', null, -128],
    ['bf800000', null, -1], ['bf7fffff', 0, 0], ['80000000', 0, 0],
    ['42ffffff', 127, 127], ['43000000', 128, null],
    ['437fffff', 255, null], ['43800000', null, null],
    ['7f800000', null, null], ['ff800000', null, null], ['7fc00001', null, null],
    ['c060200000000000', null, null], ['c0601fffffffffff', null, -128],
    ['bffc000000000000', null, -1], ['8000000000000000', 0, 0],
    ['bff0000000000000', null, -1], ['bfefffffffffffff', 0, 0],
    ['405fffffffffffff', 127, 127], ['4060000000000000', 128, null],
    ['406fffffffffffff', 255, null], ['4070000000000000', null, null],
    ['7ff0000000000000', null, null], ['fff0000000000000', null, null],
    ['7ff8000000000001', null, null]
]) {
    const single = bits.length === 8;
    const type = single ? 'f32' : 'f64';
    const wire = JSON.stringify({type, bits: '0x' + bits});
    if (single) view.setUint32(0, Number('0x' + bits));
    else view.setBigUint64(0, BigInt('0x' + bits));
    const x = single ? view.getFloat32(0) : view.getFloat64(0);
    const guarded = single
        ? [[0, 'unsigned', unsigned ?? 42], [2, 'signed32', signed ?? 42]]
        : [[1, 'signed', signed ?? 42], [3, 'unsigned64', unsigned ?? 42]];
    const raw = single
        ? [[4, 'raw32', unsigned], [6, 'raw_signed32', signed]]
        : [[5, 'raw64', signed], [7, 'raw_unsigned64', unsigned]];
    for (const [index, name, result] of wasm ? [...guarded, ...raw] : guarded) {
        if (result === null) assert.throws(() => js[name](x), RangeError);
        else assert.equal(js[name](x), result, `${name}: ${wire}`);
        if (!wasm) continue;
        const c = spawnSync('./program', {input: `${index} ${wire}\n`, encoding: 'utf8'});
        if (result === null) {
            assert.equal(c.status, 3, wire);
            assert.throws(() => wasm[name](x), WebAssembly.RuntimeError);
        } else {
            assert.equal(c.status, 0, wire);
            assert.equal(c.stdout, `${result}\n`, wire);
            assert.equal(wasm[name](x), result, wire);
        }
    }
}
