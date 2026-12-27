//! An issue tracker over 20,000 issues: search, filters, sorting, paging, a
//! board, a details panel with editing, and simulated updates from a server.
//!
//! It is the realistic benchmark: `bench/apps/tracker-react.jsx` and
//! `tracker-solid.jsx` are the same app, and `npm run bench:tracker` times the
//! same interactions in all three.

mod model;

use model::*;
use super_crunch_ui::*;

const TICK_SEED: u32 = 7;
const DOTS: [&str; 5] = ["dot s0", "dot s1", "dot s2", "dot s3", "dot s4"];
const STATUS_CLASSES: [&str; 5] = ["status s0", "status s1", "status s2", "status s3", "status s4"];
const PRIORITY_CLASSES: [&str; 4] = ["prio p0", "prio p1", "prio p2", "prio p3"];
const AVATARS: [&str; 8] = ["avatar a0", "avatar a1", "avatar a2", "avatar a3", "avatar a4", "avatar a5", "avatar a6", "avatar a7"];
const LABEL_CLASSES: [&str; 10] =
    ["label l0", "label l1", "label l2", "label l3", "label l4", "label l5", "label l6", "label l7", "label l8", "label l9"];

/// How many issues to work with: `?n=50000` in the address, or 20,000.
fn issue_count() -> usize {
    let location = js::global().get("location").ok().and_then(|l| l.object().ok());
    let search = location.and_then(|l| l.get_as::<String>("search").ok()).unwrap_or_default();
    let n = search.trim_start_matches('?').split('&').find_map(|pair| pair.strip_prefix("n=")?.parse().ok());
    n.filter(|&n| n > 0).unwrap_or(20_000)
}

#[derive(Clone, Copy)]
struct Store {
    count: usize,
    issues: Signal<Vec<Issue>>,
    now: Signal<u32>,
    random: Signal<Random>,
    query: Signal<String>,
    statuses: Signal<u8>,
    priority: Signal<Option<u8>>,
    assignee: Signal<Option<u8>>,
    sort: Signal<Sort>,
    page: Signal<usize>,
    selected: Signal<Option<u32>>,
    board: Signal<bool>,
    live: Signal<bool>,
    /// What passes the filters, in display order.
    matched: Memo<Matched>,
    pages: Memo<usize>,
    /// The page shown: `page`, unless the list has become too short for it.
    current_page: Memo<usize>,
}

impl Store {
    fn new(count: usize) -> Self {
        let issues = signal(generate(count));
        let query = signal(String::new());
        let statuses = signal(0);
        let priority = signal(None);
        let assignee = signal(None);
        let sort = signal(DEFAULT_SORT);
        let page = signal(0);
        let sorted = memo(move || issues.with(|all| sort_issues(all, sort.get())));
        let matched = memo(move || {
            let terms = query.with(|q| search_terms(q));
            let filters =
                Filters { terms: &terms, statuses: statuses.get(), priority: priority.get(), assignee: assignee.get() };
            issues.with(|all| sorted.with(|order| matching(all, order, &filters)))
        });
        let pages = memo(move || matched.with(|m| m.order.len().div_ceil(PAGE).max(1)));
        let current_page = memo(move || page.get().min(pages.get() - 1));
        Store {
            count,
            issues,
            now: signal(NOW),
            random: signal(Random(TICK_SEED)),
            query,
            statuses,
            priority,
            assignee,
            sort,
            page,
            selected: signal(None),
            board: signal(false),
            live: signal(false),
            matched,
            pages,
            current_page,
        }
    }

