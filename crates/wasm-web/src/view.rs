//! Views and everything that can fill a `{hole}` in one.

use crate::proto::op;
use crate::runtime::{rt, untrack};
use crate::signal::{Memo, ReadSignal, Signal, effect, memo};
use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

/// DOM nodes built by `view!`, ready to be put somewhere.
#[derive(Debug)]
#[must_use = "a view is only shown once it is placed in another view"]
pub struct View(Nodes);

#[derive(Clone, Copy, Debug)]
enum Nodes {
    One(u32),
    /// Siblings between two marker text nodes, plus the fragment that holds
    /// them until they are first inserted.
    Range { fragment: u32, first: u32, last: u32 },
}

impl View {
    #[doc(hidden)]
    pub fn one(node: u32) -> Self {
        View(Nodes::One(node))
    }
    #[doc(hidden)]
    pub fn range(fragment: u32, first: u32, last: u32) -> Self {
        View(Nodes::Range { fragment, first, last })
    }

    /// Insert for the first time.
    pub(crate) fn insert(&self, before: u32) {
        let (View(Nodes::One(node)) | View(Nodes::Range { fragment: node, .. })) = *self;
        rt(|r| r.emit([op::INSERT, node, before]));
    }

    pub(crate) fn relocate(&self, before: u32) {
        rt(|r| match self.0 {
            Nodes::One(node) => r.emit([op::INSERT, node, before]),
            Nodes::Range { first, last, .. } => r.emit([op::MOVE_RANGE, first, last, before]),
        });
    }

    pub(crate) fn remove(&self) {
        rt(|r| match self.0 {
            Nodes::One(node) => r.emit([op::REMOVE, node]),
            Nodes::Range { first, last, .. } => r.emit([op::REMOVE_RANGE, first, last]),
        });
    }

    pub(crate) fn first_node(&self) -> u32 {
        let (View(Nodes::One(node)) | View(Nodes::Range { first: node, .. })) = *self;
        node
    }
}

/// Where a child goes: before `anchor`, which is an empty text node owned by it.
#[derive(Clone, Copy)]
pub struct Slot {
    pub(crate) anchor: u32,
    /// The anchor's parent holds nothing else, so it can be cleared wholesale.
    pub(crate) only_child: bool,
}

/// Anything that can be written as `{expr}` between tags: text, numbers, views,
/// options, lists, signals, and closures returning any of those.
pub trait Child: 'static {
    type State: 'static;
    fn mount(self, slot: Slot) -> Self::State;
    /// Replace what an earlier value of the same type put in this slot.
    fn update(self, slot: Slot, state: &mut Self::State);
    fn unmount(state: Self::State, slot: Slot);
}

fn set_text(slot: Slot, write: impl FnOnce(&mut Vec<u8>)) {
    rt(|r| {
        r.emit([op::SET_TEXT, slot.anchor]);
        r.emit_str_with(write);
    });
}

/// Text is written into the anchor itself, so it needs no node of its own.
macro_rules! text_child {
    ($($ty:ty: $value:ident, $out:ident => $write:expr;)*) => {$(
        impl Child for $ty {
            type State = Self;
            fn mount(self, slot: Slot) -> Self {
                let $value = &self;
                set_text(slot, |$out| $write);
                self
            }
            fn update(self, slot: Slot, state: &mut Self) {
                if *state != self {
                    *state = self.mount(slot);
                }
            }
            fn unmount(_: Self, slot: Slot) {
                set_text(slot, |_| ());
            }
        }
    )*};
}

pub(crate) fn write_int(out: &mut Vec<u8>, negative: bool, mut n: u64) {
    let mut digits = [0u8; 20];
    let mut at = digits.len();
    loop {
        at -= 1;
        digits[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if negative {
        out.push(b'-');
    }
    out.extend_from_slice(&digits[at..]);
}

pub(crate) fn write_display(out: &mut Vec<u8>, value: impl std::fmt::Display) {
    struct Utf8<'a>(&'a mut Vec<u8>);
    impl std::fmt::Write for Utf8<'_> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.extend_from_slice(s.as_bytes());
            Ok(())
        }
    }
    let _ = write!(Utf8(out), "{value}");
}

text_child! {
    &'static str: v, out => out.extend_from_slice(v.as_bytes());
    String: v, out => out.extend_from_slice(v.as_bytes());
    Rc<str>: v, out => out.extend_from_slice(v.as_bytes());
    char: v, out => out.extend_from_slice(v.encode_utf8(&mut [0; 4]).as_bytes());
    u8: v, out => write_int(out, false, *v as u64);
    u16: v, out => write_int(out, false, *v as u64);
    u32: v, out => write_int(out, false, *v as u64);
    u64: v, out => write_int(out, false, *v);
    usize: v, out => write_int(out, false, *v as u64);
    i8: v, out => write_int(out, *v < 0, v.unsigned_abs() as u64);
    i16: v, out => write_int(out, *v < 0, v.unsigned_abs() as u64);
    i32: v, out => write_int(out, *v < 0, v.unsigned_abs() as u64);
    i64: v, out => write_int(out, *v < 0, v.unsigned_abs());
    isize: v, out => write_int(out, *v < 0, v.unsigned_abs() as u64);
    f32: v, out => write_display(out, v);
    f64: v, out => write_display(out, v);
}

