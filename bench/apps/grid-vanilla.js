import { random } from './data.js';
import { controls, drive } from './grid-ui.js';

controls('vanilla');
const next = random();
const grid = document.querySelector('#grid');
let cells = [];
function resize(size) {
  grid.textContent = '';
  cells = Array.from({ length: size * size }, () => {
    const el = document.createElement('i');
    const on = (next() & 1) === 0;
    if (on) el.classList.add('on');
    grid.appendChild(el);
    return { el, on };
  });
}
resize(300);
drive({
  resize,
  step(percent) {
    for (let n = Math.floor((cells.length * percent) / 100); n > 0; n--) {
      const cell = cells[next() % cells.length];
      cell.on = !cell.on;
      cell.el.className = cell.on ? 'on' : '';
    }
  },
});
