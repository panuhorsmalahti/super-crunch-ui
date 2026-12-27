// The issue tracker in React, written the way a careful React app is: one
// reducer, derived data in useMemo, memoized components, rows keyed by id.
import { memo, useEffect, useMemo, useReducer } from 'react';
import { createRoot } from 'react-dom/client';
import {
  COLUMNS, DEFAULT_SORT, INITIALS, LABELS, NOW, PAGE, PEOPLE, POINTS, PRIORITIES, STATUSES,
  activity, ago, boardColumns, closeAll, description, edit, fmt, generate, issueCount, labelsOf, match, searchTerms, sortIssues, tick,
} from './tracker-model.js';

const COUNT = issueCount();
const TICK_SEED = 7;

const init = () => ({
  issues: generate(COUNT), now: NOW, seed: TICK_SEED,
  query: '', statuses: 0, priority: -1, assignee: -1, sort: DEFAULT_SORT, page: 0,
  selected: 0, board: false, live: false,
});

function reducer(state, action) {
  switch (action.type) {
    case 'query': return { ...state, query: action.value, page: 0 };
    case 'status': return { ...state, statuses: state.statuses ^ (1 << action.status), page: 0 };
    case 'priority': return { ...state, priority: action.value, page: 0 };
    case 'assignee': return { ...state, assignee: action.value, page: 0 };
    case 'reset': return { ...state, query: '', statuses: 0, priority: -1, assignee: -1, sort: DEFAULT_SORT, page: 0 };
    case 'sort': return { ...state, sort: { column: action.column, desc: state.sort.column === action.column && !state.sort.desc }, page: 0 };
    case 'page': return { ...state, page: action.page };
    case 'select': return { ...state, selected: action.id };
    case 'board': return { ...state, board: action.value };
    case 'live': return { ...state, live: !state.live };
    case 'tick': {
      const now = state.now + 1;
      return { ...state, now, ...tick(state.issues, state.seed, now) };
    }
    case 'bulk': {
      const now = state.now + 1;
      return { ...state, now, issues: closeAll(state.issues, action.matched, now) };
    }
    case 'reload': return { ...state, issues: generate(COUNT), now: NOW, seed: TICK_SEED };
    case 'edit': return { ...state, issues: edit(state.issues, action.id, action.patch) };
    default: return state;
  }
}

const Options = ({ names }) => names.map((name, i) => <option key={i} value={i}>{name}</option>);
const Chips = ({ labels }) => labelsOf(labels).map((l) => <span key={l.index} className={`label l${l.index}`}>{l.name}</span>);

const Header = memo(function Header({ query, count, board, live, matched, dispatch }) {
  return (
    <header className="top">
      <h1>Tracker <small>React</small></h1>
      <input id="search" type="search" placeholder="Search issues" value={query} onChange={(e) => dispatch({ type: 'query', value: e.target.value })} />
      <span id="count">{count}</span>
      <span className="views">
        <button id="view-list" aria-pressed={!board} onClick={() => dispatch({ type: 'board', value: false })}>List</button>
        <button id="view-board" aria-pressed={board} onClick={() => dispatch({ type: 'board', value: true })}>Board</button>
      </span>
      <button id="live" aria-pressed={live} onClick={() => dispatch({ type: 'live' })}>Live</button>
      <button id="tick" onClick={() => dispatch({ type: 'tick' })}>Tick</button>
      <button id="bulk" onClick={() => dispatch({ type: 'bulk', matched })}>Close matching</button>
      <button id="reload" onClick={() => dispatch({ type: 'reload' })}>Reload data</button>
    </header>
  );
});

