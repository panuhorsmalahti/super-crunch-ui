//! Keyed lists.

use crate::hash::FastMap;
use crate::proto::op;
use crate::runtime::{Scope, rt, untrack, with_owner};
use crate::signal::{Memo, ReadSignal, Signal, cell, effect, signal};
use crate::view::{Child, Slot, View};
use std::cell::RefCell;
use std::hash::Hash;
use std::rc::Rc;

/// Where [`each`] gets its items: a signal or memo holding a `Vec`, which is
/// read in place, or a closure returning one.
pub trait Items: 'static {
    type Item;
    fn with_items(&self, f: impl FnOnce(&[Self::Item]));
}

macro_rules! signal_items {
    ($($name:ident)*) => {$(
        impl<T: 'static> Items for $name<Vec<T>> {
            type Item = T;
            fn with_items(&self, f: impl FnOnce(&[T])) {
                self.with(|items| f(items))
            }
        }
    )*};
}
signal_items!(Signal ReadSignal Memo);

impl<T, F: Fn() -> Vec<T> + 'static> Items for F {
    type Item = T;
    fn with_items(&self, f: impl FnOnce(&[T])) {
        f(&self())
    }
}

/// Render one view per item and keep them in step with the list.
///
/// Rows are matched by key, moved with as few DOM operations as possible, and
/// never rebuilt. `view` runs once per row; the signal it gets is updated when
/// the item with that key changes.
pub fn each<S, K, V>(
    items: S,
    key: impl Fn(&S::Item) -> K + 'static,
    view: impl Fn(ReadSignal<S::Item>) -> V + 'static,
) -> impl Child
where
    S: Items,
    S::Item: Clone + PartialEq + 'static,
    K: Eq + Hash + 'static,
    V: Into<View>,
{
    Each { items, key, view: move |item| view(item).into() }
}

struct Each<S, KF, VF> {
    items: S,
    key: KF,
    view: VF,
}

struct Row<K, T: 'static> {
    key: K,
    view: View,
    /// Also the owner of everything the row's view created: disposing it
    /// disposes the row.
    item: Signal<T>,
    /// The signal's value, to compare against without a lookup.
    value: Rc<RefCell<T>>,
}

impl<S, K, KF, VF> Child for Each<S, KF, VF>
where
    S: Items,
    S::Item: Clone + PartialEq + 'static,
    K: Eq + Hash + 'static,
    KF: Fn(&S::Item) -> K + 'static,
    VF: Fn(ReadSignal<S::Item>) -> View + 'static,
{
    type State = Rc<RefCell<Vec<Row<K, S::Item>>>>;
    crate::view::mounted_once!();

    fn mount(self, slot: Slot) -> Self::State {
        let rows: Self::State = Rc::default();
        let state = rows.clone();
        // Rows outlive individual runs of the effect.
        let scope = Scope::new();
        let Each { items, key, view } = self;
        effect(move || {
            items.with_items(|items| {
                untrack(|| {
                    let mut rows = rows.borrow_mut();
                    let old = std::mem::take(&mut *rows);
                    *rows = reconcile(old, items, &key, &view, scope, slot);
                })
            })
        });
        state
    }

    fn update(self, slot: Slot, state: &mut Self::State) {
        Self::unmount(std::mem::take(state), slot);
        *state = self.mount(slot);
    }

    fn unmount(state: Self::State, slot: Slot) {
        remove_all(&state.take(), slot);
    }
}

fn remove_all<K, T>(rows: &[Row<K, T>], slot: Slot) {
    if slot.only_child && !rows.is_empty() {
        rt(|r| r.emit([op::CLEAR, slot.anchor]));
    } else {
        for row in rows {
            row.view.remove();
        }
    }
}

