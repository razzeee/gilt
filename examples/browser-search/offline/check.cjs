const assert = require('node:assert/strict');
const path = require('node:path');
const {chromium} = require('playwright-core');

async function check(browser, out, width, evidence) {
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
  await page.clock.runFor(2000);
  await expect('1 station found.', ['Tokyo / 東京']);
  const keyboard = width === 320;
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
  await page.close();
  return states;
}

(async () => {
  const browser = await chromium.launch();
  try {
    const [, , out, evidence] = process.argv;
    const states = await check(browser, out, 960, evidence);
    const narrow = await check(browser, out, 320, evidence);
    console.log(JSON.stringify({chromium: browser.version(), offline: true, states, narrow}, null, 2));
  } finally {
    await browser.close();
  }
})();
