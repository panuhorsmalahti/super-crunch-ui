//! Reactive graph, ownership tree and op batch.
//!
//! Everything with a lifetime (signals, memos, effects, event handlers, cloned
//! template blocks, timers) is a slot in one slab, linked to its owner through
//! an intrusive list. Dependency edges live in a second slab. In steady state,
//! updates allocate nothing here.
//!
//! The rule that keeps this safe: user code (closures, `Drop` impls,
//! `PartialEq`) never runs while the runtime is borrowed.

use crate::event::Event;
use crate::proto::{self, op};
use std::any::Any;
use std::cell::RefCell;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Wake, Waker};

pub(crate) const NIL: u32 = u32::MAX;

/// Handler ids are packed as `version << 22 | slot` and must stay within 30
/// bits, so that JS engines store them as small integers.
const SLOT_BITS: u32 = 22;
const MAX_SLOTS: usize = 1 << SLOT_BITS;

/// Slot and version.
pub(crate) type Owner = (u32, u32);
pub(crate) const NOBODY: Owner = (NIL, 0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    Clean,
    /// An upstream memo may have changed.
    Check,
    Dirty,
}

pub(crate) type Task = Pin<Box<dyn Future<Output = ()>>>;
pub(crate) type Handler = Box<dyn FnMut(&Event)>;

pub(crate) enum Kind {
    Free,
    Scope,
    Flag(bool),
    Signal(Rc<dyn Any>),
    /// The closure recomputes the value and reports whether it changed.
    Memo(Rc<dyn Any>, Option<Box<dyn FnMut() -> bool>>),
    Effect(Option<Box<dyn FnMut()>>),
    Handler(Option<Handler>),
    Timer(Option<Box<dyn FnMut()>>, bool),
    Cleanup(Box<dyn FnOnce()>),
    Task(Option<Task>),
    Block { template: u32, base: u32 },
}

struct Slot {
    kind: Kind,
    version: u32,
    state: State,
    /// Creation order. Owners are always created before what they own.
    seq: u32,
    owner: u32,
    prev_sibling: u32,
    next_sibling: u32,
    first_child: u32,
    first_source: u32,
    /// Last source link confirmed during the current run.
    source_cursor: u32,
    first_sub: u32,
    last_sub: u32,
    /// Observers: id of the current run. Sources: id of the last run to read it.
    run: u32,
}

struct Link {
    source: u32,
    observer: u32,
    prev_sub: u32,
    next_sub: u32,
    next_source: u32,
}

#[derive(Default)]
struct TemplateInfo {
    defined: bool,
    bound: u32,
    free: Vec<u32>,
}

pub(crate) struct Runtime {
    slots: Vec<Slot>,
    free_slots: Vec<u32>,
    links: Vec<Link>,
    free_link: u32,
    observer: u32,
    /// Slot and version. The version tells when the owner died while its code
    /// was still running.
    owner: Owner,
    next_seq: u32,
    next_run: u32,
    queue: Vec<(u32, u32, u32)>,
    mark_stack: Vec<u32>,
    trash: Vec<Kind>,

    pub(crate) ops: Vec<u32>,
    pub(crate) strings: Vec<u8>,
    next_node: u32,
    templates: Vec<TemplateInfo>,
    names: Vec<bool>,
    /// Blocks disposed in this batch. Released at its end, so that every op in
    /// a batch can still refer to them.
    pending_free: Vec<(u32, u32)>,
    pending_focus: Option<(u32, bool)>,
    /// JS handles and callbacks dropped in this batch, as (release kind, id).
    pub(crate) released: Vec<(u32, u32)>,
    after_update: Vec<(Owner, Box<dyn FnOnce()>)>,
    ready_tasks: Vec<(u32, u32)>,
    batch_depth: u32,
    #[cfg(feature = "verify")]
    pub(crate) mirror: crate::mirror::Mirror,
}

thread_local! {
    static RT: RefCell<Runtime> = const { RefCell::new(Runtime::new()) };
}

#[inline]
pub(crate) fn rt<R>(f: impl FnOnce(&mut Runtime) -> R) -> R {
    RT.with(|r| f(&mut r.borrow_mut()))
}

/// For `Drop` impls, which can run while the thread is shutting down.
pub(crate) fn try_rt<R>(f: impl FnOnce(&mut Runtime) -> R) -> Option<R> {
    RT.try_with(|r| f(&mut r.borrow_mut())).ok()
}