fn reconcile<K: Eq + Hash, T: Clone + PartialEq>(
    mut old: Vec<Row<K, T>>,
    items: &[T],
    key: &impl Fn(&T) -> K,
    view: &impl Fn(ReadSignal<T>) -> View,
    scope: Scope,
    slot: Slot,
) -> Vec<Row<K, T>> {
    let build = |key: K, item: &T, before: u32| {
        let item = scope.run(|| signal(item.clone()));
        let view = with_owner(item.id, item.version, || view(item.read_only()));
        view.insert(before);
        Row { key, view, item, value: cell(item.id, item.version) }
    };
    let update = |row: &Row<K, T>, item: &T| {
        let changed = *row.value.borrow() != *item;
        if changed {
            row.item.update(|value| value.clone_from(item));
        }
    };

    // Rows that did not move at either end.
    let mut start = 0;
    while start < old.len() && start < items.len() && old[start].key == key(&items[start]) {
        update(&old[start], &items[start]);
        start += 1;
    }
    let mut tail = 0;
    while tail < old.len() - start && tail < items.len() - start {
        let (row, item) = (&old[old.len() - 1 - tail], &items[items.len() - 1 - tail]);
        if row.key != key(item) {
            break;
        }
        update(row, item);
        tail += 1;
    }
    let new_end = items.len() - tail;
    let old_end = old.len() - tail;
    if start == new_end && start == old_end {
        return old;
    }
    let suffix = old.split_off(old_end);
    let after = suffix.first().map_or(slot.anchor, |row| row.view.first_node());
    let middle = old.split_off(start);
    let mut rows = old;
    rows.reserve_exact(items.len() - start);

    // Match the rest by key. `usize::MAX` marks an item without a row.
    let keys: Vec<K> = items[start..new_end].iter().map(key).collect();
    let mut sources = vec![usize::MAX; keys.len()];
    let mut middle: Vec<Option<Row<K, T>>> = middle.into_iter().map(Some).collect();
    if !middle.is_empty() && !keys.is_empty() {
        let mut taken = vec![false; middle.len()];
        let mut by_key: FastMap<&K, usize> = FastMap::default();
        by_key.reserve(middle.len());
        for (i, row) in middle.iter().enumerate() {
            by_key.insert(&row.as_ref().unwrap().key, i);
        }
        for (source, key) in sources.iter_mut().zip(&keys) {
            // A key that appears twice gets a second, new row.
            if let Some(&i) = by_key.get(key)
                && !std::mem::replace(&mut taken[i], true)
            {
                *source = i;
            }
        }
    }

    // Take the matched rows out; whatever stays behind is gone from the list.
    let mut kept: Vec<Option<Row<K, T>>> = sources
        .iter()
        .map(|&i| if i == usize::MAX { None } else { middle[i].take() })
        .collect();
    let any_kept = kept.iter().any(Option::is_some);
    if !any_kept && start == 0 && tail == 0 {
        let gone: Vec<_> = middle.into_iter().flatten().collect();
        remove_all(&gone, slot);
        for row in gone {
            row.item.dispose();
        }
    } else {
        for row in middle.into_iter().flatten() {
            row.view.remove();
            row.item.dispose();
        }
    }

    if !any_kept {
        for (key, item) in keys.into_iter().zip(&items[start..new_end]) {
            rows.push(build(key, item, after));
        }
    } else {
        // Back to front, so that each row's successor is already in place. Rows
        // on the longest increasing subsequence stay where they are.
        let stay = longest_increasing(&sources);
        let mut before = after;
        for (i, key) in keys.into_iter().enumerate().rev() {
            let item = &items[start + i];
            let row = match kept[i].take() {
                Some(row) => {
                    update(&row, item);
                    if !stay[i] {
                        row.view.relocate(before);
                    }
                    row
                }
                None => build(key, item, before),
            };
            before = row.view.first_node();
            kept[i] = Some(row);
        }
        rows.extend(kept.into_iter().flatten());
    }
    rows.extend(suffix);
    rows
}

/// Marks the members of a longest increasing subsequence, ignoring `usize::MAX`.
fn longest_increasing(values: &[usize]) -> Vec<bool> {
    let mut tails: Vec<usize> = Vec::new(); // indices into `values`
    let mut previous = vec![usize::MAX; values.len()];
    for (i, &v) in values.iter().enumerate() {
        if v == usize::MAX {
            continue;
        }
        let at = tails.partition_point(|&t| values[t] < v);
        if at > 0 {
            previous[i] = tails[at - 1];
        }
        if at == tails.len() {
            tails.push(i);
        } else {
            tails[at] = i;
        }
    }
    let mut member = vec![false; values.len()];
    let mut i = tails.last().copied().unwrap_or(usize::MAX);
    while i != usize::MAX {
        member[i] = true;
        i = previous[i];
    }
    member
}
