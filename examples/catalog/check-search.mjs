import assert from 'node:assert/strict';
import {pathToFileURL} from 'node:url';

const policy = await import(pathToFileURL(process.argv[2]));
const max = (1n << 64n) - 1n;

function replay(epoch, active, history) {
    for (const [event, ticket, action, nextEpoch, loading] of history) {
        let decision;
        if (event === 'start') {
            decision = policy.issue_search(epoch) ? 'issue' : 'ignore';
            active = policy.start_active(epoch, active);
            epoch = policy.start_epoch(epoch);
        } else if (event === 'cancel') {
            decision = 'cancel';
            active = policy.cancel_active(active);
        } else {
            decision = policy.publish(epoch, active, ticket) ? event : 'ignore';
            active = policy.keep_active(epoch, active, ticket);
        }
        assert.deepEqual([decision, epoch, active], [action, nextEpoch, loading],
                         `${event} ${ticket ?? ''}`);
    }
}

for (const reply of ['success', 'error', 'timeout', 'decode failure']) {
    replay(0n, false, [
        ['start', null, 'issue', 1n, true],
        ['cancel', null, 'cancel', 1n, false],
        [reply, 1n, 'ignore', 1n, false],
        ['start', null, 'issue', 2n, true],
        [reply, 1n, 'ignore', 2n, true],
        [reply, 2n, reply, 2n, false],
        ['success', 2n, 'ignore', 2n, false],
        ['error', 2n, 'ignore', 2n, false],
    ]);
    replay(0n, false, [
        ['start', null, 'issue', 1n, true],
        ['start', null, 'issue', 2n, true],
        [reply, 1n, 'ignore', 2n, true],
        ['success', 2n, 'success', 2n, false],
    ]);
    replay(0n, false, [
        ['start', null, 'issue', 1n, true],
        ['start', null, 'issue', 2n, true],
        ['success', 2n, 'success', 2n, false],
        [reply, 1n, 'ignore', 2n, false],
    ]);
}

replay(max - 1n, false, [
    ['start', null, 'issue', max, true],
    ['start', null, 'ignore', max, true],
    ['success', max, 'success', max, false],
    ['start', null, 'ignore', max, false],
]);