pub(crate) fn utf16_len(bytes: &[u8]) -> u32 {
    // One unit per code point, plus one for each outside the BMP.
    bytes
        .iter()
        .map(|&b| (b as i8 >= -64) as u32 + (b >= 0xF0) as u32)
        .sum()
}

impl Runtime {
    const fn new() -> Self {
        Runtime {
            slots: Vec::new(),
            free_slots: Vec::new(),
            links: Vec::new(),
            free_link: NIL,
            observer: NIL,
            owner: NOBODY,
            next_seq: 0,
            next_run: 1,
            queue: Vec::new(),
            mark_stack: Vec::new(),
            trash: Vec::new(),
            ops: Vec::new(),
            strings: Vec::new(),
            next_node: proto::FIRST_FREE_ID,
            templates: Vec::new(),
            names: Vec::new(),
            pending_free: Vec::new(),
            pending_focus: None,
            released: Vec::new(),
            after_update: Vec::new(),
            ready_tasks: Vec::new(),
            batch_depth: 0,
            #[cfg(feature = "verify")]
            mirror: crate::mirror::Mirror::new(),
        }
    }

    // ---- slots -----------------------------------------------------------

    pub(crate) fn create(&mut self, kind: Kind, state: State) -> (u32, u32) {
        let (owner, version) = self.owner;
        self.create_in(if self.alive(owner, version) { owner } else { NIL }, kind, state)
    }

    fn create_in(&mut self, owner: u32, kind: Kind, state: State) -> (u32, u32) {
        let seq = self.next_seq;
        self.next_seq = seq.wrapping_add(1);
        let next_sibling = if owner == NIL { NIL } else { self.slots[owner as usize].first_child };
        let mut slot = Slot {
            kind,
            version: 0,
            state,
            seq,
            owner,
            prev_sibling: NIL,
            next_sibling,
            first_child: NIL,
            first_source: NIL,
            source_cursor: NIL,
            first_sub: NIL,
            last_sub: NIL,
            run: 0,
        };
        let id = match self.free_slots.pop() {
            Some(id) => {
                slot.version = self.slots[id as usize].version;
                self.slots[id as usize] = slot;
                id
            }
            None => {
                assert!(self.slots.len() < MAX_SLOTS, "super-crunch-ui: too many live reactive nodes");
                self.slots.push(slot);
                self.slots.len() as u32 - 1
            }
        };
        if next_sibling != NIL {
            self.slots[next_sibling as usize].prev_sibling = id;
        }
        if owner != NIL {
            self.slots[owner as usize].first_child = id;
        }
        (id, self.slots[id as usize].version)
    }

    #[inline]
    pub(crate) fn alive(&self, id: u32, version: u32) -> bool {
        self.slots.get(id as usize).is_some_and(|s| s.version == version && !matches!(s.kind, Kind::Free))
    }

    /// The value cell of a signal or memo.
    #[inline]
    pub(crate) fn value(&self, id: u32, version: u32) -> Option<Rc<dyn Any>> {
        let slot = self.slots.get(id as usize)?;
        match &slot.kind {
            Kind::Signal(v) | Kind::Memo(v, _) if slot.version == version => Some(v.clone()),
            _ => None,
        }
    }

    fn owner_ref(&self, slot: u32) -> Owner {
        if slot == NIL { NOBODY } else { (slot, self.slots[slot as usize].version) }
    }

    fn detach(&mut self, id: u32) {
        let (owner, prev, next) = {
            let s = &self.slots[id as usize];
            (s.owner, s.prev_sibling, s.next_sibling)
        };
        if prev != NIL {
            self.slots[prev as usize].next_sibling = next;
        } else if owner != NIL {
            self.slots[owner as usize].first_child = next;
        }
        if next != NIL {
            self.slots[next as usize].prev_sibling = prev;
        }
    }

