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
    /// What a view keeps of this child to evaluate it again: see [`Part`].
    type Part: Part;
    /// Text and the like: an update compares with the previous value and at
    /// most writes one string. A closure returning such a value is evaluated in
    /// its view's effect; one returning anything else gets an effect of its own.
    const INLINE: bool = false;
    fn mount(self, slot: Slot) -> Self::State;
    /// Replace what an earlier value of the same type put in this slot.
    fn update(self, slot: Slot, state: &mut Self::State);
    fn unmount(state: Self::State, slot: Slot);
    /// Mount as a direct child of a view.
    fn part(self, slot: Slot) -> Self::Part;
}

/// A binding of a view that depends on signals: `{move || ..}` between tags or
/// as an attribute. A view evaluates all of its parts in one effect, so
/// creating it takes one reactive node, not one per binding. Each part writes
/// to the DOM only if its own value changed.
///
/// The price is that all of them are evaluated when any of their signals
/// changes. For an expensive one, use a [`memo`].
pub trait Part: 'static {
    /// False if there is nothing to evaluate again.
    const DYNAMIC: bool;
    fn run(&mut self);
}

impl Part for () {
    const DYNAMIC: bool = false;
    #[inline]
    fn run(&mut self) {}
}

/// The parts of a view form a tree of pairs: `((first, second), (third, fourth))`.
impl<A: Part, B: Part> Part for (A, B) {
    const DYNAMIC: bool = A::DYNAMIC || B::DYNAMIC;
    #[inline]
    fn run(&mut self) {
        self.0.run();
        self.1.run();
    }
}

/// Start the effect that evaluates the parts of a view.
pub(crate) fn group<P: Part>(mut parts: P) {
    if P::DYNAMIC {
        effect(move || parts.run());
    }
}

/// Where a part gets its value: a closure, or a signal.
pub trait Read<T>: 'static {
    fn read(&self) -> T;
}

impl<T, F: Fn() -> T + 'static> Read<T> for F {
    #[inline]
    fn read(&self) -> T {
        self()
    }
}

/// A `{closure}` or `{signal}` between tags, as a part of its view.
pub enum Computed<R, C: Child> {
    /// Evaluated in the view's effect.
    Inline { read: R, slot: Slot, state: Option<C::State> },
    /// Whatever builds nodes has an effect of its own, and is not rebuilt
    /// because something else in the view changed.
    Mounted,
}

impl<R: Read<C>, C: Child> Part for Computed<R, C> {
    const DYNAMIC: bool = C::INLINE;
    #[inline]
    fn run(&mut self) {
        if let Computed::Inline { read, slot, state } = self {
            let child = read.read();
            match state {
                Some(state) => child.update(*slot, state),
                None => *state = Some(child.mount(*slot)),
            }
        }
    }
}

/// `part` for everything that is mounted once and does not change by itself.
macro_rules! mounted_once {
    () => {
        type Part = ();
        fn part(self, slot: Slot) {
            // The state only matters to an owner that updates the child later.
            let _state = self.mount(slot);
        }
    };
}
pub(crate) use mounted_once;

fn set_text(slot: Slot, write: impl FnOnce(&mut Vec<u8>)) {
    rt(|r| {
        r.emit([op::SET_TEXT, slot.anchor]);
        r.emit_str_with(write);
    });
}

/// Out of line: this is behind every piece of text in every view.
#[inline(never)]
fn set_text_to(slot: Slot, text: &str) {
    rt(|r| {
        r.emit([op::SET_TEXT, slot.anchor]);
        r.emit_str(text);
    });
}

/// Text is written into the anchor itself, so it needs no node of its own.
macro_rules! text_child {
    ($($ty:ty: $value:ident, $slot:ident => $write:expr;)*) => {$(
        impl Child for $ty {
            type State = Self;
            const INLINE: bool = true;
            mounted_once!();
            fn mount(self, $slot: Slot) -> Self {
                let $value = &self;
                $write;
                self
            }
            fn update(self, slot: Slot, state: &mut Self) {
                if *state != self {
                    *state = self.mount(slot);
                }
            }
            fn unmount(_: Self, slot: Slot) {
                set_text_to(slot, "");
            }
        }
    )*};
}

/// A number in decimal, written into `buffer`: 20 bytes hold any `u64`, and
/// any `i64` with its sign.
pub(crate) fn digits(buffer: &mut [u8; 20], negative: bool, mut n: u64) -> &str {
    let mut at = buffer.len();
    loop {
        at -= 1;
        buffer[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if negative {
        at -= 1;
        buffer[at] = b'-';
    }
    std::str::from_utf8(&buffer[at..]).unwrap_or_default()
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
    &'static str: v, slot => set_text_to(slot, v);
    String: v, slot => set_text_to(slot, v);
    Rc<str>: v, slot => set_text_to(slot, v);
    char: v, slot => set_text_to(slot, v.encode_utf8(&mut [0; 4]));
    u8: v, slot => set_text_to(slot, digits(&mut [0; 20], false, *v as u64));
    u16: v, slot => set_text_to(slot, digits(&mut [0; 20], false, *v as u64));
    u32: v, slot => set_text_to(slot, digits(&mut [0; 20], false, *v as u64));
    u64: v, slot => set_text_to(slot, digits(&mut [0; 20], false, *v));
    usize: v, slot => set_text_to(slot, digits(&mut [0; 20], false, *v as u64));
    i8: v, slot => set_text_to(slot, digits(&mut [0; 20], *v < 0, v.unsigned_abs() as u64));
    i16: v, slot => set_text_to(slot, digits(&mut [0; 20], *v < 0, v.unsigned_abs() as u64));
    i32: v, slot => set_text_to(slot, digits(&mut [0; 20], *v < 0, v.unsigned_abs() as u64));
    i64: v, slot => set_text_to(slot, digits(&mut [0; 20], *v < 0, v.unsigned_abs()));
    isize: v, slot => set_text_to(slot, digits(&mut [0; 20], *v < 0, v.unsigned_abs() as u64));
    f32: v, slot => set_text(slot, |out| write_display(out, v));
    f64: v, slot => set_text(slot, |out| write_display(out, v));
}

impl Child for View {
    type State = View;
    mounted_once!();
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
    mounted_once!();
    fn mount(self, _: Slot) {}
    fn update(self, _: Slot, _: &mut ()) {}
    fn unmount(_: (), _: Slot) {}
}

impl<C: Child> Child for Option<C> {
    type State = Option<C::State>;
    const INLINE: bool = C::INLINE;
    mounted_once!();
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
    mounted_once!();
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
    type Part = Computed<F, C>;
    fn part(self, slot: Slot) -> Self::Part {
        if C::INLINE {
            Computed::Inline { read: self, slot, state: None }
        } else {
            let _state = self.mount(slot);
            Computed::Mounted
        }
    }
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
        impl<T: Clone + 'static> Read<T> for $name<T> {
            #[inline]
            fn read(&self) -> T {
                self.get()
            }
        }

        impl<T: Child + Clone> Child for $name<T> {
            type State = Rc<RefCell<Option<T::State>>>;
            type Part = Computed<Self, T>;
            fn part(self, slot: Slot) -> Self::Part {
                if T::INLINE {
                    Computed::Inline { read: self, slot, state: None }
                } else {
                    let _state = self.mount(slot);
                    Computed::Mounted
                }
            }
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
    const INLINE: bool = A::INLINE && B::INLINE;
    mounted_once!();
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
