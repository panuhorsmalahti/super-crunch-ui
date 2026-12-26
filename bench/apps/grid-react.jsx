// Two versions. `state` keeps the grid in one array in a parent, the way React
// code is usually written. `tuned` gives every cell its own state and updates
// the cells directly, the fastest arrangement React allows.
import { memo, useLayoutEffect, useState } from 'react';
import { flushSync } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { random } from './data.js';
import { controls, drive } from './grid-ui.js';

const tuned = new URLSearchParams(location.search).has('tuned');
controls(tuned ? 'React (tuned)' : 'React');
const next = random();
const make = (size) => Array.from({ length: size * size }, () => (next() & 1) === 0);
const root = createRoot(document.querySelector('#grid'));

if (tuned) {
  let setters = [];
  let generation = 0; // new keys, so that every cell registers its setter again
  const Cell = memo(({ index, initial }) => {
    const [on, set] = useState(initial);
    useLayoutEffect(() => { setters[index] = set; }, [index]);
    return <i className={on ? 'on' : undefined} />;
  });
  const resize = (size) => {
    setters = [];
    generation++;
    flushSync(() => root.render(make(size).map((on, i) => <Cell key={`${generation}:${i}`} index={i} initial={on} />)));
  };
  resize(300);
  drive({
    resize,
    step(percent) {
      flushSync(() => {
        for (let n = Math.floor((setters.length * percent) / 100); n > 0; n--) setters[next() % setters.length]((on) => !on);
      });
    },
  });
} else {
  const Cell = memo(({ on }) => <i className={on ? 'on' : undefined} />);
  let setCells;
  function Grid() {
    const [cells, set] = useState(() => make(300));
    setCells = set;
    return cells.map((on, i) => <Cell key={i} on={on} />);
  }
  flushSync(() => root.render(<Grid />));
  drive({
    resize: (size) => flushSync(() => setCells(make(size))),
    step(percent) {
      flushSync(() => setCells((cells) => {
        const copy = cells.slice();
        for (let n = Math.floor((copy.length * percent) / 100); n > 0; n--) {
          const i = next() % copy.length;
          copy[i] = !copy[i];
        }
        return copy;
      }));
    },
  });
}