    /// Free `id` and everything below it. `id` must already be detached.
    fn reap(&mut self, id: u32, trash: &mut Vec<Kind>) {
        let mut child = self.slots[id as usize].first_child;
        while child != NIL {
            let next = self.slots[child as usize].next_sibling;
            self.reap(child, trash);
            child = next;
        }
        self.drop_sources(id, NIL);
        while self.slots[id as usize].first_sub != NIL {
            let link = self.slots[id as usize].first_sub;
            let observer = self.links[link as usize].observer;
            self.remove_source_link(observer, link);
        }
        let slot = &mut self.slots[id as usize];
        slot.version = slot.version.wrapping_add(1);
        slot.first_child = NIL;
        slot.state = State::Clean;
        match std::mem::replace(&mut slot.kind, Kind::Free) {
            Kind::Block { template, base } => self.pending_free.push((template, base)),
            Kind::Scope | Kind::Free | Kind::Flag(_) => {}
            kind => {
                #[cfg(target_arch = "wasm32")]
                if matches!(kind, Kind::Timer(..)) {
                    crate::platform::stop_timer(id);
                }
                trash.push(kind)
            }
        }
        self.free_slots.push(id);
    }

    // ---- dependency edges ------------------------------------------------

    #[inline]
    pub(crate) fn track(&mut self, source: u32) {
        let observer = self.observer;
        if observer == NIL || matches!(self.slots[observer as usize].kind, Kind::Free) {
            return;
        }
        let run = self.slots[observer as usize].run;
        if self.slots[source as usize].run == run {
            return; // already read in this run
        }
        self.slots[source as usize].run = run;

        let cursor = self.slots[observer as usize].source_cursor;
        let expected = if cursor == NIL {
            self.slots[observer as usize].first_source
        } else {
            self.links[cursor as usize].next_source
        };
        if expected != NIL && self.links[expected as usize].source == source {
            self.slots[observer as usize].source_cursor = expected; // same as last run
            return;
        }

        let prev_sub = self.slots[source as usize].last_sub;
        let link = Link { source, observer, prev_sub, next_sub: NIL, next_source: expected };
        let id = if self.free_link != NIL {
            let id = self.free_link;
            self.free_link = self.links[id as usize].next_source;
            self.links[id as usize] = link;
            id
        } else {
            self.links.push(link);
            self.links.len() as u32 - 1
        };
        if prev_sub == NIL {
            self.slots[source as usize].first_sub = id;
        } else {
            self.links[prev_sub as usize].next_sub = id;
        }
        self.slots[source as usize].last_sub = id;
        if cursor == NIL {
            self.slots[observer as usize].first_source = id;
        } else {
            self.links[cursor as usize].next_source = id;
        }
        self.slots[observer as usize].source_cursor = id;
    }

    /// Remove the source links of `observer` that come after `after`.
    fn drop_sources(&mut self, observer: u32, after: u32) {
        let mut link = if after == NIL {
            std::mem::replace(&mut self.slots[observer as usize].first_source, NIL)
        } else {
            std::mem::replace(&mut self.links[after as usize].next_source, NIL)
        };
        while link != NIL {
            let next = self.links[link as usize].next_source;
            self.unsubscribe(link);
            link = next;
        }
    }

    fn remove_source_link(&mut self, observer: u32, link: u32) {
        let next = self.links[link as usize].next_source;
        let mut prev = NIL;
        let mut cur = self.slots[observer as usize].first_source;
        while cur != link {
            prev = cur;
            cur = self.links[cur as usize].next_source;
        }
        if prev == NIL {
            self.slots[observer as usize].first_source = next;
        } else {
            self.links[prev as usize].next_source = next;
        }
        if self.slots[observer as usize].source_cursor == link {
            self.slots[observer as usize].source_cursor = prev;
        }
        self.unsubscribe(link);
    }

    fn unsubscribe(&mut self, id: u32) {
        let Link { source, prev_sub, next_sub, .. } = self.links[id as usize];
        if prev_sub == NIL {
            self.slots[source as usize].first_sub = next_sub;
        } else {
            self.links[prev_sub as usize].next_sub = next_sub;
        }
        if next_sub == NIL {
            self.slots[source as usize].last_sub = prev_sub;
        } else {
            self.links[next_sub as usize].prev_sub = prev_sub;
        }
        self.links[id as usize].next_source = self.free_link;
        self.free_link = id;
    }

    /// Tell the observers of `source` that it changed.
    pub(crate) fn notify(&mut self, source: u32) {
        self.mark_subs(source, State::Dirty);
        while let Some(id) = self.mark_stack.pop() {
            self.mark_subs(id, State::Check);
        }
    }

