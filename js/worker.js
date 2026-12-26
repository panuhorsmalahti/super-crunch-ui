// Runs one function of the app's module in a worker. See `web::Worker`.
import { run } from './index.js';

const early = [];
let started = false;

addEventListener('message', async function start(event) {
  // Messages sent while the module is starting are delivered afterwards.
  if (started) return void early.push(event.data);
  started = true;
  const { module, entry } = event.data;
  await run(module, { entry: 'ww_worker', arg: entry });
  removeEventListener('message', start);
  for (const data of early) dispatchEvent(new MessageEvent('message', { data }));
});
