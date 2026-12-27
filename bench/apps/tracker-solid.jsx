// The issue tracker in Solid, written the way a careful Solid app is: signals
// for state, memos for derived data, and the visible issues reconciled into a
// store, so that an issue that changes updates its row instead of replacing it.
import { For, Index, Show, batch, createComputed, createEffect, createMemo, createSelector, createSignal, onCleanup } from 'solid-js';
import { createStore, reconcile } from 'solid-js/store';
import { render } from 'solid-js/web';
import {
  COLUMNS, DEFAULT_SORT, INITIALS, LABELS, NOW, PAGE, PEOPLE, POINTS, PRIORITIES, STATUSES,
  activity, ago, boardColumns, closeAll, description, edit, fmt, generate, issueCount, labelsOf, match, searchTerms, sortIssues, tick,
} from './tracker-model.js';

const COUNT = issueCount();
const TICK_SEED = 7;

/** A list of issues as a store: rows keep their identity while the issue with their id changes. */
function keyed(source) {
  const [list, setList] = createStore([]);
  createComputed(() => setList(reconcile(source(), { key: 'id' })));
  return list;
}

const Options = (props) => props.names.map((name, i) => <option value={i}>{name}</option>);
const Chips = (props) => <For each={labelsOf(props.labels)}>{(l) => <span class={`label l${l.index}`}>{l.name}</span>}</For>;

