import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createServer} from 'node:http';
import {createInterface} from 'node:readline';

const serial = process.argv[3] === '1';
const replySize = 3;
const expectedLeft = {
  success: ['1', '7'], stale: ['1', '7'], timeout: ['6', '42'], cancel: ['3', '42'],
  malformed: ['1', '255'], failed: ['5', '42']
};
let prior = ['8', '9'];

async function run(mode, right) {
  const pending = new Map();
  const server = createServer((request, response) => {
    assert.equal(request.method, 'GET');
    assert.ok(['/left', '/right'].includes(request.url));
    assert.ok(!pending.has(request.url));
    pending.set(request.url, response);
    if (serial && request.url === '/left') response.end('7');
    if (pending.size === 2) pending.get('/right').end(right);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const base = `http://127.0.0.1:${server.address().port}`;
  const action = ['cancel', 'timeout'].includes(mode) ? mode : 'search';
  const child = spawn(process.argv[2], [`${base}/left`, `${base}/right`, action, ...prior], {timeout: 10000});
  const closed = once(child, 'close');
  let stderr = '';
  child.stderr.on('data', chunk => { stderr += chunk; });
  try {
    const lines = [];
    for await (const line of createInterface({input: child.stdout})) {
      lines.push(line);
      if (lines.length === replySize) {
        assert.deepEqual(lines, ['2', '1', right]);
        assert.equal(pending.size, 2);
        child.stdin.end(mode === 'stale' ? '2' : '1');
        if (!serial && action === 'search') {
          assert.equal(child.exitCode, null);
          const response = pending.get('/left');
          if (mode === 'failed') response.statusCode = 503;
          response.end(mode === 'malformed' ? '!' : '7');
        }
      }
      if (lines.length === 2 * replySize) {
        assert.deepEqual(lines.slice(replySize), ['1', ...expectedLeft[mode]]);
      }
    }
    assert.deepEqual(await closed, [0, null], stderr);
    assert.equal(stderr, '');
    const [published, ...visible] = lines.slice(2 * replySize);
    assert.equal(published, mode === 'success' ? '1' : '0');
    assert.deepEqual(visible, ['7', '3']);
    prior = visible;
  } finally {
    child.kill();
    server.close();
    server.closeAllConnections();
  }
}

await run('success', '3');
if (!serial) {
  await run('timeout', '4');
  await run('cancel', '5');
  await run('stale', '6');
  await run('malformed', '7');
  await run('failed', '8');
}
