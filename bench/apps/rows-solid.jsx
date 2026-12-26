import { batch, createSelector, createSignal, For } from 'solid-js';
import { render } from 'solid-js/web';
import { makeRows } from './data.js';

const build = (count) => makeRows(count).map(({ id, label }) => {
  const [get, set] = createSignal(label);
  return { id, label: get, setLabel: set };
});

const Button = (props) => (
  <div class="col-sm-6 smallpad">
    <button type="button" class="btn btn-primary btn-block" id={props.id} onClick={props.onClick}>{props.text}</button>
  </div>
);

function App() {
  const [data, setData] = createSignal([]);
  const [selected, setSelected] = createSignal(null);
  const isSelected = createSelector(selected);
  return (
    <div class="container">
      <div class="jumbotron">
        <h1>Solid</h1>
        <div class="row">
          <Button id="run" text="Create 1,000 rows" onClick={() => setData(build(1000))} />
          <Button id="runlots" text="Create 10,000 rows" onClick={() => setData(build(10000))} />
          <Button id="add" text="Append 1,000 rows" onClick={() => setData((d) => [...d, ...build(1000)])} />
          <Button id="update" text="Update every 10th row" onClick={() => batch(() => {
            for (let i = 0, d = data(); i < d.length; i += 10) d[i].setLabel((l) => `${l} !!!`);
          })} />
          <Button id="clear" text="Clear" onClick={() => setData([])} />
          <Button id="swaprows" text="Swap Rows" onClick={() => {
            const d = data().slice();
            if (d.length > 998) {
              [d[1], d[998]] = [d[998], d[1]];
              setData(d);
            }
          }} />
        </div>
      </div>
      <table class="table table-hover table-striped test-data">
        <tbody id="tbody">
          <For each={data()}>{(row) => (
            <tr class={isSelected(row.id) ? 'danger' : ''}>
              <td class="col-md-1" textContent={row.id} />
              <td class="col-md-4"><a onClick={[setSelected, row.id]} textContent={row.label()} /></td>
              <td class="col-md-1">
                <a onClick={() => setData((d) => d.filter((r) => r !== row))}>
                  <span class="glyphicon glyphicon-remove" aria-hidden="true" />
                </a>
              </td>
              <td class="col-md-6" />
            </tr>
          )}</For>
        </tbody>
      </table>
    </div>
  );
}

render(App, document.querySelector('#main'));