    fn mark_subs(&mut self, source: u32, state: State) {
        let mut link = self.slots[source as usize].first_sub;
        while link != NIL {
            let Link { observer, next_sub, .. } = self.links[link as usize];
            let slot = &mut self.slots[observer as usize];
            if slot.state == State::Clean {
                match slot.kind {
                    Kind::Effect(_) => self.queue.push((slot.seq, observer, slot.version)),
                    _ => self.mark_stack.push(observer),
                }
                slot.state = state;
            } else if state == State::Dirty {
                slot.state = State::Dirty;
            }
            link = next_sub;
        }
    }

    /// A memo changed: its observers have to re-run rather than just check.
    /// Those that are `Clean` pulled the new value themselves.
    fn promote_subs(&mut self, memo: u32) {
        let mut link = self.slots[memo as usize].first_sub;
        while link != NIL {
            let Link { observer, next_sub, .. } = self.links[link as usize];
            let state = &mut self.slots[observer as usize].state;
            if *state == State::Check {
                *state = State::Dirty;
            }
            link = next_sub;
        }
    }

    // ---- op batch --------------------------------------------------------

    #[inline]
    pub(crate) fn emit<const N: usize>(&mut self, words: [u32; N]) {
        self.ops.extend_from_slice(&words);
    }

    /// Append a string operand.
    #[inline(never)]
    pub(crate) fn emit_str(&mut self, s: &str) {
        self.emit_str_with(|out| out.extend_from_slice(s.as_bytes()));
    }

    #[inline]
    pub(crate) fn emit_str_with(&mut self, write: impl FnOnce(&mut Vec<u8>)) {
        let start = self.strings.len();
        write(&mut self.strings);
        let len = utf16_len(&self.strings[start..]);
        self.ops.push(len);
    }

    pub(crate) fn name(&mut self, id: u32, text: &str) -> u32 {
        let i = id as usize;
        if self.names.len() <= i {
            self.names.resize(i + 1, false);
        }
        if !self.names[i] {
            self.names[i] = true;
            self.emit([op::DEF_NAME, id]);
            self.emit_str(text);
        }
        id
    }

    /// Clone a template and return the id of its first bound node.
    pub(crate) fn clone_template(&mut self, id: u32, bound: u32, define: impl FnOnce(&mut Self)) -> u32 {
        let i = id as usize;
        if self.templates.len() <= i {
            self.templates.resize_with(i + 1, Default::default);
        }
        if !self.templates[i].defined {
            self.templates[i].defined = true;
            self.templates[i].bound = bound;
            self.emit([op::DEF_TEMPLATE, id, 0]);
            let start = self.ops.len();
            define(self);
            self.ops[start - 1] = (self.ops.len() - start) as u32;
        }
        let base = self.templates[i].free.pop().unwrap_or_else(|| {
            let base = self.next_node;
            self.next_node += bound;
            base
        });
        self.emit([op::CLONE, id, base]);
        self.create(Kind::Block { template: id, base }, State::Clean);
        base
    }

    pub(crate) fn focus(&mut self, node: u32, select: bool) {
        self.pending_focus = Some((node, select));
    }

    pub(crate) fn begin_batch(&mut self) {
        self.ops.clear();
        self.strings.clear();
    }

    pub(crate) fn end_batch(&mut self) {
        // Last, because an element can only be focused once it is attached.
        if let Some((node, select)) = self.pending_focus.take() {
            self.emit([op::FOCUS, node, select as u32]);
        }
        let mut pending = std::mem::take(&mut self.pending_free);
        for (template, base) in pending.drain(..) {
            let info = &mut self.templates[template as usize];
            info.free.push(base);
            let bound = info.bound;
            self.emit([op::FREE, base, bound]);
        }
        self.pending_free = pending;
        let mut released = std::mem::take(&mut self.released);
        for (kind, id) in released.drain(..) {
            self.emit([op::RELEASE, kind, id]);
            if kind == proto::release::CALLBACK {
                crate::js::callback_released(id);
            }
        }
        self.released = released;
        #[cfg(feature = "verify")]
        self.mirror.apply(&self.ops, &self.strings);
    }

    /// (live slots, live node ids), for leak checks.
    pub(crate) fn live(&self) -> (usize, usize) {
        let free: usize = self.templates.iter().map(|t| t.free.len() * t.bound as usize).sum();
        (
            self.slots.len() - self.free_slots.len(),
            (self.next_node - proto::FIRST_FREE_ID) as usize - free,
        )
    }
}

