import { batch, createSignal, For } from 'solid-js';
import { render } from 'solid-js/web';
import { random } from './data.js';
import { controls, drive } from './grid-ui.js';

controls('Solid');
const next = random();
const make = (size) => Array.from({ length: size * size }, () => createSignal((next() & 1) === 0));
const [cells, setCells] = createSignal(make(300));
render(() => <For each={cells()}>{([on]) => <i classList={{ on: on() }} />}</For>, document.querySelector('#grid'));
drive({
  resize: (size) => setCells(make(size)),
  step(percent) {
    batch(() => {
      const list = cells();
      for (let n = Math.floor((list.length * percent) / 100); n > 0; n--) list[next() % list.length][1]((on) => !on);
    });
  },
});
