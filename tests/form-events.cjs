const {chromium} = require('playwright-core');
const {readFileSync} = require('node:fs');
const assert = require('node:assert/strict');

async function check(page, modulePath) {
  await page.setContent(`
    <form><input aria-label="Query"><button>Search</button>
      <button type="button" id="retry">Retry</button>
      <button type="submit" id="stop">Cancel</button>
    </form>`);
  await page.evaluate(async url => {
    const {mount} = await import(url);
    const search = document.querySelector('form');
    const query = document.querySelector('input');
    const nodes = {query, search, retry: document.querySelector('#retry'), stop: document.querySelector('#stop')};
    window.calls = [];
    window.defaults = [];
    for (const type of ['submit', 'click']) {
      document.addEventListener(type, event => {
        defaults.push([type, event.defaultPrevented]);
        if (type === 'submit') event.preventDefault();
      });
    }
    const handlers = {
      query: (value, signal) => calls.push([value, signal.aborted]),
      search: signal => { calls.push('request'); window.pending = signal; },
      retry: () => calls.push('retry'),
      stop: () => calls.push('cancel')
    };
    window.remount = () => mount(nodes, handlers);
    window.mount = mount;
    window.dispose = remount();
    const fake = document.createElementNS('http://www.w3.org/2000/svg', 'textarea');
    fake.value = 'invalid';
    for (const invalid of [
      () => mount({...nodes, query: fake}, handlers),
      () => mount(nodes, {...handlers, stop: false}),
      () => mount({...nodes, stop: query}, handlers),
      () => mount({...nodes, stop: nodes.retry}, handlers),
      () => mount({...nodes, query: search}, handlers),
      () => mount({...nodes, search: nodes.retry}, handlers)
    ]) {
      try {
        invalid();
        throw Error('accepted an invalid mount');
      } catch (error) {
        if (!(error instanceof TypeError)) throw error;
      }
    }
  }, `data:text/javascript;base64,${readFileSync(modulePath).toString('base64')}`);
  const query = page.locator('input');
  await query.fill('東京😀');
  await query.press('Enter');
  assert.equal(await page.evaluate(() => document.activeElement === document.querySelector('input')), true);
  await page.evaluate(() => {
    const previous = dispose;
    window.dispose = remount();
    if (!pending.aborted) throw Error('old callback still active');
    previous();
  });
  await query.press('Enter');
  await page.click('#retry');
  await page.click('#stop');
  assert.deepEqual(await page.evaluate(() => defaults), [
    ['click', false], ['submit', true], ['click', false], ['submit', true],
    ['click', false], ['click', true]
  ]);
  assert.equal(await page.evaluate(() => {
    dispose();
    dispose();
    return pending.aborted;
  }), true);
  await query.fill('changed');
  await query.press('Enter');
  await page.click('#retry');
  await page.click('#stop');
  assert.deepEqual(await page.evaluate(() => calls), [['東京😀', false], 'request', 'request', 'retry', 'cancel']);
  assert.deepEqual(await page.evaluate(() => {
    const form = () => ({
      query: document.createElement('input'),
      search: document.createElement('form'),
      retry: document.createElement('button'),
      stop: document.createElement('button')
    });
    const a = form();
    const b = form();
    document.body.append(b.search);
    const requests = [];
    const handlers = name => ({
      query() {}, search: () => requests.push(name), retry() {}, stop() {}
    });
    mount(a, {...handlers('A'), query: (_, signal) => {
      signal.addEventListener('abort', () => b.search.requestSubmit());
    }});
    mount(b, handlers('B'));
    b.search.addEventListener('submit', event => requests.push(event.defaultPrevented));
    a.query.dispatchEvent(new Event('input'));
    const remove = mount({...form(), query: a.query, search: b.search}, handlers('C'));
    remove();
    b.search.remove();
    return requests;
  }), [false, 'C']);
  assert.deepEqual(await page.evaluate(() => {
    const query = document.querySelector('input');
    const search = document.querySelector('form');
    const nodes = {query, search, retry: document.querySelector('#retry'), stop: document.querySelector('#stop')};
    const inputs = [];
    const handlers = name => ({
      query: () => inputs.push(name), search() {}, retry() {}, stop() {}
    });
    const remove = mount(nodes, handlers('original'));
    const add = EventTarget.prototype.addEventListener;
    const failure = new Error('registration failed');
    let staged;
    EventTarget.prototype.addEventListener = function (type, listener, options) {
      if (this === query) staged = options.signal;
      if (this === search) throw failure;
      return add.call(this, type, listener, options);
    };
    try {
      mount(nodes, handlers('replacement'));
      throw new Error('mount succeeded');
    } catch (error) {
      if (error !== failure) throw error;
    } finally {
      EventTarget.prototype.addEventListener = add;
    }
    query.dispatchEvent(new Event('input'));
    remove();
    query.dispatchEvent(new Event('input'));
    return [staged.aborted, inputs];
  }), [true, ['original']]);
}

(async () => {
  const browser = await chromium.launch();
  try {
    await check(await browser.newPage(), process.argv[2]);
  } finally {
    await browser.close();
  }
})();