// ---- operations that run user code ---------------------------------------

fn empty_trash(mut trash: Vec<Kind>) {
    for kind in trash.drain(..) {
        if let Kind::Cleanup(f) = kind {
            untrack(f);
        }
    }
    rt(|r| r.trash = trash);
}

pub(crate) fn dispose(id: u32, version: u32) {
    let trash = rt(|r| {
        let mut trash = std::mem::take(&mut r.trash);
        if r.alive(id, version) {
            r.detach(id);
            r.reap(id, &mut trash);
        }
        trash
    });
    empty_trash(trash);
}

fn dispose_children(id: u32) {
    let trash = rt(|r| {
        let mut child = std::mem::replace(&mut r.slots[id as usize].first_child, NIL);
        if child == NIL {
            return None;
        }
        let mut trash = std::mem::take(&mut r.trash);
        while child != NIL {
            let next = r.slots[child as usize].next_sibling;
            r.reap(child, &mut trash);
            child = next;
        }
        Some(trash)
    });
    if let Some(trash) = trash {
        empty_trash(trash);
    }
}

/// Run `f` with the given owner and observer, then restore the previous ones.
pub(crate) fn with_context<R>(owner: Owner, observer: u32, f: impl FnOnce() -> R) -> R {
    let prev = rt(|r| {
        let prev = (r.owner, r.observer);
        (r.owner, r.observer) = (owner, observer);
        prev
    });
    let result = f();
    rt(|r| (r.owner, r.observer) = prev);
    result
}

pub(crate) fn current_owner() -> Owner {
    rt(|r| r.owner)
}

/// Run `f` without subscribing the surrounding effect to what it reads.
pub fn untrack<R>(f: impl FnOnce() -> R) -> R {
    with_context(current_owner(), NIL, f)
}

/// Run `f` so that what it creates belongs to this slot, and reads subscribe
/// nothing.
pub(crate) fn with_owner<R>(id: u32, version: u32, f: impl FnOnce() -> R) -> R {
    with_context((id, version), NIL, f)
}

/// An owner that is disposed by hand rather than by an effect re-running.
#[derive(Clone, Copy)]
pub(crate) struct Scope {
    id: u32,
    version: u32,
}

impl Scope {
    pub(crate) fn new() -> Self {
        let (id, version) = rt(|r| r.create(Kind::Scope, State::Clean));
        Scope { id, version }
    }

    pub(crate) fn run<R>(self, f: impl FnOnce() -> R) -> R {
        with_context((self.id, self.version), NIL, f)
    }

    /// A signal that holds a `bool`, without the allocation of a general one.
    pub(crate) fn flag(self, value: bool) -> Flag {
        let (id, version) = rt(|r| {
            let owner = if r.alive(self.id, self.version) { self.id } else { NIL };
            r.create_in(owner, Kind::Flag(value), State::Clean)
        });
        Flag { id, version }
    }
}

/// See [`Scope::flag`].
#[derive(Clone, Copy)]
pub(crate) struct Flag {
    id: u32,
    version: u32,
}

impl Flag {
    /// Read, and subscribe.
    pub(crate) fn get(self) -> bool {
        rt(|r| match r.slots.get(self.id as usize) {
            Some(&Slot { kind: Kind::Flag(value), version, .. }) if version == self.version => {
                r.track(self.id);
                value
            }
            _ => false,
        })
    }

    pub(crate) fn set(self, value: bool) {
        rt(|r| match r.slots.get_mut(self.id as usize) {
            Some(Slot { kind: Kind::Flag(current), version, .. }) if *version == self.version && *current != value => {
                *current = value;
                r.notify(self.id);
            }
            _ => {}
        });
    }

    pub(crate) fn has_subs(self) -> bool {
        rt(|r| r.alive(self.id, self.version) && r.slots[self.id as usize].first_sub != NIL)
    }

    pub(crate) fn dispose(self) {
        dispose(self.id, self.version);
    }
}

/// Run an observer's closure, recording what it reads.
fn observe<R>(id: u32, f: impl FnOnce() -> R) -> R {
    dispose_children(id);
    let version = rt(|r| {
        let run = r.next_run;
        r.next_run = run.wrapping_add(1).max(1);
        let slot = &mut r.slots[id as usize];
        slot.run = run;
        slot.source_cursor = NIL;
        slot.version
    });
    let result = with_context((id, version), id, f);
    rt(|r| {
        if r.alive(id, version) {
            let cursor = r.slots[id as usize].source_cursor;
            r.drop_sources(id, cursor);
        }
    });
    result
}

