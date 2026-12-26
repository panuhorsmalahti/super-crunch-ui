// Written by hand against the DOM: the practical lower bound.
import { makeRows } from './data.js';

document.querySelector('#main').innerHTML = `<div class="container"><div class="jumbotron"><h1>vanilla</h1><div class="row">${[
  ['run', 'Create 1,000 rows'], ['runlots', 'Create 10,000 rows'], ['add', 'Append 1,000 rows'],
  ['update', 'Update every 10th row'], ['clear', 'Clear'], ['swaprows', 'Swap Rows'],
].map(([id, text]) => `<div class="col-sm-6 smallpad"><button type="button" class="btn btn-primary btn-block" id="${id}">${text}</button></div>`).join('')
}</div></div><table class="table table-hover table-striped test-data"><tbody id="tbody"></tbody></table></div>`;

const tbody = document.querySelector('#tbody');
const template = document.createElement('tr');
template.innerHTML = '<td class="col-md-1"> </td><td class="col-md-4"><a> </a></td><td class="col-md-1"><a><span class="glyphicon glyphicon-remove" aria-hidden="true"></span></a></td><td class="col-md-6"></td>';

let rows = [];
let selected = null;

function create(data) {
  const tr = template.cloneNode(true);
  const td1 = tr.firstChild;
  const a = td1.nextSibling.firstChild;
  const row = { id: data.id, label: data.label, tr, text: a.firstChild };
  td1.firstChild.data = data.id;
  row.text.data = data.label;
  tr.row = row;
  return row;
}
function append(count) {
  for (const data of makeRows(count)) {
    const row = create(data);
    rows.push(row);
    tbody.appendChild(row.tr);
  }
}
function clear() {
  tbody.textContent = '';
  rows = [];
  selected = null;
}
const actions = {
  run() { clear(); append(1000); },
  runlots() { clear(); append(10000); },
  add() { append(1000); },
  update() {
    for (let i = 0; i < rows.length; i += 10) rows[i].text.data = rows[i].label += ' !!!';
  },
  clear,
  swaprows() {
    if (rows.length <= 998) return;
    const a = rows[1], b = rows[998];
    const next = a.tr.nextSibling;
    tbody.insertBefore(a.tr, b.tr);
    tbody.insertBefore(b.tr, next);
    rows[1] = b;
    rows[998] = a;
  },
};
for (const [id, action] of Object.entries(actions)) document.querySelector(`#${id}`).addEventListener('click', action);
tbody.addEventListener('click', (e) => {
  const cell = e.target.closest('td');
  const row = cell?.parentNode.row;
  if (!row) return;
  if (cell.cellIndex === 1) {
    if (selected) selected.className = '';
    selected = row.tr;
    selected.className = 'danger';
  } else if (cell.cellIndex === 2 && e.target !== cell) {
    row.tr.remove();
    rows.splice(rows.indexOf(row), 1);
  }
});