function App() {
  const [issues, setIssues] = createSignal(generate(COUNT));
  const [now, setNow] = createSignal(NOW);
  let seed = TICK_SEED;
  const [query, setQuery] = createSignal('');
  const [statuses, setStatuses] = createSignal(0);
  const [priority, setPriority] = createSignal(-1);
  const [assignee, setAssignee] = createSignal(-1);
  const [sort, setSort] = createSignal(DEFAULT_SORT);
  const [page, setPage] = createSignal(0);
  const [selected, setSelected] = createSignal(0);
  const [board, setBoard] = createSignal(false);
  const [live, setLive] = createSignal(false);

  const sorted = createMemo(() => sortIssues(issues(), sort()));
  const terms = createMemo(() => searchTerms(query()));
  const result = createMemo(() => match(sorted(), terms(), statuses(), priority(), assignee()));
  const pages = createMemo(() => Math.max(1, Math.ceil(result().matched.length / PAGE)));
  const currentPage = createMemo(() => Math.min(page(), pages() - 1));
  const current = createMemo(() => (selected() ? issues()[selected() - 1] : null));
  const isSelected = createSelector(selected);

  const filter = (set) => (value) => batch(() => {
    set(value);
    setPage(0);
  });
  const reset = () => batch(() => {
    setQuery('');
    setStatuses(0);
    setPriority(-1);
    setAssignee(-1);
    setSort(DEFAULT_SORT);
    setPage(0);
  });
  const sortBy = (column) => batch(() => {
    setSort((s) => ({ column, desc: s.column === column && !s.desc }));
    setPage(0);
  });
  const change = (id, patch) => setIssues((all) => edit(all, id, patch));
  const runTick = () => batch(() => {
    setNow((n) => n + 1);
    const next = tick(issues(), seed, now());
    seed = next.seed;
    setIssues(next.issues);
  });
  const closeMatching = () => batch(() => {
    setNow((n) => n + 1);
    setIssues((all) => closeAll(all, result().matched, now()));
  });
  const reload = () => batch(() => {
    setIssues(generate(COUNT));
    setNow(NOW);
    seed = TICK_SEED;
  });
  createEffect(() => {
    if (!live()) return;
    const timer = setInterval(runTick, 100);
    onCleanup(() => clearInterval(timer));
  });

  const Row = (props) => {
    const issue = props.issue;
    return (
      <tr classList={{ selected: isSelected(issue.id) }} onClick={[setSelected, issue.id]}>
        <td class="id">{`TRK-${issue.id}`}</td>
        <td class="title"><span class="t">{issue.title}</span><Chips labels={issue.labels} /></td>
        <td><span class={`status s${issue.status}`}>{STATUSES[issue.status]}</span></td>
        <td><span class={`prio p${issue.priority}`}>{PRIORITIES[issue.priority]}</span></td>
        <td class="who"><span class={`avatar a${issue.assignee % 8}`}>{INITIALS[issue.assignee]}</span>{PEOPLE[issue.assignee]}</td>
        <td class="num">{issue.points}</td>
        <td class="when">{ago(now(), issue.updated)}</td>
      </tr>
    );
  };

  const List = () => {
    const rows = keyed(() => result().matched.slice(currentPage() * PAGE, (currentPage() + 1) * PAGE));
    return (
      <>
        <table id="issues">
          <thead>
            <tr>
              {COLUMNS.map(([column, label]) => (
                <th aria-sort={sort().column !== column ? 'none' : sort().desc ? 'descending' : 'ascending'}>
                  <button class="sort" data-sort={column} onClick={[sortBy, column]}>{label}</button>
                </th>
              ))}
            </tr>
          </thead>
          <tbody><For each={rows}>{(issue) => <Row issue={issue} />}</For></tbody>
        </table>
        <nav class="pager">
          <button id="prev" disabled={currentPage() === 0} onClick={() => setPage(currentPage() - 1)}>Previous</button>
          <span id="page">{`Page ${currentPage() + 1} of ${pages()}`}</span>
          <button id="next" disabled={currentPage() + 1 >= pages()} onClick={() => setPage(currentPage() + 1)}>Next</button>
        </nav>
      </>
    );
  };

  const Card = (props) => {
    const issue = props.issue;
    return (
      <li class="card" classList={{ selected: isSelected(issue.id) }} onClick={[setSelected, issue.id]}>
        <h3>{issue.title}</h3>
        <p class="meta">
          <span class="id">{`TRK-${issue.id}`}</span>
          <span class={`prio p${issue.priority}`}>{PRIORITIES[issue.priority]}</span>
          <span class={`avatar a${issue.assignee % 8}`}>{INITIALS[issue.assignee]}</span>
        </p>
        <p class="labels"><Chips labels={issue.labels} /></p>
      </li>
    );
  };

  const Board = () => {
    const columns = createMemo(() => boardColumns(result().matched));
    return (
      <div id="board">
        {STATUSES.map((name, status) => {
          const cards = keyed(() => columns()[status].cards);
          return (
            <section class="col">
              <h2><span class={`dot s${status}`} /><span class="name">{name}</span><small>{fmt(columns()[status].count)}</small></h2>
              <ol><For each={cards}>{(issue) => <Card issue={issue} />}</For></ol>
            </section>
          );
        })}
      </div>
    );
  };

  const Details = () => {
    // The panel stays while the selection moves from one issue to another.
    const issue = createMemo((last) => current() ?? last);
    const comments = createMemo(() => activity(issue()));
    const set = (field) => (e) => change(issue().id, { [field]: Number(e.currentTarget.value) });
    return (
      <aside id="details">
        <header>
          <span class="id">{`TRK-${issue().id}`}</span>
          <button id="close" aria-label="Close" onClick={() => setSelected(0)}>×</button>
        </header>
        <input id="title" value={issue().title} onInput={(e) => change(issue().id, { title: e.currentTarget.value })} />
        <div class="fields">
          <label><span>Status</span>
            <select id="d-status" value={issue().status} onChange={set('status')}><Options names={STATUSES} /></select>
          </label>
          <label><span>Priority</span>
            <select id="d-priority" value={issue().priority} onChange={set('priority')}><Options names={PRIORITIES} /></select>
          </label>
          <label><span>Assignee</span>
            <select id="d-assignee" value={issue().assignee} onChange={set('assignee')}><Options names={PEOPLE} /></select>
          </label>
          <label><span>Points</span>
            <select id="d-points" value={issue().points} onChange={set('points')}>
              {POINTS.map((p) => <option value={p}>{p}</option>)}
            </select>
          </label>
        </div>
        <fieldset id="d-labels">
          <legend>Labels</legend>
          {LABELS.map((name, k) => (
            <label>
              <input type="checkbox" checked={(issue().labels & (1 << k)) !== 0} onInput={() => change(issue().id, { labels: issue().labels ^ (1 << k) })} />
              <span class={`label l${k}`}>{name}</span>
            </label>
          ))}
        </fieldset>
        <p class="description">{description(issue())}</p>
        <h3><span>Activity</span><small>{comments().length}</small></h3>
        <ol class="activity">
          <Index each={comments()}>{(c) => (
            <li>
              <span class={`avatar a${c().author % 8}`}>{INITIALS[c().author]}</span>
              <b>{PEOPLE[c().author]}</b>
              <time>{ago(now(), c().at)}</time>
              <p>{c().text}</p>
            </li>
          )}</Index>
        </ol>
      </aside>
    );
  };

  return (
    <div class={current() ? 'app open' : 'app'}>
      <header class="top">
        <h1>Tracker <small>Solid</small></h1>
        <input id="search" type="search" placeholder="Search issues" value={query()} onInput={(e) => filter(setQuery)(e.currentTarget.value)} />
        <span id="count">{`${fmt(result().matched.length)} of ${fmt(issues().length)} issues, ${fmt(result().points)} points`}</span>
        <span class="views">
          <button id="view-list" aria-pressed={!board()} onClick={() => setBoard(false)}>List</button>
          <button id="view-board" aria-pressed={board()} onClick={() => setBoard(true)}>Board</button>
        </span>
        <button id="live" aria-pressed={live()} onClick={() => setLive((l) => !l)}>Live</button>
        <button id="tick" onClick={runTick}>Tick</button>
        <button id="bulk" onClick={closeMatching}>Close matching</button>
        <button id="reload" onClick={reload}>Reload data</button>
      </header>
      <aside class="filters">
        <h2>Status</h2>
        <ul id="statuses">
          {STATUSES.map((name, status) => (
            <li>
              <button class="facet" aria-pressed={(statuses() & (1 << status)) !== 0} onClick={() => filter(setStatuses)(statuses() ^ (1 << status))}>
                <span class={`dot s${status}`} />
                <span class="name">{name}</span>
                <span class="n">{fmt(result().facets[status])}</span>
              </button>
            </li>
          ))}
        </ul>
        <h2>Priority</h2>
        <select id="priority" value={priority()} onChange={(e) => filter(setPriority)(Number(e.currentTarget.value))}>
          <option value="-1">Any priority</option>
          <Options names={PRIORITIES} />
        </select>
        <h2>Assignee</h2>
        <select id="assignee" value={assignee()} onChange={(e) => filter(setAssignee)(Number(e.currentTarget.value))}>
          <option value="-1">Anyone</option>
          <Options names={PEOPLE} />
        </select>
        <button id="reset" onClick={reset}>Reset filters</button>
      </aside>
      <main><Show when={board()} fallback={<List />}><Board /></Show></main>
      <Show when={current()}><Details /></Show>
    </div>
  );
}

render(App, document.querySelector('#main'));
