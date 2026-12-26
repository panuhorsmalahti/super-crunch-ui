// How soon a page shows its content, and how soon it works, on an empty cache.
//
//   painted  first contentful paint
//   ready    the grid of 300 x 300 boxes is there and changing it works
//
// The super-crunch-ui build ships its first screen as HTML. React and Solid can do the
// same with a server or a prerendering step, which these versions do not have.
// For a like-for-like comparison there is super-crunch-ui without it, too.
import { cp, mkdir, readFile, writeFile } from 'node:fs/promises';
import { cpus } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright';
import { serve } from '../bin/serve.mjs';
import { buildAll } from './build.mjs';

const VERSIONS = ['vanilla', 'super-crunch-ui', 'super-crunch-ui, not prerendered', 'solid', 'react'];
const CONDITIONS = {
  'this machine, no delay': {},
  'fast 4G, 4x slower CPU': { latency: 60, kbps: 9000, slowdown: 4 },
  'slow 4G, 4x slower CPU': { latency: 150, kbps: 1600, slowdown: 4 },
};
const ROUNDS = 7;

const out = await buildAll(['grid']);
const bare = join(out, 'grid', 'super-crunch-ui, not prerendered');
await cp(join(out, 'grid', 'super-crunch-ui'), bare, { recursive: true });
const page = await readFile(join(out, 'grid', 'super-crunch-ui', 'index.html'), 'utf8');
await writeFile(join(bare, 'index.html'), page.replace(/<div id="main">[\s\S]*(?=<\/div>\s*<script)/, '<div id="main">'));

const server = await serve(out);
const browser = await chromium.launch();
const samples = {};
for (let round = 0; round < ROUNDS; round++) {
  for (const [condition, { latency = 0, kbps, slowdown = 1 }] of Object.entries(CONDITIONS)) {
    for (let k = 0; k < VERSIONS.length; k++) {
      const name = VERSIONS[(k + round) % VERSIONS.length];
      const context = await browser.newContext({ viewport: { width: 1000, height: 1000 } });
      const page = await context.newPage();
      const cdp = await context.newCDPSession(page);
      await cdp.send('Network.enable');
      if (kbps) await cdp.send('Network.emulateNetworkConditions', { offline: false, latency, downloadThroughput: (kbps * 1000) / 8, uploadThroughput: (kbps * 1000) / 8 });
      await cdp.send('Emulation.setCPUThrottlingRate', { rate: slowdown });
      let bytes = 0;
      cdp.on('Network.loadingFinished', (e) => { bytes += e.encodedDataLength; });
      // The apps change boxes every frame, so the first change after the grid
      // exists proves that the code runs.
      await page.addInitScript(() => {
        window.ready_ = new Promise((done) => {
          new MutationObserver((records, observer) => {
            const live = records.some((r) => r.type === 'attributes' && r.target.parentNode?.id === 'grid');
            if (!live || document.querySelectorAll('#grid i').length !== 90000) return;
            observer.disconnect();
            done(performance.now());
          }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['class'] });
        });
      });
      await page.goto(`${server.url}grid/${encodeURIComponent(name)}/`);
      const ready = await page.evaluate(() => window.ready_);
      const painted = await page.evaluate(() => new Promise((done) => {
        new PerformanceObserver((list) => {
          const entry = list.getEntriesByName('first-contentful-paint')[0];
          if (entry) done(entry.startTime);
        }).observe({ type: 'paint', buffered: true });
      }));
      const entry = ((samples[condition] ??= {})[name] ??= { painted: [], ready: [], bytes: [] });
      entry.painted.push(painted);
      entry.ready.push(ready);
      entry.bytes.push(bytes);
      await context.close();
    }
  }
  process.stderr.write(`round ${round + 1}/${ROUNDS}\n`);
}
const version = browser.version();
await browser.close();
server.close();

const median = (list) => [...list].sort((a, b) => a - b)[list.length >> 1];
const summary = Object.entries(samples).map(([load, byName]) => ({
  load,
  ...Object.fromEntries(Object.entries(byName).map(([name, s]) => [name, { painted: median(s.painted), ready: median(s.ready), kB: median(s.bytes) / 1024 }])),
}));
for (const [kind, title] of [['painted', 'First contentful paint, median ms'], ['ready', 'Ready, median ms'], ['kB', 'Transferred, kB']]) {
  console.log(`\n### ${title}\n\n| conditions | ${VERSIONS.join(' | ')} |\n|---|${VERSIONS.map(() => '--:').join('|')}|`);
  for (const row of summary) console.log(`| ${row.load} | ${VERSIONS.map((n) => row[n][kind].toFixed(0)).join(' | ')} |`);
}
await mkdir(join(import.meta.dirname, 'results'), { recursive: true });
await writeFile(join(import.meta.dirname, 'results', 'load.json'), JSON.stringify({ browser: version, cpu: cpus()[0].model, date: new Date().toISOString(), summary }, null, 2));
