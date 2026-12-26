// Shared by the JS versions of the grid: the header, and the same statistics
// as in examples/grid.
export function controls(name) {
  document.querySelector('#head').innerHTML = `<h1>${name}</h1><output id="fps"></output><span>fps</span><span id="stats"></span>
    <label>Changing per frame <input id="percent" type="range" min="1" max="100" value="10"> <span id="percent-out">10</span>%</label>
    <label>Grid <select id="size"><option value="50">50 x 50</option><option value="100">100 x 100</option><option value="150">150 x 150</option><option value="200">200 x 200</option><option value="300" selected>300 x 300</option></select></label>
    <button id="toggle">Pause</button>`;
}

/** Calls `step(percent)` every frame and `resize(size)` when asked to. */
export function drive({ step, resize }) {
  const $ = (id) => document.querySelector(`#${id}`);
  let percent = 10, running = true;
  let m = {};
  const reset = () => { m = { since: 0, frames: 0, work: 0, last: 0, worst: 0 }; };
  reset();
  $('percent').addEventListener('input', (e) => { percent = Number(e.target.value); $('percent-out').textContent = percent; });
  $('size').addEventListener('change', (e) => {
    document.querySelector('#grid').style.setProperty('--size', e.target.value);
    resize(Number(e.target.value));
  });
  $('toggle').addEventListener('click', () => { running = !running; $('toggle').textContent = running ? 'Pause' : 'Run'; reset(); });
  requestAnimationFrame(function frame() {
    requestAnimationFrame(frame);
    if (!running) return;
    const start = performance.now();
    step(percent);
    const work = performance.now() - start;
    if (m.last) m.worst = Math.max(m.worst, start - m.last);
    else m.since = start;
    m.last = start;
    m.frames++;
    m.work += work;
    const elapsed = start - m.since;
    if (elapsed >= 250) {
      $('fps').textContent = Math.round(((m.frames - 1) * 1000) / elapsed);
      $('stats').textContent = `update ${(m.work / m.frames).toFixed(2)} ms, worst frame ${m.worst.toFixed(1)} ms`;
      m = { since: start, last: start, frames: 1, work: 0, worst: 0 };
    }
  });
}
