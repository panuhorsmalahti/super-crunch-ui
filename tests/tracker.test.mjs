import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { host, launch, open } from './helpers.mjs';

// The issue tracker of the benchmarks, with the verifier on: after every
// interaction the document has to match what wasm thinks it is.
let browser, server, page, errors;

before(async () => {
  server = await host('examples/tracker');
  browser = await launch();
  ({ page, errors } = await open(browser, `${server.url}?n=3000`));
});
after(async () => {
  await browser?.close();
  server?.close();
});

const clean = async () => {
  assert.deepEqual(await page.evaluate(() => window.app.verify()), []);
  assert.deepEqual(errors, []);
};
const column = (n) => page.locator(`#issues tbody td:nth-child(${n})`).allTextContents();
const titles = () => page.locator('#issues tbody .t').allTextContents();
const count = async () => Number((await page.textContent('#count')).split(' ')[0].replaceAll(',', ''));

test('search, filters and paging narrow the list', async () => {
  assert.equal(await page.textContent('#count'), '3,000 of 3,000 issues, 15,475 points');
  assert.equal(await page.locator('#issues tbody tr').count(), 100);
  assert.equal(await page.textContent('#page'), 'Page 1 of 30');
  assert.equal(await page.isDisabled('#prev'), true);

  await page.click('#next');
  assert.equal(await page.textContent('#page'), 'Page 2 of 30');
  assert.equal(await page.isDisabled('#prev'), false);
  await clean();

  await page.fill('#search', 'Login');
  const found = await count();
  assert.ok(found > 0 && found < 3000);
  assert.equal(await page.textContent('#page'), `Page 1 of ${Math.ceil(found / 100)}`);
  assert.ok((await titles()).every((t) => t.toLowerCase().includes('login')));

  await page.click('#statuses li:nth-child(3) button');
  assert.equal(await page.getAttribute('#statuses li:nth-child(3) button', 'aria-pressed'), 'true');
  assert.ok((await column(3)).every((s) => s === 'In progress'));
  // What a status would add is shown next to it, whether it is chosen or not.
  const facets = (await page.locator('#statuses .n').allTextContents()).map(Number);
  assert.equal(facets[2], await count());
  assert.equal(facets.reduce((a, b) => a + b), found);

  await page.selectOption('#assignee', '5');
  assert.ok((await column(5)).every((who) => who === 'DKDaniel Kim'));
  await page.selectOption('#priority', '1');
  assert.ok((await column(4)).every((p) => p === 'High'));
  await clean();

  await page.click('#reset');
  assert.equal(await count(), 3000);
  assert.equal(await page.inputValue('#search'), '');
  assert.equal(await page.inputValue('#assignee'), '-1');
  await clean();
});

test('sorting by a column, both ways', async () => {
  await page.click('button[data-sort=title]');
  assert.equal(await page.getAttribute('th:has(button[data-sort=title])', 'aria-sort'), 'ascending');
  let shown = await titles();
  assert.deepEqual(shown, [...shown].sort());
  await page.click('button[data-sort=title]');
  assert.equal(await page.getAttribute('th:has(button[data-sort=title])', 'aria-sort'), 'descending');
  shown = await titles();
  assert.deepEqual(shown, [...shown].sort().reverse());
  await page.click('button[data-sort=points]');
  const points = (await column(6)).map(Number);
  assert.deepEqual(points, [...points].sort((a, b) => a - b));
  assert.equal(await page.getAttribute('th:has(button[data-sort=title])', 'aria-sort'), 'none');
  await page.click('#reset');
  await clean();
});

