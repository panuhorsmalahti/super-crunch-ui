import { join, resolve } from 'node:path';
import * as playwright from 'playwright';
import { WebSocketServer } from 'ws';
import { build } from '../bin/build.mjs';
import { serve } from '../bin/serve.mjs';

const ROOT = resolve(import.meta.dirname, '..');

/** Build an app with verification on, or as for production, and serve it. */
export async function host(app, { dev = true, offline = false, singleFile = false, prerender } = {}) {
  const out = join(ROOT, 'target', 'browser-tests', `${app.replaceAll('/', '-')}-${dev ? 'dev' : 'release'}${offline ? '-offline' : ''}${singleFile ? '-single' : ''}`);
  await build(join(ROOT, app), { dev, offline, singleFile, prerender, out });
  const server = await serve(out, { handle });
  server.directory = out;
  new WebSocketServer({ server: server.server, path: '/socket' }).on('connection', (socket) => {
    socket.on('message', (data, binary) => socket.send(data, { binary }));
  });
  return server;
}

let aborted = 0;

/** Endpoints for the `web` checks. */
function handle(path, req, res) {
  switch (path) {
    case '/echo': {
      const chunks = [];
      req.on('data', (c) => chunks.push(c));
      req.on('end', () => {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ method: req.method, body: Buffer.concat(chunks).toString(), header: req.headers['x-test'] ?? null }));
      });
      return true;
    }
    case '/slow':
      res.write('one');
      setTimeout(() => res.end('two'), 50);
      return true;
    case '/never':
      res.on('close', () => aborted++);
      return true;
    case '/aborted':
      res.end(String(aborted));
      aborted = 0;
      return true;
  }
  return false;
}

const engine = process.env.BROWSER ?? 'chromium';
// Headless Chromium offers WebGPU only when asked to use the real GPU.
const GPU = process.platform === 'darwin' ? ['--use-angle=metal', '--enable-gpu'] : ['--enable-gpu'];
export const launch = () => playwright[engine].launch({ args: engine === 'chromium' ? ['--enable-unsafe-webgpu', ...GPU] : [] });

/** Open an app that records what the verifier finds. */
export async function open(browser, url) {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && /super-crunch-ui|panicked|does not match/.test(m.text()) && errors.push(m.text()));
  await page.goto(url);
  await page.waitForFunction(() => window.app);
  return { page, errors };
}