/// Bring a memo or effect up to date.
pub(crate) fn refresh(id: u32) {
    let state = rt(|r| r.slots[id as usize].state);
    if state == State::Clean {
        return;
    }
    if state == State::Check {
        // Refresh upstream memos; one that changed marks this node dirty.
        let mut link = rt(|r| r.slots[id as usize].first_source);
        while link != NIL {
            let (source, is_memo, next) = rt(|r| {
                let l = &r.links[link as usize];
                (l.source, matches!(r.slots[l.source as usize].kind, Kind::Memo(..)), l.next_source)
            });
            if is_memo {
                refresh(source);
                if rt(|r| r.slots[id as usize].state) == State::Dirty {
                    break;
                }
            }
            link = next;
        }
    }

    enum Work {
        Nothing,
        Memo(Box<dyn FnMut() -> bool>),
        Effect(Box<dyn FnMut()>),
    }
    let (work, version) = rt(|r| {
        let slot = &mut r.slots[id as usize];
        let dirty = std::mem::replace(&mut slot.state, State::Clean) == State::Dirty;
        let work = match &mut slot.kind {
            _ if !dirty => Work::Nothing,
            Kind::Memo(_, f) => Work::Memo(f.take().expect("super-crunch-ui: memo depends on itself")),
            Kind::Effect(f) => f.take().map_or(Work::Nothing, Work::Effect),
            _ => Work::Nothing,
        };
        (work, slot.version)
    });
    match work {
        Work::Nothing => {}
        Work::Memo(mut f) => {
            let changed = observe(id, &mut f);
            rt(|r| {
                if r.alive(id, version) {
                    if let Kind::Memo(_, slot) = &mut r.slots[id as usize].kind {
                        *slot = Some(f);
                    }
                    if changed {
                        r.promote_subs(id);
                    }
                }
            });
        }
        Work::Effect(mut f) => {
            observe(id, &mut f);
            // If the effect disposed itself, `f` is dropped here, outside `rt`.
            let _unused = rt(|r| {
                if r.alive(id, version)
                    && let Kind::Effect(slot) = &mut r.slots[id as usize].kind
                {
                    return slot.replace(f);
                }
                Some(f)
            });
        }
    }
}

/// Run queued effects until none are left.
pub fn flush() {
    let mut rounds = 0;
    loop {
        let mut queue = rt(|r| std::mem::take(&mut r.queue));
        if queue.is_empty() {
            break;
        }
        rounds += 1;
        assert!(rounds < 1000, "super-crunch-ui: effects keep triggering each other");
        // Owners first: re-running one disposes the effects it owns.
        if !queue.is_sorted() {
            queue.sort_unstable();
        }
        for &(_, id, version) in &queue {
            if rt(|r| r.alive(id, version)) {
                refresh(id);
            }
        }
        queue.clear();
        rt(|r| {
            if r.queue.is_empty() {
                r.queue = queue; // keep the allocation
            }
        });
    }
}

/// Run `f` as one batch: effects and DOM ops are produced once, at the end.
///
/// JS can call back into wasm while wasm is waiting for it. Such a nested call
/// becomes part of the batch that is already open.
pub fn run_batch<R>(f: impl FnOnce() -> R) -> R {
    let outermost = rt(|r| {
        r.batch_depth += 1;
        if r.batch_depth == 1 {
            r.begin_batch();
        }
        r.batch_depth == 1
    });
    let result = with_context(NOBODY, NIL, f);
    if outermost {
        loop {
            flush();
            if !poll_tasks() {
                break;
            }
        }
        rt(|r| r.end_batch());
    }
    rt(|r| r.batch_depth -= 1);
    result
}

/// Run `f` once the DOM reflects the current state, to measure layout for
/// example. State it changes is applied right after, before the next paint.
/// Does not run if the surrounding component is gone by then.
pub fn after_update(f: impl FnOnce() + 'static) {
    rt(|r| r.after_update.push((r.owner, Box::new(f))));
}

pub(crate) fn has_after_update() -> bool {
    rt(|r| !r.after_update.is_empty())
}

