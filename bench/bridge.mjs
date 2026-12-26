// What calls into browser APIs cost, next to the same calls made by JS.
import { chromium } from 'playwright';
import { join, resolve } from 'node:path';
import { mkdir, writeFile } from 'node:fs/promises';
import { build } from '../bin/build.mjs';
import { serve } from '../bin/serve.mjs';

const ROOT = resolve(import.meta.dirname, '..');
const server = await serve(await build(join(ROOT, 'examples', 'media'), { out: join(ROOT, 'target', 'bench-media') }));
const browser = await chromium.launch();
const page = await browser.newPage();
await page.goto(server.url);
await page.waitForFunction(() => window.app);
const js = await page.evaluate(() => {
  const context = document.createElement('canvas').getContext('2d');
  const time = (f) => {
    for (let k = 0; k < 3; k++) f();
    const start = performance.now();
    f();
    return performance.now() - start;
  };
  let sum = 0;
  const read = time(() => { for (let i = 0; i < 100_000; i++) sum += Math.abs(-1.5); });
  const call = time(() => { for (let i = 0; i < 100_000; i++) context.moveTo(i, 1); });
  return { read: read * 10, call: call * 10, sum };
});
const samples = [];
for (let i = 0; i < 7; i++) {
  await page.click('#measure');
  await page.waitForTimeout(150);
  samples.push((await page.locator('#cost').textContent()).match(/\d+/g).map(Number));
}
const median = (k) => samples.map((s) => s[k]).sort((a, b) => a - b)[samples.length >> 1];
const result = { js: { withResult: js.read, noResult: js.call }, wasm: { withResult: median(0), noResult: median(1), queued: median(2) } };
console.log(`nanoseconds per call   from JS   from wasm   queued in wasm
Math.abs(1.5)          ${js.read.toFixed(0).padStart(7)}   ${String(median(0)).padStart(9)}
context.moveTo(x, y)   ${js.call.toFixed(0).padStart(7)}   ${String(median(1)).padStart(9)}   ${String(median(2)).padStart(14)}`);
await mkdir(join(import.meta.dirname, 'results'), { recursive: true });
await writeFile(join(import.meta.dirname, 'results', 'bridge.json'), JSON.stringify(result, null, 2));
await browser.close();
server.close();
