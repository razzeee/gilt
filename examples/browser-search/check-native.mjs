import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createServer} from 'node:http';
import {createInterface} from 'node:readline';

const serial = process.argv[3] === '1';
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
  const child = spawn(process.argv[2], [`${base}/left`, `${base}/right`, mode, ...prior], {timeout: 10000});
  const closed = once(child, 'close');
  let stderr = '';
  child.stderr.on('data', chunk => { stderr += chunk; });
  try {
    const lines = [];
    for await (const line of createInterface({input: child.stdout})) {
      lines.push(line);
      if (lines.length === 3) {
        assert.deepEqual(lines, ['2', '1', right]);
        assert.equal(pending.size, 2);
        child.stdin.end(mode === 'stale' ? '2' : '1');
        if (!serial && (mode === 'success' || mode === 'stale')) {
          assert.equal(child.exitCode, null);
          pending.get('/left').end('7');
        }
      }
      if (lines.length === 6) {
        const expected = {success: ['1', '7'], stale: ['1', '7'], timeout: ['6', '42'], cancel: ['3', '42']};
        assert.deepEqual(lines.slice(3), ['1', ...expected[mode]]);
      }
    }
    assert.deepEqual(await closed, [0, null], stderr);
    assert.equal(stderr, '');
    const [published, ...visible] = lines.slice(6);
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
}
