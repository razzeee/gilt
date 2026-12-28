const assert = require('node:assert/strict');
const path = require('node:path');
const {chromium} = require('playwright-core');

async function check(browser, out) {
  const page = await browser.newPage({offline: true});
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
  const query = page.getByRole('searchbox');
  const notice = page.getByRole('status');
  async function expect(message, titles) {
    assert.deepEqual(errors, []);
    assert.equal(await notice.textContent(), message);
    assert.deepEqual(await page.locator('li').allTextContents(), titles);
    states.push({message, titles});
  }
  await expect('Enter a station name.', []);
  await query.fill('Tokyo');
  await query.press('Enter');
  await expect('Searching for Tokyo...', []);
  await page.clock.runFor(2000);
  await expect('1 station found.', ['Tokyo / 東京']);
  await query.fill('Kyoto');
  await page.getByRole('button', {name: 'Search'}).click();
  await expect('Searching for Kyoto...', ['Tokyo / 東京']);
  await page.clock.runFor(2000);
  await expect('Invalid data at $.results[0].id. Retry the search.', ['Tokyo / 東京']);
  await query.fill('Tokyo');
  await page.getByRole('button', {name: 'Retry'}).click();
  await expect('Searching for Kyoto...', ['Tokyo / 東京']);
  await page.clock.runFor(2000);
  await expect('1 station found.', ['Kyoto / 京都']);
  await query.fill('東京');
  await query.press('Enter');
  await page.getByRole('button', {name: 'Cancel'}).click();
  await page.clock.runFor(2000);
  await expect('Search canceled.', ['Kyoto / 京都']);
  await page.getByRole('button', {name: 'Retry'}).click();
  await page.clock.runFor(2000);
  await expect('1 station found.', ['Tokyo / 東京']);
  await query.fill('York');
  await query.press('Enter');
  await page.clock.runFor(2000);
  await expect('No stations found.', []);
  await page.evaluate(async () => {
    const {mount} = await import('./stations.mjs');
    mount(document, (query, {failure}) => failure(new Error('offline')));
  });
  await query.press('Enter');
  await expect('Search failed. Retry the search.', []);
  return states;
}

(async () => {
  const browser = await chromium.launch();
  try {
    const states = await check(browser, process.argv[2]);
    console.log(JSON.stringify({chromium: browser.version(), offline: true, states}, null, 2));
  } finally {
    await browser.close();
  }
})();
