//! The table from js-framework-benchmark, used by `npm run bench`.

use super_crunch_ui::*;

const ADJECTIVES: &[&str] = &[
    "pretty", "large", "big", "small", "tall", "short", "long", "handsome", "plain", "quaint", "clean", "elegant",
    "easy", "angry", "crazy", "helpful", "mushy", "odd", "unsightly", "adorable", "important", "inexpensive",
    "cheap", "expensive", "fancy",
];
const COLORS: &[&str] = &["red", "yellow", "blue", "green", "pink", "brown", "purple", "brown", "white", "black", "orange"];
const NOUNS: &[&str] = &[
    "table", "chair", "house", "bbq", "desk", "car", "pony", "cookie", "sandwich", "burger", "pizza", "mouse", "keyboard",
];

#[derive(Clone, PartialEq)]
struct Row {
    id: u32,
    label: String,
}

struct Source {
    next_id: u32,
    seed: u32,
}

impl Source {
    /// The same generator as in the other implementations, so that all of them
    /// render the same text.
    fn pick(&mut self, from: &[&'static str]) -> &'static str {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        from[(self.seed >> 8) as usize % from.len()]
    }

    fn rows(&mut self, count: usize) -> Vec<Row> {
        (0..count)
            .map(|_| {
                let id = self.next_id;
                self.next_id += 1;
                let label = [self.pick(ADJECTIVES), self.pick(COLORS), self.pick(NOUNS)].join(" ");
                Row { id, label }
            })
            .collect()
    }
}

fn button(id: &'static str, text: &'static str, action: impl Fn() + 'static) -> View {
    view! {
        <div class="col-sm-6 smallpad">
            <button type="button" class="btn btn-primary btn-block" id={id} on:click={move |_| action()}>{text}</button>
        </div>
    }
}

fn app() -> View {
    let source = signal(Source { next_id: 1, seed: 1 });
    let make = move |count| source.update(|s| s.rows(count));
    let rows = signal(Vec::<Row>::new());
    let selected = signal(None::<u32>);
    let is_selected = selector(move || selected.get());

    let row = move |row: ReadSignal<Row>| {
        let id = row.with(|r| r.id);
        let is_selected = is_selected.clone();
        view! {
            <tr class:danger={move || is_selected.is(&id)}>
                <td class="col-md-1">{id}</td>
                <td class="col-md-4"><a on:click={move |_| selected.set(Some(id))}>{move || row.with(|r| r.label.clone())}</a></td>
                <td class="col-md-1">
                    <a on:click={move |_| rows.update(|r| r.retain(|r| r.id != id))}>
                        <span class="glyphicon glyphicon-remove" aria-hidden="true"/>
                    </a>
                </td>
                <td class="col-md-6"/>
            </tr>
        }
    };

    view! {
        <div class="container">
            <div class="jumbotron">
                <h1>"super-crunch-ui"</h1>
                <div class="row">
                    {button("run", "Create 1,000 rows", move || rows.set(make(1_000)))}
                    {button("runlots", "Create 10,000 rows", move || rows.set(make(10_000)))}
                    {button("add", "Append 1,000 rows", move || rows.update(|r| r.extend(make(1_000))))}
                    {button("update", "Update every 10th row", move || {
                        rows.update(|r| r.iter_mut().step_by(10).for_each(|r| r.label.push_str(" !!!")))
                    })}
                    {button("clear", "Clear", move || rows.set(Vec::new()))}
                    {button("swaprows", "Swap Rows", move || rows.update(|r| if r.len() > 998 { r.swap(1, 998) }))}
                </div>
            </div>
            <table class="table table-hover table-striped test-data">
                <tbody id="tbody">{each(rows, |r| r.id, row)}</tbody>
            </table>
        </div>
    }
}

app!(app);