    /// Change a filter and go back to the first page.
    fn filter<T: PartialEq + 'static>(self, filter: Signal<T>, value: T) {
        filter.set(value);
        self.page.set(0);
    }

    fn reset(self) {
        self.query.set(String::new());
        self.statuses.set(0);
        self.priority.set(None);
        self.assignee.set(None);
        self.sort.set(DEFAULT_SORT);
        self.page.set(0);
    }

    fn sort_by(self, column: Column) {
        let sort = self.sort.peek();
        self.sort.set(Sort { column, desc: sort.column == column && !sort.desc });
        self.page.set(0);
    }

    fn edit(self, id: u32, change: impl FnOnce(&mut Issue)) {
        self.issues.update(|all| {
            if let Some(issue) = all.get_mut(id as usize - 1) {
                change(issue);
            }
        });
    }

    fn tick(self) {
        let now = self.now.peek() + 1;
        self.now.set(now);
        let mut random = self.random.peek();
        self.issues.update(|all| tick(all, &mut random, now));
        self.random.set(random);
    }

    fn close_matching(self) {
        let now = self.now.peek() + 1;
        self.now.set(now);
        let order = self.matched.with(|m| m.order.clone());
        self.issues.update(|all| {
            for index in order {
                let issue = &mut all[index as usize];
                if issue.status != DONE {
                    issue.status = DONE;
                    issue.updated = now;
                }
            }
        });
    }

    /// As if everything had been fetched again.
    fn reload(self) {
        self.issues.update(|all| *all = generate(self.count));
        self.now.set(NOW);
        self.random.set(Random(TICK_SEED));
    }
}

