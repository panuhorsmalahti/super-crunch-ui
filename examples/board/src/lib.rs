//! A task board. It exists to exercise the framework: nested keyed lists, rows
//! that move between lists, inline editing, undo, derived state, SVG, timers.

mod model;

use model::{Board, COLUMNS, Task};
use super_crunch_ui::*;

#[derive(Clone, Copy)]
struct Store {
    board: Signal<Board>,
    past: Signal<Vec<Board>>,
    future: Signal<Vec<Board>>,
    query: Signal<String>,
    only_open: Signal<bool>,
    editing: Signal<Option<u32>>,
    dragged: Signal<Option<u32>>,
}

impl Store {
    fn new() -> Self {
        Store {
            board: signal(Board::sample()),
            past: signal(Vec::new()),
            future: signal(Vec::new()),
            query: signal(String::new()),
            only_open: signal(false),
            editing: signal(None),
            dragged: signal(None),
        }
    }

    /// Every change to the board goes through here, so all of them can be undone.
    fn change<R>(self, f: impl FnOnce(&mut Board) -> R) {
        let before = self.board.peek();
        self.board.update(f);
        if self.board.with(|b| *b != before) {
            self.past.update(|p| {
                p.push(before);
                if p.len() > 100 {
                    p.remove(0);
                }
            });
            self.future.set(Vec::new());
        }
    }

    fn undo(self) {
        if let Some(board) = self.past.update(Vec::pop) {
            self.future.update(|f| f.push(self.board.peek()));
            self.board.set(board);
        }
    }

    fn redo(self) {
        if let Some(board) = self.future.update(Vec::pop) {
            self.past.update(|p| p.push(self.board.peek()));
            self.board.set(board);
        }
    }

    fn visible(self, column: usize) -> Vec<Task> {
        let query = self.query.with(|q| q.trim().to_lowercase());
        let only_open = self.only_open.get();
        self.board.with(|b| {
            b.tasks
                .iter()
                .filter(|t| t.column == column)
                .filter(|t| query.is_empty() || t.title.to_lowercase().contains(&query) || t.tags.iter().any(|t| t.contains(&query)))
                .filter(|t| !only_open || t.steps.iter().any(|s| !s.done) || t.steps.is_empty())
                .cloned()
                .collect()
        })
    }
}

fn title(store: Store, id: u32, task: ReadSignal<Task>) -> impl Child {
    show_or(
        move || store.editing.get() == Some(id),
        move || {
            let draft = signal(task.with(|t| t.title.clone()));
            let input = node_ref();
            let commit = move || {
                if store.editing.peek() == Some(id) {
                    store.editing.set(None);
                    let title = draft.peek().trim().to_string();
                    if !title.is_empty() {
                        store.change(|b| b.with_task(id, |t| t.title = title));
                    }
                }
            };
            let view = view! {
                <input class="title" ref={input} bind:value={draft}
                    on:blur={move |_| commit()}
                    on:keydown={move |e| match e.key() {
                        "Enter" => commit(),
                        "Escape" => store.editing.set(None),
                        _ => {}
                    }}/>
            };
            input.focus_and_select();
            view
        },
        move || {
            view! {
                <h3 class="title" title="Double-click to rename" on:dblclick={move |_| store.editing.set(Some(id))}>
                    {move || task.with(|t| t.title.clone())}
                </h3>
            }
        },
    )
}

/// How many steps are done, as a ring.
fn ring(task: ReadSignal<Task>) -> View {
    let progress = memo(move || {
        task.with(|t| (t.steps.iter().filter(|s| s.done).count(), t.steps.len()))
    });
    let dash = move || {
        let (done, all) = progress.get();
        format!("{:.1} 100", if all == 0 { 0.0 } else { done as f64 / all as f64 * 100.0 })
    };
    view! {
        <svg class="ring" viewBox="0 0 36 36" role="img" aria-label={move || format!("{} of {} done", progress.get().0, progress.get().1)}>
            <circle cx="18" cy="18" r="15.9"/>
            <circle class="value" cx="18" cy="18" r="15.9" pathLength="100" stroke-dasharray={dash}/>
            <text x="18" y="22">{move || format!("{}/{}", progress.get().0, progress.get().1)}</text>
        </svg>
    }
}

