import assert from 'node:assert/strict';
import {page} from './program.mjs';

const full = '{"rows":[{},{"title":null},{"id":"18446744073709551615","title":"東🦊"}]}';
const record = page(full);
assert.deepEqual(record.rows, [{}, {title:null}, {id:18446744073709551615n, title:'東🦊'}]);
assert.equal(page.encode(record), full);
const note = '東'.repeat(349518);
assert.equal(Buffer.byteLength(page.encode({rows:[{note}]})), 1048576);
assert.throws(() => page.encode({rows:[{note:note + 'x'}]}), e => e.reason === 'output byte limit exceeded');
for (const text of ['{}', '{"rows":null}', '{"rows":[]}', '{"rows":[{"title":""}]}'])
  assert.equal(page.encode(page(text)), text);

const deep = '{"rows":[{"a":[{"b":[{"c":[{"n":255}]}]}]}]}';
assert.equal(page.encode(page(deep)), deep);
const exact = full.padEnd(1048576 - 4);
assert.deepEqual(page(exact), record);
for (const [text, path] of [
  [exact + ' ', '$'],
  ['{"rows":[{},{},{},{}]}', '$.rows[3]'],
  ['{"rows":[{},{"rank":NaN}]}', '$.rows[1].rank'],
  ['{"rows":[{},{"rank":Infinity}]}', '$.rows[1].rank'],
  ['{"rows":[{},{"rank":1e999}]}', '$.rows[1].rank'],
  ['{"rows":[{},{"title":"東🦊!"}]}', '$.rows[1].title'],
  ['{"rows":[{},{"title":"\\ud800"}]}', '$.rows[1].title'],
  ['{"rows":[{},{"title":null,"title":""}]}', '$.rows[1].title'],
  [deep.replace('255', '[{}]'), '$.rows[0].a[0].b[0].c[0].n']
]) assert.throws(() => page(text), e => e.path === path);
for (const rank of [NaN, Infinity, -Infinity])
  assert.throws(() => page.encode({rows:[{}, {rank}]}), e => e.path === '$.rows[1].rank');
for (const title of ['\ud800', '東🦊!'])
  assert.throws(() => page.encode({rows:[{}, {title}]}), e => e.path === '$.rows[1].title');
assert.throws(() => page.encode({rows:[{},{},{},{}]}), e => e.path === '$.rows[3]');
assert.equal(page.encode(record), full);