pub(crate) fn run_after_update() {
    for (owner, f) in rt(|r| std::mem::take(&mut r.after_update)) {
        if owner == NOBODY || rt(|r| r.alive(owner.0, owner.1)) {
            with_context(owner, NIL, f);
        }
    }
}

struct TaskWaker(u32, u32);

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        rt(|r| r.ready_tasks.push((self.0, self.1)));
    }
}

/// Run a future to completion. It is dropped, and so cancelled, together with
/// the component, row or effect run that spawned it.
pub fn spawn(future: impl Future<Output = ()> + 'static) {
    let task: Task = Box::pin(future);
    rt(|r| {
        let id = r.create(Kind::Task(Some(task)), State::Clean);
        r.ready_tasks.push(id);
    });
}

/// Poll the tasks that were woken. False if there were none.
fn poll_tasks() -> bool {
    let ready = rt(|r| std::mem::take(&mut r.ready_tasks));
    for &(id, version) in &ready {
        let task = rt(|r| match r.slots.get_mut(id as usize) {
            Some(Slot { kind: Kind::Task(task), version: v, .. }) if *v == version => task.take(),
            _ => None,
        });
        let Some(mut task) = task else { continue };
        let waker = Waker::from(Arc::new(TaskWaker(id, version)));
        // What the task creates belongs to it.
        let done = with_context((id, version), NIL, || task.as_mut().poll(&mut Context::from_waker(&waker)).is_ready());
        if done {
            drop(task);
            dispose(id, version);
        } else {
            let _unused = rt(|r| {
                if r.alive(id, version)
                    && let Kind::Task(slot) = &mut r.slots[id as usize].kind
                {
                    return slot.replace(task);
                }
                Some(task)
            });
        }
    }
    !ready.is_empty()
}

pub(crate) fn add_handler(f: Handler) -> u32 {
    let (id, version) = rt(|r| r.create(Kind::Handler(Some(f)), State::Clean));
    (version & 0xFF) << SLOT_BITS | id
}

/// Run the handlers on an event's path. Ids whose handler is gone are skipped.
pub(crate) fn run_handlers(ids: &[u32], event: &Event) {
    for &packed in ids {
        let id = packed & (MAX_SLOTS as u32 - 1);
        let taken = rt(|r| {
            let slot = r.slots.get_mut(id as usize)?;
            if slot.version & 0xFF != packed >> SLOT_BITS {
                return None;
            }
            match &mut slot.kind {
                Kind::Handler(f) => f.take().map(|f| (f, slot.version, slot.owner)),
                _ => None,
            }
            .map(|(f, version, owner)| (f, version, r.owner_ref(owner)))
        });
        let Some((mut f, version, owner)) = taken else { continue };
        // What it creates or spawns belongs to the component it is part of.
        with_context(owner, NIL, || f(event));
        let _unused = rt(|r| {
            if r.alive(id, version)
                && let Kind::Handler(slot) = &mut r.slots[id as usize].kind
            {
                return slot.replace(f);
            }
            Some(f)
        });
        if event.propagation_stopped() {
            break;
        }
    }
}

pub(crate) fn run_timer(id: u32) {
    let taken = rt(|r| {
        let slot = r.slots.get_mut(id as usize)?;
        match &mut slot.kind {
            Kind::Timer(f, repeat) => f.take().map(|f| (f, *repeat, slot.version, slot.owner)),
            _ => None,
        }
        .map(|(f, repeat, version, owner)| (f, repeat, version, r.owner_ref(owner)))
    });
    let Some((mut f, repeat, version, owner)) = taken else { return };
    with_context(owner, NIL, &mut f);
    if repeat {
        let _unused = rt(|r| {
            if r.alive(id, version)
                && let Kind::Timer(slot, _) = &mut r.slots[id as usize].kind
            {
                return slot.replace(f);
            }
            Some(f)
        });
    } else {
        dispose(id, version);
    }
}

/// Run `f` when the surrounding component, row or effect run goes away.
pub fn on_cleanup(f: impl FnOnce() + 'static) {
    rt(|r| r.create(Kind::Cleanup(Box::new(f)), State::Clean));
}

/// (live reactive slots, live DOM node ids). Useful for spotting leaks.
pub fn live_counts() -> (usize, usize) {
    rt(|r| r.live())
}