impl Child for View {
    type State = View;
    fn mount(self, slot: Slot) -> View {
        self.insert(slot.anchor);
        self
    }
    fn update(self, slot: Slot, state: &mut View) {
        state.remove();
        *state = self.mount(slot);
    }
    fn unmount(state: View, _: Slot) {
        state.remove();
    }
}

impl Child for () {
    type State = ();
    fn mount(self, _: Slot) {}
    fn update(self, _: Slot, _: &mut ()) {}
    fn unmount(_: (), _: Slot) {}
}

impl<C: Child> Child for Option<C> {
    type State = Option<C::State>;
    fn mount(self, slot: Slot) -> Self::State {
        self.map(|c| c.mount(slot))
    }
    fn update(self, slot: Slot, state: &mut Self::State) {
        match (self, &mut *state) {
            (Some(c), Some(s)) => c.update(slot, s),
            (Some(c), None) => *state = Some(c.mount(slot)),
            (None, _) => {
                if let Some(s) = state.take() {
                    C::unmount(s, slot);
                }
            }
        }
    }
    fn unmount(state: Self::State, slot: Slot) {
        if let Some(s) = state {
            C::unmount(s, slot);
        }
    }
}

/// A fixed list of views. For lists that change, use [`crate::each`].
impl Child for Vec<View> {
    type State = Vec<View>;
    fn mount(self, slot: Slot) -> Vec<View> {
        for view in &self {
            view.insert(slot.anchor);
        }
        self
    }
    fn update(self, slot: Slot, state: &mut Vec<View>) {
        for view in state.iter() {
            view.remove();
        }
        *state = self.mount(slot);
    }
    fn unmount(state: Vec<View>, _: Slot) {
        for view in &state {
            view.remove();
        }
    }
}

impl<F, C> Child for F
where
    F: Fn() -> C + 'static,
    C: Child,
{
    type State = Rc<RefCell<Option<C::State>>>;
    fn mount(self, slot: Slot) -> Self::State {
        let state: Self::State = Rc::default();
        let shared = state.clone();
        effect(move || {
            let child = self();
            // Nested effects belong to this run; what they read does not.
            untrack(|| {
                let taken = shared.borrow_mut().take();
                let next = match taken {
                    Some(mut s) => {
                        child.update(slot, &mut s);
                        s
                    }
                    None => child.mount(slot),
                };
                *shared.borrow_mut() = Some(next);
            });
        });
        state
    }
    fn update(self, slot: Slot, state: &mut Self::State) {
        // The effect behind the old closure was disposed with its owner.
        let old = state.borrow_mut().take();
        if let Some(old) = old {
            C::unmount(old, slot);
        }
        *state = self.mount(slot);
    }
    fn unmount(state: Self::State, slot: Slot) {
        let old = state.borrow_mut().take();
        if let Some(old) = old {
            C::unmount(old, slot);
        }
    }
}

macro_rules! signal_child {
    ($($name:ident)*) => {$(
        impl<T: Child + Clone> Child for $name<T> {
            type State = Rc<RefCell<Option<T::State>>>;
            fn mount(self, slot: Slot) -> Self::State {
                (move || self.get()).mount(slot)
            }
            fn update(self, slot: Slot, state: &mut Self::State) {
                (move || self.get()).update(slot, state)
            }
            fn unmount(state: Self::State, slot: Slot) {
                if let Some(old) = state.take() {
                    T::unmount(old, slot);
                }
            }
        }
    )*};
}
signal_child!(Signal ReadSignal Memo);

/// Show `view` while `condition` holds. The view is kept, not rebuilt, when the
/// condition is re-evaluated with the same result.
pub fn show<C: Child>(
    condition: impl Fn() -> bool + 'static,
    view: impl Fn() -> C + 'static,
) -> impl Child {
    let condition = memo(condition);
    move || condition.get().then(|| untrack(&view))
}

/// Like [`show`], with something to display otherwise.
pub fn show_or<A: Child, B: Child>(
    condition: impl Fn() -> bool + 'static,
    view: impl Fn() -> A + 'static,
    otherwise: impl Fn() -> B + 'static,
) -> impl Child {
    let condition = memo(condition);
    move || {
        if condition.get() { Either::A(untrack(&view)) } else { Either::B(untrack(&otherwise)) }
    }
}

/// One of two kinds of child, for branches with different types.
pub enum Either<A, B> {
    A(A),
    B(B),
}

impl<A: Child, B: Child> Child for Either<A, B> {
    /// Always `Some`, except while switching sides.
    type State = Option<Either<A::State, B::State>>;
    fn mount(self, slot: Slot) -> Self::State {
        Some(match self {
            Either::A(a) => Either::A(a.mount(slot)),
            Either::B(b) => Either::B(b.mount(slot)),
        })
    }
    fn update(self, slot: Slot, state: &mut Self::State) {
        match (self, &mut *state) {
            (Either::A(a), Some(Either::A(s))) => a.update(slot, s),
            (Either::B(b), Some(Either::B(s))) => b.update(slot, s),
            (new, _) => {
                Self::unmount(state.take(), slot);
                *state = new.mount(slot);
            }
        }
    }
    fn unmount(state: Self::State, slot: Slot) {
        match state {
            Some(Either::A(s)) => A::unmount(s, slot),
            Some(Either::B(s)) => B::unmount(s, slot),
            None => {}
        }
    }
}
