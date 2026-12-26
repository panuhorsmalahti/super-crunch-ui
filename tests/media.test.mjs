import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { host, launch, open } from './helpers.mjs';

let browser, server, page, errors;

before(async () => {
  server = await host('examples/media');
  browser = await launch();
  ({ page, errors } = await open(browser, server.url));
});
after(async () => {
  await browser?.close();
  server?.close();
});

const text = (id) => page.locator(`#${id}`).textContent();
/** Number of distinct colors in a picture of the element. */
const colors = async (id) => {
  const image = (await page.locator(`#${id}`).screenshot({ caret: 'initial' })).toString('base64');
  return page.evaluate(async (data) => {
    const img = new Image();
    img.src = `data:image/png;base64,${data}`;
    await img.decode();
    const context = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height }).getContext('2d');
    context.drawImage(img, 0, 0);
    return new Set(new Uint32Array(context.getImageData(0, 0, img.width, img.height).data.buffer)).size;
  }, image);
};

test('canvas 2D, batched and not', async () => {
  await page.waitForTimeout(300);
  assert.ok((await colors('canvas-2d')) > 1);
  await page.waitForFunction(() => /[1-9].* ms per frame/.test(document.body.textContent));
  await page.getByLabel('Batch the calls').click();
  await page.waitForTimeout(100);
  assert.ok((await colors('canvas-2d')) > 1);
});

test('WebGL draws', async () => {
  assert.equal(await text('gl-status'), '50000 particles');
  assert.ok((await colors('canvas-gl')) > 50);
});

test('WebGPU draws, or says why not', async (t) => {
  await page.waitForFunction(() => document.querySelector('#gpu-status').textContent !== 'starting');
  const status = await text('gpu-status');
  t.diagnostic(status);
  if (status.startsWith('NotSupported')) return;
  assert.equal(status, '50000 particles');
  assert.ok((await colors('canvas-gpu')) > 50);
});

test('audio plays and stops', async () => {
  await page.click('#tone');
  assert.match(await text('audio-status'), /^playing at \d+ Hz/);
  await page.click('#tone');
  assert.equal(await text('audio-status'), 'silent');
});

test('video plays a stream', async () => {
  await page.click('#film');
  await page.waitForFunction(() => document.querySelector('#video-status').textContent !== 'stopped');
  assert.equal(await text('video-status'), 'playing 640 x 400');
});

test('call costs, for the record', async (t) => {
  await page.click('#measure');
  await page.waitForFunction(() => document.querySelector('#cost').textContent);
  t.diagnostic(await text('cost'));
  assert.deepEqual(errors, []);
});
