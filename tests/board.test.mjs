import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { host, launch, open } from './helpers.mjs';

let browser, server, page, errors;

before(async () => {
  server = await host('examples/board');
  browser = await launch();
  ({ page, errors } = await open(browser, server.url));
});
after(async () => {
  await browser?.close();
  server?.close();
});

const clean = async () => {
  assert.deepEqual(await page.evaluate(() => window.app.verify()), []);
  assert.deepEqual(errors, []);
};
const titles = (column) => page.locator('.column').nth(column).locator('h3').allTextContents();

test('add, rename, move, filter, undo', async () => {
  const add = page.locator('.column').nth(0).locator('.add-task');
  await add.fill('Buy milk');
  await add.press('Enter');
  assert.equal(await add.inputValue(), '');
  assert.deepEqual(await titles(0), ['Write the release notes', 'Try the new font', 'Buy milk']);

  await page.getByText('Buy milk').dblclick();
  await page.keyboard.type('Buy oat milk');
  await page.keyboard.press('Enter');
  assert.equal((await titles(0))[2], 'Buy oat milk');

  await page.getByText('Buy oat milk').dblclick();
  await page.keyboard.type('never mind');
  await page.keyboard.press('Escape');
  assert.equal((await titles(0))[2], 'Buy oat milk');

  await page.locator('.card', { hasText: 'Buy oat milk' }).getByLabel('Move right').click();
  assert.equal((await titles(1)).at(-1), 'Buy oat milk');

  await page.fill('#search', 'oat');
  assert.deepEqual(await titles(0), []);
  assert.deepEqual(await titles(1), ['Buy oat milk']);
  await page.fill('#search', '');

  await page.locator('.card', { hasText: 'Dark mode' }).dragTo(page.locator('.card', { hasText: 'Try the new font' }));
  assert.deepEqual(await titles(0), ['Write the release notes', 'Dark mode', 'Try the new font']);

  for (let i = 0; i < 4; i++) await page.click('#undo');
  assert.deepEqual(await titles(0), ['Write the release notes', 'Try the new font']);
  assert.equal(await page.isDisabled('#undo'), true);
  for (let i = 0; i < 4; i++) await page.click('#redo');
  assert.deepEqual(await titles(0), ['Write the release notes', 'Dark mode', 'Try the new font']);
  await clean();
});

test('the DOM matches exactly through a thousand random changes', async () => {
  await page.click('#chaos');
  await page.waitForFunction(() => Number(document.querySelector('#chaos-steps').textContent) >= 1000, null, { timeout: 60_000 });
  await page.click('#chaos');
  await clean();
});
