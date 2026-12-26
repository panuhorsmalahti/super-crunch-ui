//! Runs components natively and checks the DOM they would produce. Each test
//! has its own thread, and so its own runtime.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use super_crunch_ui::testing::{act, fire, html, last_ops, mirror_nodes};
use super_crunch_ui::*;

fn counter() -> (Rc<Cell<u32>>, impl Fn()) {
    let n = Rc::new(Cell::new(0));
    let m = n.clone();
    (n, move || m.set(m.get() + 1))
}

#[test]
fn static_and_reactive_parts() {
    let count = act(|| signal(1));
    mount(|| {
        view! {
            <div class="a" data-x="1">
                "n=" {count} "!" <b title={move || format!("t{}", count.get())} hidden={move || count.get() > 1}>"é𝄞"</b>
            </div>
        }
    });
    assert_eq!(html(), r#"<div class="a" data-x="1">n=1!<b title="t1">é𝄞</b></div>"#);
    act(|| count.set(2));
    assert_eq!(html(), r#"<div class="a" data-x="1">n=2!<b hidden="" title="t2">é𝄞</b></div>"#);
    act(|| count.set(2));
    assert!(last_ops().is_empty());
}

#[test]
fn many_changes_in_one_batch_write_once() {
    let count = act(|| signal(0));
    mount(|| view! { <p>{count}</p> });
    act(|| (1..=50).for_each(|i| count.set(i)));
    assert_eq!(html(), "<p>50</p>");
    assert_eq!(last_ops().len(), 3, "a single SET_TEXT");
}

#[test]
fn memos_are_lazy_glitch_free_and_cut_off_updates() {
    let (runs, tick) = counter();
    let (a, sum) = act(|| {
        let a = signal(1);
        let double = memo(move || a.get() * 2);
        let parity = memo(move || a.get() % 2);
        let sum = signal(Vec::new());
        effect(move || {
            tick();
            let (a, d, p) = (parity.get(), double.get(), a.get());
            sum.update(|s| s.push((p, d, a)));
        });
        effect(move || {
            parity.get();
            sum.update(|s| s.push((0, 0, 0)));
        });
        (a, sum)
    });
    assert_eq!(runs.get(), 1);
    act(|| a.set(3));
    assert_eq!(runs.get(), 2, "one run although three inputs changed");
    // Parity is unchanged, so the second effect did not run again.
    assert_eq!(sum.peek(), [(1, 2, 1), (0, 0, 0), (3, 6, 1)]);
}

#[test]
fn dependencies_follow_the_branch_taken() {
    let (runs, tick) = counter();
    let (which, a, b) = act(|| {
        let (which, a, b) = (signal(true), signal(1), signal(2));
        effect(move || {
            tick();
            if which.get() { a.get() } else { b.get() };
        });
        (which, a, b)
    });
    act(|| b.set(5));
    assert_eq!(runs.get(), 1);
    act(|| which.set(false));
    act(|| a.set(9));
    assert_eq!(runs.get(), 2);
    act(|| b.set(6));
    assert_eq!(runs.get(), 3);
}

#[test]
fn conditionals_swap_clean_up_and_reuse_ids() {
    let (cleanups, tick) = counter();
    let tick = Rc::new(tick);
    let (on, n) = act(|| (signal(false), signal(0)));
    mount(|| {
        view! {
            <div>
                {show_or(move || on.get(), move || {
                    let tick = tick.clone();
                    on_cleanup(move || tick());
                    view! { <i>{n}</i> "tail" }
                }, || "off")}
                <hr/>
            </div>
        }
    });
    assert_eq!(html(), "<div>off<hr></hr></div>");
    act(|| on.set(true));
    assert_eq!(html(), "<div><i>0</i>tail<hr></hr></div>");
    act(|| on.set(false));
    let (live, nodes) = (live_counts(), mirror_nodes());
    for i in 0..20 {
        act(|| on.set(true));
        act(|| n.set(i + 100));
        assert_eq!(html(), format!("<div><i>{}</i>tail<hr></hr></div>", i + 100));
        act(|| on.set(false));
        assert_eq!(html(), "<div>off<hr></hr></div>");
    }
    assert_eq!((live_counts(), mirror_nodes()), (live, nodes), "nothing leaks");
    assert_eq!(cleanups.get(), 21);
}

#[test]
fn removed_component_does_not_see_the_change_that_removed_it() {
    // The inner effect indexes a list that just became too short for it.
    let items = act(|| signal(vec!["x"]));
    mount(|| {
        view! { <p>{move || (!items.with(Vec::is_empty)).then(|| view! { <b>{move || items.with(|i| i[0])}</b> })}</p> }
    });
    act(|| items.update(|i| i.clear()));
    assert_eq!(html(), "<p></p>");
}

#[test]
fn events_reach_handlers_inside_out() {
    let log = act(|| signal(String::new()));
    let stop = act(|| signal(false));
    mount(|| {
        view! {
            <div on:click={move |_| log.update(|l| l.push('o'))}>
                <button id="b" on:click={move |e| {
                    log.update(|l| l.push('i'));
                    if stop.get() { e.stop_propagation() }
                }}>{log}</button>
            </div>
        }
    });
    fire("b", "click", Event::default());
    act(|| stop.set(true));
    fire("b", "click", Event::default());
    assert_eq!(html(), r#"<div><button id="b">ioi</button></div>"#);
}

#[test]
fn a_rejected_edit_is_written_back() {
    let text = act(|| signal("ab".to_string()));
    mount(|| {
        view! {
            <input id="i" value={text} on:input={move |e| if e.value().len() < 4 { text.set(e.value().into()) }}/>
        }
    });
    fire("i", "input", Event::with_value("abc"));
    assert_eq!(text.peek(), "abc");
    fire("i", "input", Event::with_value("abcd"));
    assert_eq!(text.peek(), "abc");
    assert!(!last_ops().is_empty(), "the property has to be asserted again");
}

#[test]
fn classes_and_styles() {
    let on = act(|| signal(true));
    mount(|| {
        view! { <p class=" a  b a" class:c={on} class:b={move || !on.get()} style:width={move || on.get().then_some("1px")} aria-busy={on}/> }
    });
    assert_eq!(html(), r#"<p aria-busy="true" class="a c" width:1px></p>"#);
    act(|| on.set(false));
    assert_eq!(html(), r#"<p aria-busy="false" class="a b"></p>"#);
}

#[test]
fn selector_touches_two_rows() {
    let (selected, items) = act(|| (signal(Some(3u32)), signal((0..500u32).collect::<Vec<_>>())));
    mount(|| {
        let is = selector(move || selected.get());
        view! {
            <ul>{each(items, |i| *i, move |i| {
                let (is, i) = (is.clone(), i.peek());
                view! { <li class:on={move || is.is(&i)}>{i}</li> }
            })}</ul>
        }
    });
    assert!(html().contains(r#"<li class="on">3</li>"#));
    act(|| selected.set(Some(400)));
    assert_eq!(last_ops().len(), 8, "two ONLY_CLASS ops");
    assert!(html().contains(r#"<li class="on">400</li>"#));
    assert_eq!(html().matches("on").count(), 1);
    // Entries for rows that are gone get swept, and selection still works.
    for round in 1..5u32 {
        act(|| items.set((round * 1000..round * 1000 + 500).collect()));
    }
    act(|| selected.set(Some(4001)));
    assert!(html().contains(r#"<li class="on">4001</li>"#));
}

#[test]
fn swapping_two_rows_moves_two_nodes() {
    let items = act(|| signal((0..1000u32).collect::<Vec<_>>()));
    mount(|| view! { <ul>{each(items, |i| *i, |i| view! { <li>{i}</li> })}</ul> });
    act(|| items.update(|i| i.swap(1, 998)));
    assert_eq!(last_ops().len(), 6, "two INSERT ops");
}

/// xorshift; enough for test data.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Item {
    id: usize,
    text: usize,
    tags: Vec<usize>,
}

fn mutate(rng: &mut Rng, list: &mut Vec<Item>, next: &mut usize) {
    for _ in 0..=rng.below(4) {
        let at = rng.below(list.len() + 1);
        match rng.below(9) {
            0 => list.clear(),
            1 | 2 => {
                for _ in 0..rng.below(6) {
                    *next += 1;
                    list.insert(at, Item { id: *next, text: *next, tags: vec![1, 2] });
                }
            }
            3 if at < list.len() => drop(list.remove(at)),
            4 if at < list.len() => {
                let item = list.remove(at);
                list.insert(rng.below(list.len() + 1), item);
            }
            5 => list.reverse(),
            6 if at < list.len() => list[at].text += 1,
            7 if at < list.len() => {
                let n = rng.below(5);
                list[at].tags = (0..n).map(|_| rng.below(8)).collect(); // may repeat
            }
            8 => {
                for i in (1..list.len()).rev() {
                    list.swap(i, rng.below(i + 1));
                }
            }
            _ => {}
        }
    }
}

/// Nested lists with dynamic roots, checked against rendering from scratch.
#[test]
fn random_list_edits_match_a_plain_rendering() {
    for seed in 1..60 {
        std::thread::spawn(move || {
            let mut rng = Rng(seed * 7919);
            let siblings = seed % 2 == 0;
            let list = act(|| signal(Vec::<Item>::new()));
            let row = |item: ReadSignal<Item>| {
                let tags = move || item.with(|i| i.tags.clone());
                // A row without a root element, whose parts come and go.
                view! {
                    {move || item.with(|i| i.text).is_multiple_of(3).then(|| view! { <i/> })}
                    <b>{move || item.with(|i| i.text)}</b>
                    {each(tags, |t| *t, |t| view! { <u>{t}</u> })}
                }
            };
            mount(move || {
                if siblings {
                    view! { <div>"a" {each(list, |i| i.id, row)} "z"</div> }
                } else {
                    view! { <div>{each(list, |i| i.id, row)}</div> }
                }
            });
            let empty = (live_counts(), mirror_nodes());
            let mut next = 0;
            for _ in 0..80 {
                act(|| list.update(|l| mutate(&mut rng, l, &mut next)));
                let mut want = String::new();
                for item in list.peek() {
                    if item.text % 3 == 0 {
                        want += "<i></i>";
                    }
                    want += &format!("<b>{}</b>", item.text);
                    for tag in &item.tags {
                        want += &format!("<u>{tag}</u>");
                    }
                }
                let want = if siblings { format!("<div>a{want}z</div>") } else { format!("<div>{want}</div>") };
                assert_eq!(html(), want, "seed {seed}");
            }
            act(|| list.update(|l| l.clear()));
            let end = (live_counts(), mirror_nodes());
            assert_eq!(end.0, empty.0, "seed {seed}: leaked");
        })
        .join()
        .unwrap();
    }
}

#[test]
fn dropping_state_may_use_the_runtime() {
    struct Loud(Rc<RefCell<Vec<&'static str>>>, Signal<u32>);
    impl Drop for Loud {
        fn drop(&mut self) {
            self.1.update(|n| *n += 1);
            self.0.borrow_mut().push("dropped");
        }
    }
    let log = Rc::new(RefCell::new(Vec::new()));
    let (on, n) = act(|| (signal(true), signal(0)));
    let l = log.clone();
    mount(move || {
        view! { <p>{n} {show(move || on.get(), move || {
            let loud = Loud(l.clone(), n);
            effect(move || { let _ = &loud; });
            "x"
        })}</p> }
    });
    act(|| on.set(false));
    assert_eq!(*log.borrow(), ["dropped"]);
    assert_eq!(html(), "<p>1</p>");
}
