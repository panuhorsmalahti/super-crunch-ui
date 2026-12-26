import { memo, useReducer } from 'react';
import { createRoot } from 'react-dom/client';
import { makeRows } from './data.js';

const initial = { data: [], selected: 0 };

function reducer({ data, selected }, action) {
  switch (action.type) {
    case 'run': return { data: makeRows(1000), selected: 0 };
    case 'runlots': return { data: makeRows(10000), selected: 0 };
    case 'add': return { data: data.concat(makeRows(1000)), selected };
    case 'update': {
      const next = data.slice();
      for (let i = 0; i < next.length; i += 10) next[i] = { id: next[i].id, label: `${next[i].label} !!!` };
      return { data: next, selected };
    }
    case 'clear': return initial;
    case 'swaprows': {
      if (data.length <= 998) return { data, selected };
      const next = data.slice();
      [next[1], next[998]] = [next[998], next[1]];
      return { data: next, selected };
    }
    case 'remove': return { data: data.filter((r) => r.id !== action.id), selected };
    case 'select': return { data, selected: action.id };
  }
}

const Row = memo(({ item, selected, dispatch }) => (
  <tr className={selected ? 'danger' : ''}>
    <td className="col-md-1">{item.id}</td>
    <td className="col-md-4"><a onClick={() => dispatch({ type: 'select', id: item.id })}>{item.label}</a></td>
    <td className="col-md-1">
      <a onClick={() => dispatch({ type: 'remove', id: item.id })}>
        <span className="glyphicon glyphicon-remove" aria-hidden="true" />
      </a>
    </td>
    <td className="col-md-6" />
  </tr>
));

const Button = memo(({ id, text, dispatch }) => (
  <div className="col-sm-6 smallpad">
    <button type="button" className="btn btn-primary btn-block" id={id} onClick={() => dispatch({ type: id })}>{text}</button>
  </div>
));

function App() {
  const [{ data, selected }, dispatch] = useReducer(reducer, initial);
  return (
    <div className="container">
      <div className="jumbotron">
        <h1>React</h1>
        <div className="row">
          <Button id="run" text="Create 1,000 rows" dispatch={dispatch} />
          <Button id="runlots" text="Create 10,000 rows" dispatch={dispatch} />
          <Button id="add" text="Append 1,000 rows" dispatch={dispatch} />
          <Button id="update" text="Update every 10th row" dispatch={dispatch} />
          <Button id="clear" text="Clear" dispatch={dispatch} />
          <Button id="swaprows" text="Swap Rows" dispatch={dispatch} />
        </div>
      </div>
      <table className="table table-hover table-striped test-data">
        <tbody id="tbody">
          {data.map((item) => <Row key={item.id} item={item} selected={selected === item.id} dispatch={dispatch} />)}
        </tbody>
      </table>
    </div>
  );
}

createRoot(document.querySelector('#main')).render(<App />);
