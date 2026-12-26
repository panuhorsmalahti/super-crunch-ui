import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, resolve, sep } from 'node:path';
import { promisify } from 'node:util';
import { brotliCompress } from 'node:zlib';

const compress = promisify(brotliCompress);
const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json',
  '.svg': 'image/svg+xml',
  '.wasm': 'application/wasm', // streaming compilation insists on this
};
const RELOAD = `<script>new EventSource('/__reload').onmessage = () => location.reload()</script>`;

/** A static file server for local use. `handle` may answer a request first. */
export async function serve(root, { port = 0, liveReload = false, handle } = {}) {
  const clients = new Set();
  const compressed = new Map();
  const server = createServer(async (req, res) => {
    let path = decodeURIComponent(new URL(req.url, 'http://localhost').pathname);
    if (handle?.(path, req, res)) return;
    if (liveReload && path === '/__reload') {
      res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-store' });
      res.write(':\n\n');
      clients.add(res);
      req.on('close', () => clients.delete(res));
      return;
    }
    if (path.endsWith('/')) path += 'index.html';
    const file = resolve(root, `.${path}`);
    if (!file.startsWith(resolve(root) + sep)) return res.writeHead(403).end();
    let body;
    try {
      body = await readFile(file);
    } catch {
      return res.writeHead(404).end('Not found');
    }
    const headers = {
      'content-type': TYPES[extname(file)] ?? 'application/octet-stream',
      'cache-control': 'no-cache',
      // Cross-origin isolation makes performance.now() precise to 5 µs.
      'cross-origin-opener-policy': 'same-origin',
      'cross-origin-embedder-policy': 'require-corp',
    };
    if (liveReload) {
      if (extname(file) === '.html') body = Buffer.concat([body, Buffer.from(RELOAD)]);
    } else if (/\bbr\b/.test(req.headers['accept-encoding'] ?? '')) {
      const key = `${file}:${body.length}:${body.subarray(0, 4096).toString('latin1')}`;
      if (!compressed.has(key)) compressed.set(key, await compress(body));
      body = compressed.get(key);
      headers['content-encoding'] = 'br';
    }
    res.writeHead(200, headers).end(body);
  });
  await new Promise((done, fail) => server.once('error', fail).listen(port, '127.0.0.1', done));
  return {
    server,
    url: `http://localhost:${server.address().port}/`,
    reload: () => clients.forEach((c) => c.write('data: reload\n\n')),
    close: () => {
      clients.forEach((c) => c.end());
      server.closeAllConnections();
      server.close();
    },
  };
}
