import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { after, before, test } from 'node:test';
import { host, launch, open } from './helpers.mjs';

let browser, server, page, errors;

before(async () => {
  server = await host('tests/app');
  browser = await launch();
  ({ page, errors } = await open(browser, server.url));
});
after(async () => {
  await browser?.close();
  server?.close();
});

const text = (id) => page.locator(`#${id}`).evaluate((e) => e.textContent);
const clean = async () => {
  assert.deepEqual(await page.evaluate(() => window.app.verify()), []);
  assert.deepEqual(await page.evaluate(() => window.mismatches), []);
  assert.deepEqual(errors, []);
};

const CHECKS = ['values', 'typed_arrays', 'errors', 'callbacks', 'promises', 'queue', 'listeners', 'http', 'cancellation', 'resources', 'storage', 'sockets', 'files', 'workers', 'shared_memory', 'page'];
for (const name of CHECKS) {
  test(`${name}, twice, without leaking`, async () => {
    const run = async () => {
      await page.click(`[data-check=${name}]`);
      await page.waitForFunction((n) => {
        const t = document.querySelector('#check').textContent;
        return t.startsWith(`${n}: `);
      }, name, { timeout: 10_000 });
      assert.equal(await text('check'), `${name}: ok`);
      await page.evaluate(() => new Promise((done) => setTimeout(done, 20)));
      return page.evaluate(() => window.app.bridge.counts());
    };
    const first = await run();
    await page.evaluate(() => { document.querySelector('#check').textContent; });
    assert.deepEqual(await run(), first);
    await clean();
  });
}

test('layout can be measured in the same frame', async () => {
  assert.equal(await text('measured'), '100');
  const measured = await page.evaluate(() => {
    document.querySelector('#widen').click();
    return document.querySelector('#measured').textContent;
  });
  assert.equal(measured, '200');
  await page.waitForFunction(() => document.querySelector('#observed').textContent === '200');
  await clean();
});

test('opaque elements belong to other code', async () => {
  assert.equal(await page.locator('#widget').innerHTML(), '<b>not ours</b>');
  await page.evaluate(() => document.querySelector('#widget').append('more'));
  await clean();
});

test('routing', async () => {
  assert.equal(await text('route'), 'other /');
  await page.click('#to-user');
  assert.equal(await text('route'), 'user 7 Some("a b")');
  assert.equal(new URL(page.url()).hash, '#/users/7?tab=a%20b');
  await page.goBack();
  await page.waitForFunction(() => document.querySelector('#route').textContent === 'other /');
  await clean();
});

test('visibility while scrolling', async () => {
  await page.locator('#box').scrollIntoViewIfNeeded();
  await page.waitForFunction(() => document.querySelector('#seen').textContent === 'in view');
  await page.evaluate(() => { document.body.style.paddingBottom = '5000px'; scrollTo(0, document.documentElement.scrollHeight); });
  await page.waitForFunction(() => document.querySelector('#seen').textContent === 'out of view');
  await page.evaluate(() => { document.body.style.paddingBottom = ''; });
  await clean();
});

test('downloads and dropped files', async () => {
  const [download] = await Promise.all([page.waitForEvent('download'), page.click('[data-check=download]')]);
  assert.equal(download.suggestedFilename(), 'report.txt');
  assert.equal(await readFile(await download.path(), 'utf8'), 'contents');
  await page.evaluate(() => {
    const dataTransfer = new DataTransfer();
    dataTransfer.items.add(new File(['x'], 'dropped.txt'));
    document.querySelector('#widget').dispatchEvent(new DragEvent('drop', { dataTransfer }));
  });
  assert.equal(await text('dropped'), '["dropped.txt"]');
  await clean();
});

test('clipboard', async (t) => {
  // Only Chromium can be told to allow reading without asking the user.
  if (browser.browserType().name() !== 'chromium') return t.skip('needs a permission prompt');
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.click('[data-check=clipboard]');
  await page.waitForFunction(() => document.querySelector('#check').textContent.startsWith('clipboard: '));
  assert.equal(await text('check'), 'clipboard: ok');
});
