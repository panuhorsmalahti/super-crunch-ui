//! Signals, memos, effects and selectors.

use crate::hash::FastMap;
use crate::runtime::{self, Kind, State, rt};
use std::any::Any;
use std::cell::RefCell;
use std::hash::Hash;
use std::marker::PhantomData;
use std::rc::Rc;

const DISPOSED: &str = "super-crunch-ui: signal used after the component that created it was removed";

macro_rules! handle {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        pub struct $name<T: 'static> {
            pub(crate) id: u32,
            pub(crate) version: u32,
            marker: PhantomData<fn() -> T>,
        }

        impl<T> Clone for $name<T> {
            fn clone(&self) -> Self {
                *self
            }
        }
        impl<T> Copy for $name<T> {}
        impl<T> PartialEq for $name<T> {
            fn eq(&self, other: &Self) -> bool {
                self.id == other.id && self.version == other.version
            }
        }

        impl<T> $name<T> {
            fn from_slot((id, version): (u32, u32)) -> Self {
                $name { id, version, marker: PhantomData }
            }
        }
    };
}

handle!(
    /// A piece of state. Reading it inside an effect, a memo or a `{move || ..}`
    /// in a view subscribes to it.
    ///
    /// Signals are `Copy` handles. The value lives as long as the component, row
    /// or effect run that created it; one created in an event handler lives until
    /// [`Signal::dispose`].
    Signal
);
handle!(
    /// A read-only view of a [`Signal`].
    ReadSignal
);
handle!(
    /// A cached derived value. Recomputed lazily, and only if an input changed.
    Memo
);

// The functions below that are not generic stay out of line on purpose: they
// are behind every signal and binding of an app, and inlined into each of those
// they would be most of its code.

#[inline(never)]
fn value(id: u32, version: u32) -> Rc<dyn Any> {
    rt(|r| r.value(id, version)).expect(DISPOSED)
}

/// The value of a signal, subscribing whatever is running to it.
#[inline(never)]
fn tracked_value(id: u32, version: u32) -> Rc<dyn Any> {
    rt(|r| {
        let value = r.value(id, version).expect(DISPOSED);
        r.track(id);
        value
    })
}

/// The same for a memo, which is first brought up to date.
#[inline(never)]
fn tracked_memo(id: u32, version: u32) -> Rc<dyn Any> {
    let value = value(id, version);
    runtime::refresh(id);
    rt(|r| r.track(id));
    value
}

#[inline(never)]
fn notify(id: u32) {
    rt(|r| r.notify(id));
}

fn typed<T: 'static>(any: Rc<dyn Any>) -> Rc<RefCell<T>> {
    any.downcast().unwrap_or_else(|_| unreachable!())
}

pub(crate) fn cell<T: 'static>(id: u32, version: u32) -> Rc<RefCell<T>> {
    typed(value(id, version))
}

macro_rules! reads {
    ($name:ident) => {
        impl<T: 'static> $name<T> {
            /// Read by reference, and subscribe.
            pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
                let cell = typed::<T>(tracked_value(self.id, self.version));
                let value = cell.borrow();
                f(&value)
            }

            /// Read a copy, and subscribe.
            pub fn get(self) -> T
            where
                T: Clone,
            {
                self.with(T::clone)
            }

            /// Read a copy without subscribing.
            pub fn peek(self) -> T
            where
                T: Clone,
            {
                cell::<T>(self.id, self.version).borrow().clone()
            }
        }
    };
}
reads!(Signal);
reads!(ReadSignal);

pub fn signal<T: 'static>(value: T) -> Signal<T> {
    #[inline(never)]
    fn create(cell: Rc<dyn Any>) -> (u32, u32) {
        rt(|r| r.create(Kind::Signal(cell), State::Clean))
    }
    Signal::from_slot(create(Rc::new(RefCell::new(value))))
}

impl<T: 'static> Signal<T> {
    /// Replace the value. Does nothing if it is equal to the current one.
    pub fn set(self, value: T)
    where
        T: PartialEq,
    {
        let cell = cell::<T>(self.id, self.version);
        if *cell.borrow() == value {
            return;
        }
        let old = cell.replace(value);
        notify(self.id);
        drop(old);
    }

    /// Mutate the value in place. Always notifies.
    pub fn update<R>(self, f: impl FnOnce(&mut T) -> R) -> R {
        let cell = cell::<T>(self.id, self.version);
        let result = f(&mut cell.borrow_mut());
        notify(self.id);
        result
    }

    pub fn read_only(self) -> ReadSignal<T> {
        ReadSignal::from_slot((self.id, self.version))
    }

    /// Free the value now instead of with its owner.
    pub fn dispose(self) {
        runtime::dispose(self.id, self.version);
    }
}