test('the details panel edits the selected issue', async () => {
  const row = page.locator('#issues tbody tr').nth(4);
  const id = await row.locator('td.id').textContent();
  await row.click();
  assert.equal(await page.textContent('#details .id'), id);
  assert.equal(await page.inputValue('#title'), await row.locator('.t').textContent());
  assert.match(await page.getAttribute('.app', 'class'), /open/);
  assert.match(await row.getAttribute('class'), /selected/);
  await clean();

  // Another issue: the panel stays and shows the other one.
  const other = page.locator('#issues tbody tr').nth(7);
  await other.click();
  assert.equal(await page.textContent('#details .id'), await other.locator('td.id').textContent());
  assert.ok(!(await row.getAttribute('class')));
  await row.click();
  await clean();

  // Sorted by id, edits leave the row where it is.
  await page.click('button[data-sort=id]');
  const mine = page.locator('#issues tbody tr', { has: page.locator(`td.id:text-is("${id}")`) });
  await page.fill('#title', 'Renamed by the test');
  assert.equal(await page.inputValue('#title'), 'Renamed by the test');
  await page.fill('#search', 'renamed BY');
  assert.equal(await count(), 1);
  assert.equal(await mine.locator('.t').textContent(), 'Renamed by the test');

  await page.selectOption('#d-status', '4');
  assert.equal(await mine.locator('td:nth-child(3)').textContent(), 'Done');
  await page.selectOption('#d-priority', '0');
  assert.equal(await mine.locator('td:nth-child(4)').textContent(), 'Urgent');
  await page.selectOption('#d-assignee', '0');
  assert.equal(await mine.locator('td:nth-child(5)').textContent(), 'AKAino Korhonen');
  await page.selectOption('#d-points', '13');
  assert.equal(await mine.locator('td:nth-child(6)').textContent(), '13');
  await clean();

  const before = await mine.locator('.label').allTextContents();
  const security = page.locator('#d-labels label', { hasText: 'security' }).locator('input');
  await security.click();
  const after = await mine.locator('.label').allTextContents();
  assert.equal(after.includes('security'), !before.includes('security'));
  assert.equal(await security.isChecked(), after.includes('security'));
  await security.click();
  assert.deepEqual(await mine.locator('.label').allTextContents(), before);
  await clean();

  await page.click('#close');
  assert.equal(await page.locator('#details').count(), 0);
  assert.equal(await page.getAttribute('.app', 'class'), 'app');
  await page.click('#reset');
  await clean();
});

test('the board groups the same issues by status', async () => {
  await page.fill('#search', 'export');
  const found = await count();
  await page.click('#view-board');
  assert.equal(await page.locator('#issues').count(), 0);
  assert.equal(await page.locator('#board .col').count(), 5);
  const counts = (await page.locator('#board h2 small').allTextContents()).map(Number);
  assert.equal(counts.reduce((a, b) => a + b), found);
  for (let k = 0; k < 5; k++) assert.equal(await page.locator('#board .col').nth(k).locator('.card').count(), Math.min(25, counts[k]));
  assert.ok((await page.locator('#board .card h3').allTextContents()).every((t) => t.toLowerCase().includes('export')));

  // Moving a card to another status moves it to another column.
  const card = page.locator('#board .col').nth(0).locator('.card').first();
  const id = await card.locator('.id').textContent();
  await card.click();
  assert.match(await card.getAttribute('class'), /selected/);
  await page.selectOption('#d-status', '3');
  assert.equal(await page.locator('#board .col').nth(0).locator('.card .id', { hasText: new RegExp(`^${id}$`) }).count(), 0);
  assert.equal(await page.locator('#board .col').nth(3).locator('.card .id', { hasText: new RegExp(`^${id}$`) }).count(), 1);
  await clean();

  await page.click('#close');
  await page.click('#view-list');
  assert.equal(await page.locator('#board').count(), 0);
  assert.equal(await page.locator('#issues tbody tr').count(), Math.min(100, found));
  await page.click('#reset');
  await clean();
});

test('changes from the server, in bulk and live', async () => {
  await page.click('#tick');
  // The newest changes come first, and say so.
  assert.ok((await column(7)).slice(0, 50).every((when) => when === 'just now'));
  await clean();

  await page.fill('#search', 'login');
  const found = await count();
  await page.click('#bulk');
  assert.ok((await column(3)).every((status) => status === 'Done'));
  assert.equal(await count(), found);
  await page.fill('#search', '');
  await clean();

  await page.click('#live');
  assert.equal(await page.getAttribute('#live', 'aria-pressed'), 'true');
  await page.locator('#issues tbody tr').nth(2).click();
  await page.waitForTimeout(700);
  await page.click('#view-board');
  await page.waitForTimeout(500);
  await page.click('#live');
  assert.equal(await page.getAttribute('#live', 'aria-pressed'), 'false');
  await clean();
  const shown = await page.locator('#board .card .id').allTextContents();
  await page.waitForTimeout(300);
  assert.deepEqual(await page.locator('#board .card .id').allTextContents(), shown);

  await page.click('#view-list');
  await page.click('#close');
  await page.click('#reload');
  assert.equal(await page.textContent('#count'), '3,000 of 3,000 issues, 15,475 points');
  await clean();
});