fn card(store: Store, task: ReadSignal<Task>) -> View {
    let id = task.with(|t| t.id);
    let steps = move || task.with(|t| t.steps.clone());
    let tags = move || task.with(|t| t.tags.clone());
    let shift = move |by: isize| store.change(|b| b.shift_column(id, by));
    let new_step = signal(String::new());
    view! {
        <li class="card" draggable="true" class:dragged={move || store.dragged.get() == Some(id)} class:urgent={move || task.with(|t| t.urgent)}
            on:dragstart={move |_| store.dragged.set(Some(id))}
            on:dragend={move |_| store.dragged.set(None)}
            on:dragover={|e| e.prevent_default()}
            on:drop={move |e| {
                e.prevent_default();
                e.stop_propagation();
                if let Some(moved) = store.dragged.peek() {
                    store.change(|b| b.place_before(moved, id));
                }
                store.dragged.set(None);
            }}>
            <div class="top">{ring(task)} {title(store, id, task)}</div>
            <p class="tags">{each(tags, |t| t.clone(), |t| view! { <span>"#" {t}</span> })}</p>
            <ul class="steps">
                {each(steps, |s| s.id, move |step| {
                    let step_id = step.with(|s| s.id);
                    view! {
                        <li class:done={move || step.with(|s| s.done)}>
                            <label>
                                <input type="checkbox" checked={move || step.with(|s| s.done)}
                                    on:input={move |e| store.change(|b| b.with_step(id, step_id, |s| s.done = e.checked()))}/>
                                {move || step.with(|s| s.text.clone())}
                            </label>
                        </li>
                    }
                })}
            </ul>
            <form on:submit={move |e| {
                e.prevent_default();
                let text = new_step.peek().trim().to_string();
                if !text.is_empty() {
                    store.change(|b| b.add_step(id, text));
                    new_step.set(String::new());
                }
            }}>
                <input class="add-step" placeholder="Add a step" bind:value={new_step}/>
            </form>
            <div class="actions">
                <button aria-label="Move left" disabled={move || task.with(|t| t.column == 0)} on:click={move |_| shift(-1)}>"\u{2190}"</button>
                <button aria-label="Move right" disabled={move || task.with(|t| t.column + 1 == COLUMNS.len())} on:click={move |_| shift(1)}>"\u{2192}"</button>
                <button class="flag" aria-pressed={move || task.with(|t| t.urgent)} on:click={move |_| store.change(|b| b.with_task(id, |t| t.urgent = !t.urgent))}>"Urgent"</button>
                <button class="remove" on:click={move |_| store.change(|b| b.tasks.retain(|t| t.id != id))}>"Delete"</button>
            </div>
        </li>
    }
}

fn column(store: Store, index: usize) -> View {
    let tasks = memo(move || store.visible(index));
    let draft = signal(String::new());
    view! {
        <section class="column" on:dragover={|e| e.prevent_default()} on:drop={move |e| {
            e.prevent_default();
            if let Some(moved) = store.dragged.peek() {
                store.change(|b| b.move_to_end(moved, index));
            }
            store.dragged.set(None);
        }}>
            <h2>{COLUMNS[index]} " " <small>{move || tasks.with(Vec::len)}</small></h2>
            <ol>{each(tasks, |t| t.id, move |task| card(store, task))}</ol>
            {show(move || tasks.with(Vec::is_empty), || view! { <p class="empty">"Nothing here"</p> })}
            <form on:submit={move |e| {
                e.prevent_default();
                let title = draft.peek().trim().to_string();
                if !title.is_empty() {
                    store.change(|b| b.add_task(index, title));
                    draft.set(String::new());
                }
            }}>
                <input class="add-task" placeholder="Add a task" bind:value={draft}/>
            </form>
        </section>
    }
}

/// Makes random changes at high speed, for as long as it is shown.
fn chaos(store: Store) -> View {
    let steps = signal(0u32);
    let seed = signal(0x9E37_79B9u32);
    set_interval(16.0, move || {
        let mut next = || {
            seed.update(|s| {
                *s ^= *s << 13;
                *s ^= *s >> 17;
                *s ^= *s << 5;
                *s
            })
        };
        match next() % 24 {
            0 => store.undo(),
            1 => store.redo(),
            2 => store.only_open.set(next() % 3 == 0),
            3 => store.query.set(["", "", "a", "design", "zzz"][next() as usize % 5].into()),
            4 => {
                let pick = next() as usize;
                store.editing.set(store.board.with(|b| b.tasks.get(pick % (b.tasks.len() + 1)).map(|t| t.id)));
            }
            _ => store.change(|b| b.random_change(&mut next)),
        }
        steps.update(|s| *s += 1);
    });
    view! { <span id="chaos-steps">{steps}</span> " random changes" }
}

fn app() -> View {
    let store = Store::new();
    let chaotic = signal(false);
    let totals = memo(move || store.board.with(Board::totals));
    view! {
        <header>
            <h1>"Board"</h1>
            <input id="search" type="search" placeholder="Filter by title or tag" bind:value={store.query}/>
            <label><input id="only-open" type="checkbox" bind:checked={store.only_open}/>"Only unfinished"</label>
            <button id="undo" disabled={move || store.past.with(Vec::is_empty)} on:click={move |_| store.undo()}>"Undo"</button>
            <button id="redo" disabled={move || store.future.with(Vec::is_empty)} on:click={move |_| store.redo()}>"Redo"</button>
            <button id="chaos" aria-pressed={chaotic} on:click={move |_| chaotic.set(!chaotic.peek())}>"Chaos"</button>
            <span class="status">{show(move || chaotic.get(), move || chaos(store))}</span>
        </header>
        <div class="bar" title={move || format!("{} of {} steps done", totals.get().0, totals.get().1)}>
            <div style:width={move || {
                let (done, all) = totals.get();
                format!("{}%", if all == 0 { 0 } else { done * 100 / all })
            }}/>
        </div>
        <main>{(0..COLUMNS.len()).map(|i| column(store, i)).collect::<Vec<_>>()}</main>
    }
}

app!(app);