pub fn memo<T: PartialEq + 'static>(mut f: impl FnMut() -> T + 'static) -> Memo<T> {
    let cell = Rc::new(RefCell::new(None::<T>));
    let out = cell.clone();
    let recompute = move || {
        let value = Some(f());
        let changed = *out.borrow() != value;
        if changed {
            let old = out.replace(value);
            drop(old);
        }
        changed
    };
    #[inline(never)]
    fn create(cell: Rc<dyn Any>, recompute: Box<dyn FnMut() -> bool>) -> (u32, u32) {
        rt(|r| r.create(Kind::Memo(cell, Some(recompute)), State::Dirty))
    }
    Memo::from_slot(create(cell, Box::new(recompute)))
}

impl<T: 'static> Memo<T> {
    /// Read by reference, and subscribe.
    pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
        let cell = typed::<Option<T>>(tracked_memo(self.id, self.version));
        let value = cell.borrow();
        f(value.as_ref().expect("super-crunch-ui: memo depends on itself"))
    }

    /// Read a copy, and subscribe.
    pub fn get(self) -> T
    where
        T: Clone,
    {
        self.with(T::clone)
    }

    /// Read a copy without subscribing.
    pub fn peek(self) -> T
    where
        T: Clone,
    {
        runtime::untrack(|| self.get())
    }
}

/// Run `f` now, and again whenever something it read has changed.
pub fn effect(f: impl FnMut() + 'static) {
    #[inline(never)]
    fn create(f: Box<dyn FnMut()>) {
        let (id, _) = rt(|r| r.create(Kind::Effect(Some(f)), State::Dirty));
        runtime::refresh(id);
    }
    create(Box::new(f));
}

struct SelectorState<K> {
    current: Option<K>,
    entries: FastMap<K, runtime::Flag>,
    /// Sweep unused entries once the map grows past this.
    sweep_at: usize,
}

/// Answers "is `key` the selected one?" for many keys at once.
///
/// With a plain signal, changing the selection in a list re-evaluates every row.
/// With a selector only the two affected rows are touched.
pub struct Selector<K: 'static> {
    state: Rc<RefCell<SelectorState<K>>>,
    scope: runtime::Scope,
}

impl<K> Clone for Selector<K> {
    fn clone(&self) -> Self {
        Selector { state: self.state.clone(), scope: self.scope }
    }
}

pub fn selector<K: Eq + Hash + Clone + 'static>(current: impl Fn() -> Option<K> + 'static) -> Selector<K> {
    let state = Rc::new(RefCell::new(SelectorState { current: None, entries: FastMap::default(), sweep_at: 64 }));
    let scope = runtime::Scope::new();
    let s = state.clone();
    effect(move || {
        let next = current();
        let (off, on) = {
            let mut s = s.borrow_mut();
            if s.current == next {
                return;
            }
            let prev = std::mem::replace(&mut s.current, next.clone());
            let find = |k: Option<K>| k.and_then(|k| s.entries.get(&k).copied());
            (find(prev), find(next))
        };
        if let Some(flag) = off {
            flag.set(false);
        }
        if let Some(flag) = on {
            flag.set(true);
        }
    });
    Selector { state, scope }
}

impl<K: Eq + Hash + Clone + 'static> Selector<K> {
    /// Whether `key` is selected. Subscribes to changes for this key only.
    pub fn is(&self, key: &K) -> bool {
        let known = self.state.borrow().entries.get(key).copied();
        let flag = known.unwrap_or_else(|| {
            let mut s = self.state.borrow_mut();
            if s.entries.len() >= s.sweep_at {
                s.entries.retain(|_, flag| {
                    let used = flag.has_subs();
                    if !used {
                        flag.dispose();
                    }
                    used
                });
                s.sweep_at = (s.entries.len() * 2).max(64);
            }
            let flag = self.scope.flag(s.current.as_ref() == Some(key));
            s.entries.insert(key.clone(), flag);
            flag
        });
        flag.get()
    }
}