fn options(names: &[&'static str]) -> Vec<View> {
    names.iter().enumerate().map(|(i, &name)| view! { <option value={i as u32}>{name}</option> }).collect()
}

fn chips(labels: u16) -> Vec<View> {
    labels_of(labels).map(|k| view! { <span class={LABEL_CLASSES[k]}>{LABELS[k]}</span> }).collect()
}

fn facet(store: Store, status: usize) -> View {
    let bit = 1 << status;
    view! {
        <li>
            <button class="facet" aria-pressed={move || store.statuses.get() & bit != 0}
                on:click={move |_| store.filter(store.statuses, store.statuses.peek() ^ bit)}>
                <span class={DOTS[status]}/>
                <span class="name">{STATUSES[status]}</span>
                <span class="n">{move || fmt(store.matched.with(|m| m.facets[status] as usize))}</span>
            </button>
        </li>
    }
}

fn sort_header(store: Store, column: Column, id: &'static str, label: &'static str) -> View {
    let state = move || match store.sort.get() {
        sort if sort.column != column => "none",
        sort if sort.desc => "descending",
        _ => "ascending",
    };
    view! {
        <th aria-sort={state}><button class="sort" data-sort={id} on:click={move |_| store.sort_by(column)}>{label}</button></th>
    }
}

fn row(store: Store, is_selected: Selector<u32>, issue: ReadSignal<Issue>) -> View {
    let id = issue.with(|i| i.id);
    let labels = memo(move || issue.with(|i| i.labels));
    view! {
        <tr class:selected={move || is_selected.is(&id)} on:click={move |_| store.selected.set(Some(id))}>
            <td class="id">{format!("TRK-{id}")}</td>
            <td class="title"><span class="t">{move || issue.with(|i| i.title.clone())}</span>{move || chips(labels.get())}</td>
            <td><span class={move || issue.with(|i| STATUS_CLASSES[i.status as usize])}>{move || issue.with(|i| STATUSES[i.status as usize])}</span></td>
            <td><span class={move || issue.with(|i| PRIORITY_CLASSES[i.priority as usize])}>{move || issue.with(|i| PRIORITIES[i.priority as usize])}</span></td>
            <td class="who">
                <span class={move || issue.with(|i| AVATARS[i.assignee as usize % 8])}>{move || issue.with(|i| INITIALS[i.assignee as usize])}</span>
                {move || issue.with(|i| PEOPLE[i.assignee as usize])}
            </td>
            <td class="num">{move || issue.with(|i| i.points)}</td>
            <td class="when">{move || ago(store.now.get(), issue.with(|i| i.updated))}</td>
        </tr>
    }
}

fn list(store: Store) -> View {
    let is_selected = selector(move || store.selected.get());
    let rows = memo(move || {
        let start = store.current_page.get() * PAGE;
        store.issues.with(|all| {
            store.matched.with(|m| m.order.iter().skip(start).take(PAGE).map(|&i| all[i as usize].clone()).collect::<Vec<_>>())
        })
    });
    let turn = move |by: isize| store.page.set(store.current_page.peek().saturating_add_signed(by));
    view! {
        <table id="issues">
            <thead><tr>{COLUMNS.iter().map(|&(column, id, label)| sort_header(store, column, id, label)).collect::<Vec<_>>()}</tr></thead>
            <tbody>{each(rows, |i| i.id, move |issue| row(store, is_selected.clone(), issue))}</tbody>
        </table>
        <nav class="pager">
            <button id="prev" disabled={move || store.current_page.get() == 0} on:click={move |_| turn(-1)}>"Previous"</button>
            <span id="page">{move || format!("Page {} of {}", store.current_page.get() + 1, store.pages.get())}</span>
            <button id="next" disabled={move || store.current_page.get() + 1 >= store.pages.get()} on:click={move |_| turn(1)}>"Next"</button>
        </nav>
    }
}

fn card(store: Store, is_selected: Selector<u32>, issue: ReadSignal<Issue>) -> View {
    let id = issue.with(|i| i.id);
    let labels = memo(move || issue.with(|i| i.labels));
    view! {
        <li class="card" class:selected={move || is_selected.is(&id)} on:click={move |_| store.selected.set(Some(id))}>
            <h3>{move || issue.with(|i| i.title.clone())}</h3>
            <p class="meta">
                <span class="id">{format!("TRK-{id}")}</span>
                <span class={move || issue.with(|i| PRIORITY_CLASSES[i.priority as usize])}>{move || issue.with(|i| PRIORITIES[i.priority as usize])}</span>
                <span class={move || issue.with(|i| AVATARS[i.assignee as usize % 8])}>{move || issue.with(|i| INITIALS[i.assignee as usize])}</span>
            </p>
            <p class="labels">{move || chips(labels.get())}</p>
        </li>
    }
}

fn board(store: Store) -> View {
    let is_selected = selector(move || store.selected.get());
    let columns = memo(move || store.issues.with(|all| store.matched.with(|m| board_columns(all, &m.order))));
    let column = |status: usize| {
        let is_selected = is_selected.clone();
        view! {
            <section class="col">
                <h2>
                    <span class={DOTS[status]}/>
                    <span class="name">{STATUSES[status]}</span>
                    <small>{move || fmt(columns.with(|c| c[status].count as usize))}</small>
                </h2>
                <ol>{each(move || columns.with(|c| c[status].cards.clone()), |i| i.id, move |issue| card(store, is_selected.clone(), issue))}</ol>
            </section>
        }
    };
    view! { <div id="board">{(0..STATUSES.len()).map(column).collect::<Vec<_>>()}</div> }
}

fn comment(store: Store, comment: ReadSignal<Comment>) -> View {
    view! {
        <li>
            <span class={move || comment.with(|c| AVATARS[c.author % 8])}>{move || comment.with(|c| INITIALS[c.author])}</span>
            <b>{move || comment.with(|c| PEOPLE[c.author])}</b>
            <time>{move || ago(store.now.get(), comment.with(|c| c.at))}</time>
            <p>{move || comment.with(|c| c.text)}</p>
        </li>
    }
}

/// The panel for the selected issue. It stays while the selection moves from
/// one issue to another, so `issue` changes under it.
fn details(store: Store, issue: Memo<Issue>) -> View {
    let id = move || issue.with(|i| i.id);
    let labels = memo(move || issue.with(|i| i.labels));
    let comments = memo(move || issue.with(activity));
    let number = |e: &Event| e.value().parse::<u8>().unwrap_or(0);
    view! {
        <aside id="details">
            <header>
                <span class="id">{move || format!("TRK-{}", id())}</span>
                <button id="close" aria-label="Close" on:click={move |_| store.selected.set(None)}>"\u{d7}"</button>
            </header>
            <input id="title" value={move || issue.with(|i| i.title.clone())} on:input={move |e| store.edit(id(), |i| i.set_title(e.value()))}/>
            <div class="fields">
                <label><span>"Status"</span>
                    <select id="d-status" value={move || issue.with(|i| i.status)} on:change={move |e| store.edit(id(), |i| i.status = number(e))}>
                        {options(&STATUSES)}
                    </select>
                </label>
                <label><span>"Priority"</span>
                    <select id="d-priority" value={move || issue.with(|i| i.priority)} on:change={move |e| store.edit(id(), |i| i.priority = number(e))}>
                        {options(&PRIORITIES)}
                    </select>
                </label>
                <label><span>"Assignee"</span>
                    <select id="d-assignee" value={move || issue.with(|i| i.assignee)} on:change={move |e| store.edit(id(), |i| i.assignee = number(e))}>
                        {options(&PEOPLE)}
                    </select>
                </label>
                <label><span>"Points"</span>
                    <select id="d-points" value={move || issue.with(|i| i.points)} on:change={move |e| store.edit(id(), |i| i.points = number(e))}>
                        {POINTS.iter().map(|&p| view! { <option value={p}>{p}</option> }).collect::<Vec<_>>()}
                    </select>
                </label>
            </div>
            <fieldset id="d-labels">
                <legend>"Labels"</legend>
                {(0..LABELS.len()).map(|k| view! {
                    <label>
                        <input type="checkbox" checked={move || labels.get() & (1 << k) != 0} on:input={move |_| store.edit(id(), |i| i.labels ^= 1 << k)}/>
                        <span class={LABEL_CLASSES[k]}>{LABELS[k]}</span>
                    </label>
                }).collect::<Vec<_>>()}
            </fieldset>
            <p class="description">{move || issue.with(description)}</p>
            <h3><span>"Activity"</span><small>{move || comments.with(Vec::len)}</small></h3>
            <ol class="activity">{each(comments, |c| c.key, move |c| comment(store, c))}</ol>
        </aside>
    }
}

fn app() -> View {
    let store = Store::new(issue_count());
    let open = memo(move || store.selected.get().is_some());
    let current = memo(move || {
        let id = store.selected.get().unwrap_or(0) as usize;
        store.issues.with(|all| all.get(id.wrapping_sub(1)).cloned()).unwrap_or_default()
    });
    effect(move || {
        if store.live.get() {
            // Belongs to this run of the effect, and stops with it.
            set_interval(100.0, move || store.tick());
        }
    });
    let count = move || {
        let total = store.issues.with(Vec::len);
        store.matched.with(|m| format!("{} of {} issues, {} points", fmt(m.order.len()), fmt(total), fmt(m.points as usize)))
    };
    view! {
        <div class={move || if open.get() { "app open" } else { "app" }}>
            <header class="top">
                <h1>"Tracker " <small>"super-crunch-ui"</small></h1>
                <input id="search" type="search" placeholder="Search issues" value={store.query}
                    on:input={move |e| store.filter(store.query, e.value().to_string())}/>
                <span id="count">{count}</span>
                <span class="views">
                    <button id="view-list" aria-pressed={move || !store.board.get()} on:click={move |_| store.board.set(false)}>"List"</button>
                    <button id="view-board" aria-pressed={store.board} on:click={move |_| store.board.set(true)}>"Board"</button>
                </span>
                <button id="live" aria-pressed={store.live} on:click={move |_| store.live.set(!store.live.peek())}>"Live"</button>
                <button id="tick" on:click={move |_| store.tick()}>"Tick"</button>
                <button id="bulk" on:click={move |_| store.close_matching()}>"Close matching"</button>
                <button id="reload" on:click={move |_| store.reload()}>"Reload data"</button>
            </header>
            <aside class="filters">
                <h2>"Status"</h2>
                <ul id="statuses">{(0..STATUSES.len()).map(|s| facet(store, s)).collect::<Vec<_>>()}</ul>
                <h2>"Priority"</h2>
                <select id="priority" value={move || store.priority.get().map_or(-1, i32::from)}
                    on:change={move |e| store.filter(store.priority, e.value().parse().ok())}>
                    <option value="-1">"Any priority"</option>
                    {options(&PRIORITIES)}
                </select>
                <h2>"Assignee"</h2>
                <select id="assignee" value={move || store.assignee.get().map_or(-1, i32::from)}
                    on:change={move |e| store.filter(store.assignee, e.value().parse().ok())}>
                    <option value="-1">"Anyone"</option>
                    {options(&PEOPLE)}
                </select>
                <button id="reset" on:click={move |_| store.reset()}>"Reset filters"</button>
            </aside>
            <main>{show_or(move || store.board.get(), move || board(store), move || list(store))}</main>
            {show(move || open.get(), move || details(store, current))}
        </div>
    }
}

app!(app);
