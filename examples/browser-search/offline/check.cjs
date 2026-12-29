const assert = require('node:assert/strict');
const path = require('node:path');
const {chromium} = require('playwright-core');

async function check(browser, out, {width, keyboard}, evidence) {
  const page = await browser.newPage({offline: true, viewport: {width, height: 640}});
  const ax = await page.context().newCDPSession(page);
  const errors = [];
  const states = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin !== 'https://stations.test') {
      errors.push(url.href);
      return route.abort();
    }
    return route.fulfill({path: path.join(out, url.pathname)});
  });
  await page.clock.install();
  await page.goto('https://stations.test/index.html');
  await page.clock.pauseAt(new Date(Date.now() + 10000));
  const query = page.getByRole('searchbox', {name: 'Station name', exact: true});
  const search = page.getByRole('button', {name: 'Search', exact: true});
  const cancel = page.getByRole('button', {name: 'Cancel', exact: true});
  const retry = page.getByRole('button', {name: 'Retry', exact: true});
  async function focused(control) {
    assert.ok(await control.evaluate(node => node === document.activeElement), `Expected focus on ${control}`);
  }
  const notice = page.getByRole('status');
  async function expect(message, titles, focus = query) {
    assert.deepEqual(errors, []);
    await focused(focus);
    assert.equal(await notice.innerText(), message);
    const {nodes} = await ax.send('Accessibility.getFullAXTree');
    const status = nodes.find(node => node.role.value === 'status');
    const live = status?.properties.find(p => p.name === 'live')?.value.value;
    assert.equal(live, 'polite');
    const text = nodes.filter(node => node.parentId === status.nodeId && node.role.value === 'StaticText');
    assert.equal(text.map(node => node.name.value).join(''), message);
    assert.deepEqual(await page.locator('li').allTextContents(), titles);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width);
    const active = await page.evaluate(() => document.activeElement.id);
    states.push({message, titles, active, live});
    if (evidence) {
      await page.screenshot({path: path.join(evidence, `${width}-${states.length}.png`), fullPage: true});
    }
  }
  await page.keyboard.press('Tab');
  await expect('Enter a station name.', []);
  await page.keyboard.type('Tokyo');
  await page.keyboard.press('Enter');
  await expect('Searching for Tokyo...', []);
  await page.keyboard.press('Tab');
  await focused(search);
  await page.keyboard.press('Tab');
  await focused(cancel);
  await page.clock.runFor(1501);
  assert.equal(await notice.innerText(), 'Searching for Tokyo...');
  await page.clock.runFor(499);
  await expect('1 station found.', ['Tokyo / 東京']);
  async function activate(control, tabs) {
    if (!keyboard) return control.click();
    for (let i = 0; i < tabs; i++) await page.keyboard.press('Tab');
    await focused(control);
    await page.keyboard.press('Space');
  }
  await page.keyboard.press('Control+a');
  await page.keyboard.type('Kyoto');
  await activate(search, 1);
  await expect('Searching for Kyoto...', ['Tokyo / 東京'], search);
  await page.clock.runFor(2000);
  await expect('Invalid data at $.results[0].id. Retry the search.', ['Tokyo / 東京'], search);
  if (!keyboard) await query.fill('Tokyo');
  await activate(retry, 1);
  await expect('Searching for Kyoto...', ['Tokyo / 東京']);
  await page.clock.runFor(2000);
  await expect('1 station found.', ['Kyoto / 京都']);
  await page.keyboard.press('Control+a');
  await page.keyboard.insertText('東京');
  await page.keyboard.press('Enter');
  await expect('Searching for 東京...', ['Kyoto / 京都']);
  await activate(cancel, 2);
  await expect('Search canceled.', ['Kyoto / 京都']);
  await page.clock.runFor(2000);
  await expect('Search canceled.', ['Kyoto / 京都']);
  await activate(retry, 2);
  await expect('Searching for 東京...', ['Kyoto / 京都']);
  await page.clock.runFor(2000);
  await expect('1 station found.', ['Tokyo / 東京']);
  await page.keyboard.press('Control+a');
  await page.keyboard.type('York');
  await page.keyboard.press('Enter');
  await expect('Searching for York...', ['Tokyo / 東京']);
  await page.clock.runFor(2000);
  await expect('No stations found.', []);
  await page.evaluate(async () => {
    const {mount} = await import('./stations.mjs');
    mount(document, (query, {failure}) => failure(new Error('offline')));
  });
  await page.keyboard.press('Enter');
  await expect('Search failed. Retry the search.', []);
  await page.evaluate(async () => {
    const {mount} = await import('./stations.mjs');
    window.requests = new Map();
    window.issued = [];
    window.remount = () => mount(document, (query, callbacks) => {
      issued.push(query);
      requests.set(query, callbacks);
    });
    remount();
  });
  async function listeners(count) {
    for (const [id, type] of Object.entries({search: 'submit', query: 'input', retry: 'click', stop: 'click'})) {
      const {result} = await ax.send('Runtime.evaluate', {expression: `document.getElementById('${id}')`});
      const {listeners} = await ax.send('DOMDebugger.getEventListeners', {objectId: result.objectId, depth: 1});
      assert.equal(listeners.filter(listener => listener.type === type).length, count, id);
    }
  }
  async function ownership(expected) {
    assert.deepEqual(await page.evaluate(() => issued), expected);
    await listeners(1);
  }
  async function submit(name) {
    await page.keyboard.press('Control+a');
    await page.keyboard.type(name);
    await page.keyboard.press('Enter');
  }
  await submit('Old');
  await submit('New');
  await ownership(['Old', 'New']);
  await expect('Searching for New...', []);
  await page.evaluate(() => requests.get('New').success('{"results":[{"title":"Central","id":"1"}]}'));
  await expect('1 station found.', ['Central']);
  await page.evaluate(() => requests.get('New').success('{"results":[]}'));
  await expect('1 station found.', ['Central']);
  await page.evaluate(() => requests.get('Old').failure(Error('late')));
  await expect('1 station found.', ['Central']);
  async function rejectMount(id, tag) {
    await page.evaluate(({id, tag}) => {
      const target = document.getElementById(id);
      const invalid = document.createElement(tag);
      invalid.id = id;
      target.replaceWith(invalid);
      try {
        remount();
        throw Error(`accepted an invalid ${id}`);
      } catch (error) {
        if (!(error instanceof TypeError)) throw error;
      } finally {
        invalid.replaceWith(target);
      }
    }, {id, tag});
  }
  await rejectMount('submit', 'span');
  await expect('1 station found.', ['Central']);
  assert.ok(await search.isEnabled() && await cancel.isDisabled() && await retry.isDisabled());
  await ownership(['Old', 'New']);
  await submit('First');
  await rejectMount('retry', 'input');
  await expect('Searching for First...', ['Central']);
  assert.ok(await cancel.isEnabled());
  await ownership(['Old', 'New', 'First']);
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await focused(cancel);
  await page.evaluate(() => {
    document.querySelector('#query').addEventListener('focus', event => {
      event.target.value = 'Next';
      event.target.form.requestSubmit();
    }, {once: true});
    requests.get('First').success('{"results":[{"title":"West","id":"2"}]}');
  });
  await ownership(['Old', 'New', 'First', 'Next']);
  await expect('Searching for Next...', ['West']);
  assert.ok(await cancel.isEnabled());
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await focused(cancel);
  await page.evaluate(() => {
    document.querySelector('#query').addEventListener('focus', remount, {once: true});
    requests.get('Next').success('{"results":[{"title":"East","id":"3"}]}');
  });
  await expect('Enter a station name.', []);
  await page.evaluate(() => requests.get('Old').failure(Error('after remount')));
  await expect('Enter a station name.', []);
  await ownership(['Old', 'New', 'First', 'Next']);
  await submit('Pending');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await focused(cancel);
  const blurred = await cancel.evaluate(stop => {
    let delivered = false;
    customElements.define('blur-on-reset', class extends HTMLElement {
      disconnectedCallback() { stop.blur(); }
    });
    document.querySelector('#notice').append(document.createElement('blur-on-reset'));
    stop.addEventListener('blur', () => {
      delivered = true;
      requests.get('Pending').success('{"results":[{"title":"Stale","id":"4"}]}');
    }, {once: true});
    remount();
    return delivered;
  });
  assert.ok(blurred);
  await expect('Enter a station name.', [], page.locator('body'));
  assert.ok(await cancel.isDisabled() && await retry.isDisabled());
  await ownership(['Old', 'New', 'First', 'Next', 'Pending']);
  await query.focus();
  await submit('Previous');
  await cancel.focus();
  await cancel.evaluate(stop => {
    document.querySelector('#notice').append(document.createElement('blur-on-reset'));
    stop.addEventListener('blur', () => {
      const query = document.querySelector('#query');
      query.value = 'Current';
      query.form.requestSubmit();
    }, {once: true});
    remount();
  });
  await ownership(['Old', 'New', 'First', 'Next', 'Pending', 'Previous', 'Current']);
  await expect('Searching for Current...', [], page.locator('body'));
  assert.ok(await cancel.isEnabled());
  await query.focus();
  await activate(cancel, 2);
  await page.evaluate(() => requests.get('Current').success('{"results":[{"title":"Late","id":"5"}]}'));
  await expect('Search canceled.', []);
  assert.ok(await cancel.isDisabled() && await retry.isEnabled());
  async function remountOnAbort(action) {
    const {bind} = await import('./app/program.mjs');
    const nodes = Object.fromEntries(
      ['query', 'search', 'retry', 'stop'].map(id => [id, document.getElementById(id)])
    );
    bind(nodes, {
      query(value, signal) {
        signal.addEventListener('abort', () => {
          if (action === 'search') nodes.search.requestSubmit();
          else nodes[action].click();
        });
      },
      search() {}, retry() {}, stop() {}
    });
    if (action === 'search') nodes.query.value = 'Replacement';
    nodes.query.dispatchEvent(new Event('input'));
    remount();
  }
  await page.evaluate(remountOnAbort, 'search');
  await expect('Searching for Replacement...', []);
  assert.ok(await cancel.isEnabled());
  const expected = ['Old', 'New', 'First', 'Next', 'Pending', 'Previous', 'Current', 'Replacement'];
  for (const id of ['stop', 'retry']) {
    const control = id === 'stop' ? cancel : retry;
    assert.ok(await control.isEnabled());
    await page.evaluate(remountOnAbort, id);
    await ownership(expected);
    await expect('Enter a station name.', []);
    assert.ok(await cancel.isDisabled() && await retry.isDisabled());
    await submit(id);
    expected.push(id);
    await ownership(expected);
    await expect(`Searching for ${id}...`, []);
    await activate(cancel, 2);
    await page.evaluate(id => {
      requests.get(id).success('{"results":[{"title":"Late","id":"6"}]}');
      requests.get(id).failure(Error('late'));
    }, id);
    await expect('Search canceled.', []);
    assert.ok(await cancel.isDisabled() && await retry.isEnabled());
    await ownership(expected);
  }
  await page.evaluate(async () => {
    const {mount} = await import('./stations.mjs');
    window.calls = [];
    window.mountPair = () => mount(document, [1, 2].map(source =>
      (query, callbacks) => calls.push({query, source, ...callbacks})));
    window.dispose = mountPair();
    window.reply = (index, title) => calls[index].success(JSON.stringify({
      results: [{title, id: String(index + 1)}]
    }));
  });
  for (const [offset, first] of [[0, 0], [2, 1]]) {
    await submit('Both');
    assert.deepEqual(await page.evaluate(() => calls.map(c => c.source)), offset ? [1, 2, 1, 2] : [1, 2]);
    await page.evaluate(([offset, first]) => {
      reply(offset + first, first ? 'East' : 'West');
      calls[offset + first].failure(Error('duplicate'));
      reply(offset + 1 - first, first ? 'West' : 'East');
    }, [offset, first]);
    await page.clock.runFor(1);
    await expect('Searching for Both...', offset ? ['West', 'East'] : []);
    await page.keyboard.press('Control+a');
    await page.keyboard.press('Backspace');
    assert.ok(await search.isDisabled() && await cancel.isEnabled());
    await page.clock.runFor(1);
    await expect('2 stations found.', ['West', 'East']);
  }
  async function aborted(index) {
    assert.ok(await page.evaluate(i => calls[i].signal?.aborted, index), `request ${index}`);
  }
  await submit('Cancel');
  await page.evaluate(() => reply(4, 'North'));
  await page.clock.runFor(1);
  await activate(cancel, 2);
  await aborted(5);
  await page.evaluate(() => {
    reply(5, 'Late');
    calls[5].failure(Error('duplicate'));
  });
  await page.clock.runFor(5);
  await expect('Search canceled.', ['West', 'East']);
  await activate(retry, 2);
  await page.evaluate(() => calls[6].success('{"results":[{"title":"Bad","id":"02"}]}'));
  await page.clock.runFor(1);
  await aborted(7);
  await expect('Invalid data at $.results[0].id. Retry the search.', ['West', 'East']);
  await submit('Previous');
  await submit('Pending');
  await aborted(8);
  await aborted(9);
  await page.evaluate(() => {
    reply(10, 'Queued');
    window.dispose = mountPair();
  });
  await aborted(11);
  await submit('Current');
  await page.evaluate(() => {
    reply(7, 'Late');
    reply(8, 'Stale');
    reply(9, 'Stale');
    calls[10].failure(Error('duplicate'));
    reply(11, 'Late');
    calls[11].failure(Error('late'));
    reply(13, 'South');
  });
  await page.clock.runFor(5);
  await expect('Searching for Current...', []);
  await page.evaluate(() => reply(12, 'North'));
  await page.clock.runFor(1);
  await expect('2 stations found.', ['North', 'South']);
  await listeners(1);
  await submit('Disposed');
  await page.evaluate(() => {
    dispose();
    dispose();
    reply(14, 'Late');
    calls[15].failure(Error('late'));
    document.querySelector('form').dispatchEvent(new Event('submit', {cancelable: true}));
  });
  await page.clock.runFor(5);
  await aborted(14);
  await aborted(15);
  await listeners(0);
  await expect('Searching for Disposed...', ['North', 'South']);
  assert.deepEqual(await page.evaluate(() => calls.map(c => c.query)),
    ['Both', 'Both', 'Cancel', 'Cancel', 'Previous', 'Pending', 'Current', 'Disposed'].flatMap(q => [q, q]));
  await page.evaluate(() => mountPair());
  await submit('Queued');
  await page.evaluate(() => {
    reply(16, 'Queued');
    reply(17, 'Queued');
  });
  await page.clock.runFor(1);
  await activate(cancel, 2);
  await page.clock.runFor(5);
  await expect('Search canceled.', []);
  await page.clock.resume();
  for (const [first, second] of [[18, 19], [21, 20]]) {
    await submit('Live');
    await page.evaluate(i => reply(i, i % 2 ? 'East' : 'West'), first);
    await page.keyboard.type(' edit');
    assert.equal(await query.inputValue(), 'Live edit');
    await expect('Searching for Live...', first === 18 ? [] : ['West', 'East']);
    await page.evaluate(i => reply(i, i % 2 ? 'East' : 'West'), second);
    await page.getByText('2 stations found.', {exact: true}).waitFor();
    await expect('2 stations found.', ['West', 'East']);
  }
  await page.close();
  return states;
}

(async () => {
  const browser = await chromium.launch();
  try {
    const [, , out, evidence] = process.argv;
    const states = await check(browser, out, {width: 960, keyboard: false}, evidence);
    const narrow = await check(browser, out, {width: 320, keyboard: true}, evidence);
    console.log(JSON.stringify({chromium: browser.version(), offline: true, states, narrow}, null, 2));
  } finally {
    await browser.close();
  }
})();
