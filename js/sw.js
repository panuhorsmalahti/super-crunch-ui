// Template for the service worker of `super-crunch-ui build --offline`, which fills in
// VERSION and FILES. RUST is true if the app has a `service_worker!` handler.
import { run } from './super-crunch-ui/index.js';

const VERSION = '__VERSION__';
const FILES = ['__FILES__'];
const RUST = '__RUST__';

const PREFIX = `super-crunch-ui:${registration.scope}:`;
const CACHE = PREFIX + VERSION;

addEventListener('install', (event) => {
  // Bypass the HTTP cache, which may still hold files of the last version.
  const requests = FILES.map((file) => new Request(file, { cache: 'reload' }));
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(requests)).then(() => skipWaiting()));
});

addEventListener('activate', (event) => {
  event.waitUntil((async () => {
    for (const name of await caches.keys()) {
      if (name.startsWith(PREFIX) && name !== CACHE) await caches.delete(name);
    }
    await clients.claim();
  })());
});

let handler; // started when first needed: the browser stops idle workers
const startHandler = async () => {
  const response = (await caches.match('./app.wasm', { cacheName: CACHE })) ?? (await fetch('./app.wasm'));
  await run(response, { entry: 'ww_service_worker' });
  return globalThis.__superCrunchFetch;
};

async function respond(request) {
  if (RUST) {
    try {
      const response = await (await (handler ??= startHandler()))(request);
      if (response) return response;
    } catch (error) {
      console.error(error); // still answer from the cache
    }
  }
  if (request.method !== 'GET') return fetch(request);
  const cache = await caches.open(CACHE);
  const cached = await cache.match(request, { ignoreSearch: request.mode === 'navigate' });
  if (cached) return cached;
  try {
    return await fetch(request);
  } catch (error) {
    // Offline. Any address of the app is served by its one page.
    const page = request.mode === 'navigate' && (await cache.match('./index.html'));
    if (page) return page;
    throw error;
  }
}

addEventListener('fetch', (event) => {
  if (new URL(event.request.url).origin === location.origin) event.respondWith(respond(event.request));
});