const Filters = memo(function Filters({ facets, statuses, priority, assignee, dispatch }) {
  return (
    <aside className="filters">
      <h2>Status</h2>
      <ul id="statuses">
        {STATUSES.map((name, status) => (
          <li key={status}>
            <button className="facet" aria-pressed={(statuses & (1 << status)) !== 0} onClick={() => dispatch({ type: 'status', status })}>
              <span className={`dot s${status}`} />
              <span className="name">{name}</span>
              <span className="n">{fmt(facets[status])}</span>
            </button>
          </li>
        ))}
      </ul>
      <h2>Priority</h2>
      <select id="priority" value={priority} onChange={(e) => dispatch({ type: 'priority', value: Number(e.target.value) })}>
        <option value="-1">Any priority</option>
        <Options names={PRIORITIES} />
      </select>
      <h2>Assignee</h2>
      <select id="assignee" value={assignee} onChange={(e) => dispatch({ type: 'assignee', value: Number(e.target.value) })}>
        <option value="-1">Anyone</option>
        <Options names={PEOPLE} />
      </select>
      <button id="reset" onClick={() => dispatch({ type: 'reset' })}>Reset filters</button>
    </aside>
  );
});

const Row = memo(function Row({ issue, selected, now, dispatch }) {
  return (
    <tr className={selected ? 'selected' : undefined} onClick={() => dispatch({ type: 'select', id: issue.id })}>
      <td className="id">{`TRK-${issue.id}`}</td>
      <td className="title"><span className="t">{issue.title}</span><Chips labels={issue.labels} /></td>
      <td><span className={`status s${issue.status}`}>{STATUSES[issue.status]}</span></td>
      <td><span className={`prio p${issue.priority}`}>{PRIORITIES[issue.priority]}</span></td>
      <td className="who"><span className={`avatar a${issue.assignee % 8}`}>{INITIALS[issue.assignee]}</span>{PEOPLE[issue.assignee]}</td>
      <td className="num">{issue.points}</td>
      <td className="when">{ago(now, issue.updated)}</td>
    </tr>
  );
});

