import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {once} from 'node:events';
import {createServer} from 'node:http';
import {promisify} from 'node:util';
import {createPairSearch} from './pair-controller.mjs';

const publications = [];
const search = createPairSearch(pair => publications.push(pair));

async function run(mode, right) {
  const ticket = search.start();
  const pending = new Map();
  const server = createServer((request, response) => {
    assert.equal(request.method, 'GET');
    assert.ok(['/left', '/right'].includes(request.url));
    assert.ok(!pending.has(request.url));
    pending.set(request.url, response);
    if (pending.size !== 2) return;
    const second = pending.get('/right');
    second.socket.once('end', () => {
      if (mode === 'success') pending.get('/left').end('7');
    });
    second.writeHead(200, {'Content-Length': 1});
    second.end(right);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const base = `http://127.0.0.1:${server.address().port}`;
  try {
    const {stdout, stderr} = await promisify(execFile)(
      process.argv[2], [`${base}/left`, `${base}/right`, mode], {timeout: 10000});
    assert.equal(pending.size, 2);
    assert.equal(stderr, '');
    const expected = {success: '1\n7', timeout: '6\n42', cancel: '3\n42'};
    assert.equal(stdout, `2\n1\n${right}\n1\n${expected[mode]}\n`);
    const [second, , b, first, status, a] = stdout.trim().split('\n').map(BigInt);
    assert.equal(search.reply(ticket, second, b), true);
    assert.deepEqual(publications, mode === 'success' ? [] : [[7n, 3n]]);
    if (status === 3n) assert.equal(search.cancel(ticket), true);
    else assert.equal(search.reply(ticket, first, status === 1n ? a : null), true);
    assert.equal(search.reply(ticket, first, 9n), false);
    assert.deepEqual(publications, [[7n, 3n]]);
  } finally {
    server.close();
    server.closeAllConnections();
  }
}

await run('success', '3');
await run('timeout', '4');
await run('cancel', '5');
