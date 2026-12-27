import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { join, resolve } from 'node:path';
import { after, before, test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { launch } from './helpers.mjs';

const ROOT = resolve(import.meta.dirname, '..');
const url = (path) => pathToFileURL(join(ROOT, 'site', path)).href;
let browser;

before(async () => {
  execFileSync('node', [join(ROOT, 'tools', 'site.mjs')], { stdio: 'ignore' });
  browser = await launch();
});
after(() => browser?.close());

/** Opens a page from disk; `finish` fails on errors and on any request beyond files. */
async function open(path) {
  const page = await browser.newPage({ viewport: { width: 1100, height: 900 } });
  const problems = [];
  page.on('pageerror', (e) => problems.push(e.message));
  page.on('request', (r) => /^https?:/.test(r.url()) && problems.push(r.url()));
  await page.goto(url(path));
  return { page, finish: async () => { await page.close(); assert.deepEqual(problems, []); } };
}

for (const framework of ['super-crunch-ui', 'react', 'solid', 'vanilla']) {
  test(`${framework}: grid and table work from disk`, async () => {
    const grid = await open(`grid/${framework}/index.html`);
    await grid.page.waitForFunction(() => Number(document.querySelector('#fps')?.textContent) > 0);
    assert.equal(await grid.page.locator('#grid i').count(), 90_000);
    await grid.page.selectOption('#size', '50');
    await grid.page.waitForFunction(() => document.querySelectorAll('#grid i').length === 2500);
    await grid.finish();

    const rows = await open(`rows/${framework}/index.html`);
    if (framework === 'super-crunch-ui') await rows.page.waitForFunction(() => window.app);
    await rows.page.click('#run');
    await rows.page.waitForFunction(() => document.querySelectorAll('#tbody tr').length === 1000);
    await rows.finish();
  });
}

for (const framework of ['super-crunch-ui', 'react', 'solid']) {
  test(`${framework}: the tracker works from disk`, async () => {
    const { page, finish } = await open(`tracker/${framework}/index.html`);
    if (framework === 'super-crunch-ui') await page.waitForFunction(() => window.app);
    await page.locator('#issues tbody tr').first().waitFor();
    await page.click('#next');
    assert.equal(await page.textContent('#page'), 'Page 2 of 200');
    await page.fill('#search', 'login mobile');
    assert.match(await page.textContent('#count'), /^77 of 20,000 issues/);
    await finish();
  });
}

test('the examples work from disk', async () => {
  const board = await open('board/index.html');
  await board.page.waitForFunction(() => window.app);
  assert.ok((await board.page.locator('.card').count()) > 0);
  await board.finish();
  const media = await open('media/index.html');
  await media.page.waitForFunction(() => document.querySelector('#gl-status')?.textContent);
  await media.finish();
});

test('the comparison page switches versions', async () => {
  const { page, finish } = await open('compare.html');
  const inner = page.frameLocator('#frame');
  await inner.locator('#search').waitFor();
  assert.equal(await page.getByText('Plain JavaScript').isVisible(), false);
  await page.getByText('Grid').click();
  await inner.locator('#fps').waitFor();
  await page.getByText('React, tuned').click();
  await inner.locator('h1', { hasText: 'React (tuned)' }).waitFor();
  await page.getByText('React', { exact: true }).click();
  await inner.locator('h1', { hasText: /^React$/ }).waitFor();
  await page.getByText('Table').click();
  await inner.locator('#run').waitFor();
  assert.match(page.url(), /#rows\/react$/);
  await page.getByText('Plain JavaScript').click();
  await inner.locator('#run').waitFor();
  await page.getByText('Tracker').click();
  await inner.locator('#search').waitFor();
  assert.match(page.url(), /#tracker\/super-crunch-ui$/);
  await finish();
});

test('all links lead somewhere', async () => {
  const { page, finish } = await open('index.html');
  const links = await page.locator('a').evaluateAll((all) => all.map((a) => a.href));
  assert.ok(links.length > 8);
  for (const link of links) await page.goto(link);
  await finish();
});