const List = memo(function List({ rows, sort, page, pages, selected, now, dispatch }) {
  return (
    <>
      <table id="issues">
        <thead>
          <tr>
            {COLUMNS.map(([column, label]) => (
              <th key={column} aria-sort={sort.column !== column ? 'none' : sort.desc ? 'descending' : 'ascending'}>
                <button className="sort" data-sort={column} onClick={() => dispatch({ type: 'sort', column })}>{label}</button>
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((issue) => <Row key={issue.id} issue={issue} selected={issue.id === selected} now={now} dispatch={dispatch} />)}
        </tbody>
      </table>
      <nav className="pager">
        <button id="prev" disabled={page === 0} onClick={() => dispatch({ type: 'page', page: page - 1 })}>Previous</button>
        <span id="page">{`Page ${page + 1} of ${pages}`}</span>
        <button id="next" disabled={page + 1 >= pages} onClick={() => dispatch({ type: 'page', page: page + 1 })}>Next</button>
      </nav>
    </>
  );
});

const Card = memo(function Card({ issue, selected, dispatch }) {
  return (
    <li className={selected ? 'card selected' : 'card'} onClick={() => dispatch({ type: 'select', id: issue.id })}>
      <h3>{issue.title}</h3>
      <p className="meta">
        <span className="id">{`TRK-${issue.id}`}</span>
        <span className={`prio p${issue.priority}`}>{PRIORITIES[issue.priority]}</span>
        <span className={`avatar a${issue.assignee % 8}`}>{INITIALS[issue.assignee]}</span>
      </p>
      <p className="labels"><Chips labels={issue.labels} /></p>
    </li>
  );
});

const Board = memo(function Board({ matched, selected, dispatch }) {
  const columns = useMemo(() => boardColumns(matched), [matched]);
  return (
    <div id="board">
      {columns.map((column, status) => (
        <section className="col" key={status}>
          <h2><span className={`dot s${status}`} /><span className="name">{STATUSES[status]}</span><small>{fmt(column.count)}</small></h2>
          <ol>{column.cards.map((issue) => <Card key={issue.id} issue={issue} selected={issue.id === selected} dispatch={dispatch} />)}</ol>
        </section>
      ))}
    </div>
  );
});

const Details = memo(function Details({ issue, now, dispatch }) {
  const change = (patch) => dispatch({ type: 'edit', id: issue.id, patch });
  const comments = useMemo(() => activity(issue), [issue.id, issue.comments]);
  return (
    <aside id="details">
      <header>
        <span className="id">{`TRK-${issue.id}`}</span>
        <button id="close" aria-label="Close" onClick={() => dispatch({ type: 'select', id: 0 })}>×</button>
      </header>
      <input id="title" value={issue.title} onChange={(e) => change({ title: e.target.value })} />
      <div className="fields">
        <label><span>Status</span>
          <select id="d-status" value={issue.status} onChange={(e) => change({ status: Number(e.target.value) })}><Options names={STATUSES} /></select>
        </label>
        <label><span>Priority</span>
          <select id="d-priority" value={issue.priority} onChange={(e) => change({ priority: Number(e.target.value) })}><Options names={PRIORITIES} /></select>
        </label>
        <label><span>Assignee</span>
          <select id="d-assignee" value={issue.assignee} onChange={(e) => change({ assignee: Number(e.target.value) })}><Options names={PEOPLE} /></select>
        </label>
        <label><span>Points</span>
          <select id="d-points" value={issue.points} onChange={(e) => change({ points: Number(e.target.value) })}>
            {POINTS.map((p) => <option key={p} value={p}>{p}</option>)}
          </select>
        </label>
      </div>
      <fieldset id="d-labels">
        <legend>Labels</legend>
        {LABELS.map((name, k) => (
          <label key={k}>
            <input type="checkbox" checked={(issue.labels & (1 << k)) !== 0} onChange={() => change({ labels: issue.labels ^ (1 << k) })} />
            <span className={`label l${k}`}>{name}</span>
          </label>
        ))}
      </fieldset>
      <p className="description">{description(issue)}</p>
      <h3><span>Activity</span><small>{comments.length}</small></h3>
      <ol className="activity">
        {comments.map((c) => (
          <li key={c.key}>
            <span className={`avatar a${c.author % 8}`}>{INITIALS[c.author]}</span>
            <b>{PEOPLE[c.author]}</b>
            <time>{ago(now, c.at)}</time>
            <p>{c.text}</p>
          </li>
        ))}
      </ol>
    </aside>
  );
});

function App() {
  const [state, dispatch] = useReducer(reducer, null, init);
  const { issues, now, query, statuses, priority, assignee, sort, selected, board, live } = state;
  const sorted = useMemo(() => sortIssues(issues, sort), [issues, sort]);
  const terms = useMemo(() => searchTerms(query), [query]);
  const result = useMemo(() => match(sorted, terms, statuses, priority, assignee), [sorted, terms, statuses, priority, assignee]);
  const { matched, facets, points } = result;
  const pages = Math.max(1, Math.ceil(matched.length / PAGE));
  const page = Math.min(state.page, pages - 1);
  const rows = useMemo(() => matched.slice(page * PAGE, (page + 1) * PAGE), [matched, page]);
  const current = selected ? issues[selected - 1] : null;
  useEffect(() => {
    if (!live) return undefined;
    const timer = setInterval(() => dispatch({ type: 'tick' }), 100);
    return () => clearInterval(timer);
  }, [live]);
  return (
    <div className={current ? 'app open' : 'app'}>
      <Header query={query} count={`${fmt(matched.length)} of ${fmt(issues.length)} issues, ${fmt(points)} points`} board={board} live={live} matched={matched} dispatch={dispatch} />
      <Filters facets={facets} statuses={statuses} priority={priority} assignee={assignee} dispatch={dispatch} />
      <main>
        {board
          ? <Board matched={matched} selected={selected} dispatch={dispatch} />
          : <List rows={rows} sort={sort} page={page} pages={pages} selected={selected} now={now} dispatch={dispatch} />}
      </main>
      {current && <Details issue={current} now={now} dispatch={dispatch} />}
    </div>
  );
}

createRoot(document.querySelector('#main')).render(<App />);
