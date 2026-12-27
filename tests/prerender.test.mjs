import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { host, launch } from './helpers.mjs';

let browser, server;
before(async () => {
  server = await host('examples/board', { dev: false });
  browser = await launch();
});
after(async () => {
  await browser?.close();
  server?.close();
});

test('the first screen is there without any script', async () => {
  const context = await browser.newContext({ javaScriptEnabled: false });
  const page = await context.newPage();
  await page.goto(server.url);
  assert.equal(await page.locator('.card').count(), 6);
  await context.close();
});

test('starting the app changes nothing on screen', async () => {
  // Pixels vary slightly between any two runs, so compare the layout. A parser
  // merges adjacent text nodes, which shifts text by up to 1/64 pixel.
  const layout = async (start) => {
    const page = await browser.newPage();
    if (!start) await page.route('**/app.wasm', (route) => route.abort());
    await page.goto(server.url);
    if (start) await page.waitForFunction(() => window.app);
    const boxes = await page.evaluate(() =>
      [...document.querySelectorAll('#main *')].map((e) => {
        const { x, y, width, height } = e.getBoundingClientRect();
        return [e.localName, [x, y, width, height], e.textContent, e.checked ?? null, e.value ?? null];
      }));
    await page.close();
    return boxes;
  };
  const before = await layout(false);
  assert.ok(before.length > 100);
  const after = await layout(true);
  const rest = (boxes) => boxes.map(([name, , ...content]) => [name, ...content]);
  assert.deepEqual(rest(after), rest(before));
  const moved = after.filter(([, box], i) => box.some((n, k) => Math.abs(n - before[i][1][k]) > 0.05));
  assert.deepEqual(moved, []);
});

test('form controls show their state before the app starts', async () => {
  // The grid turns prerendering off, as its first screen is huge.
  const grid = await host('examples/grid', { dev: false, prerender: true });
  const context = await browser.newContext({ javaScriptEnabled: false });
  const page = await context.newPage();
  await page.goto(grid.url);
  assert.equal(await page.locator('#size').inputValue(), '300');
  assert.equal(await page.locator('#percent').inputValue(), '10');
  // One round trip is enough to paint.
  assert.equal(await page.locator('link[rel=stylesheet]').count(), 0);
  await context.close();
  grid.close();
});

test('an app can turn prerendering off', async () => {
  const grid = await host('examples/grid', { dev: false });
  const context = await browser.newContext({ javaScriptEnabled: false });
  const still = await context.newPage();
  await still.goto(grid.url);
  assert.equal(await still.locator('#main').innerHTML(), '');
  await context.close();
  const page = await browser.newPage();
  await page.goto(grid.url);
  await page.waitForFunction(() => document.querySelectorAll('#grid i').length === 90000);
  await page.close();
  grid.close();
});
