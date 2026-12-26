//! DOM events, as seen by handlers.

use crate::proto::{EVENT_HEADER, dispatch_flag, event_flag};
use crate::runtime;
use std::cell::{Cell, RefCell};

/// The event being handled. Everything is copied out of the browser's event
/// before wasm is called, so reading a field is free.
#[derive(Default)]
pub struct Event {
    flags: u32,
    button: u32,
    client: (f64, f64),
    delta_y: f64,
    key: String,
    value: String,
    result: Cell<u32>,
}

impl Event {
    /// `value` of the target, if it is a form control.
    pub fn value(&self) -> &str {
        &self.value
    }
    /// `checked` of the target, if it is a checkbox or radio button.
    pub fn checked(&self) -> bool {
        self.flags & event_flag::CHECKED != 0
    }
    /// `KeyboardEvent.key`; empty for other events.
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn repeat(&self) -> bool {
        self.flags & event_flag::REPEAT != 0
    }
    pub fn ctrl(&self) -> bool {
        self.flags & event_flag::CTRL != 0
    }
    pub fn shift(&self) -> bool {
        self.flags & event_flag::SHIFT != 0
    }
    pub fn alt(&self) -> bool {
        self.flags & event_flag::ALT != 0
    }
    pub fn meta(&self) -> bool {
        self.flags & event_flag::META != 0
    }
    pub fn button(&self) -> u32 {
        self.button
    }
    pub fn client_x(&self) -> f64 {
        self.client.0
    }
    pub fn client_y(&self) -> f64 {
        self.client.1
    }
    pub fn delta_y(&self) -> f64 {
        self.delta_y
    }
    /// Has no effect on touch, wheel and scroll events, whose listeners are
    /// passive so that they cannot delay scrolling.
    pub fn prevent_default(&self) {
        self.result.set(self.result.get() | dispatch_flag::PREVENT_DEFAULT);
    }
    /// Skip the handlers on ancestors of this element.
    pub fn stop_propagation(&self) {
        self.result.set(self.result.get() | dispatch_flag::STOP_PROPAGATION);
    }
    pub(crate) fn propagation_stopped(&self) -> bool {
        self.result.get() & dispatch_flag::STOP_PROPAGATION != 0
    }

    /// Build an event by hand, for tests.
    pub fn with_value(value: &str) -> Self {
        Event { value: value.into(), ..Default::default() }
    }

    fn decode(record: &[u8]) -> (Self, Vec<u32>) {
        let word = |i: usize| u32::from_le_bytes(record[i * 4..i * 4 + 4].try_into().unwrap());
        let float = |at: usize| f64::from_le_bytes(record[at..at + 8].try_into().unwrap());
        let count = word(0) as usize;
        let handlers = (0..count).map(|i| word(EVENT_HEADER / 4 + i)).collect();
        let strings = &record[EVENT_HEADER + count * 4..];
        let (key, rest) = strings.split_at(word(3) as usize);
        let text = |bytes| String::from_utf8_lossy(bytes).into_owned();
        let event = Event {
            flags: word(1),
            button: word(2),
            client: (float(24), float(32)),
            delta_y: float(40),
            key: text(key),
            value: text(&rest[..word(4) as usize]),
            result: Cell::new(0),
        };
        (event, handlers)
    }
}

thread_local! {
    static RECORD: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

/// Memory for JS to write the next event record into.
pub(crate) fn buffer(bytes: usize) -> *mut u8 {
    RECORD.with_borrow_mut(|r| {
        let words = bytes.div_ceil(8);
        if r.len() < words {
            r.resize(words, 0);
        }
        r.as_mut_ptr().cast()
    })
}

/// Handle the event in the buffer. Returns `dispatch_flag`s.
pub(crate) fn dispatch() -> u32 {
    let (event, handlers) = RECORD.with_borrow(|r| {
        // SAFETY: plain bytes, inside the allocation, and u8 has no alignment.
        let bytes = unsafe { std::slice::from_raw_parts(r.as_ptr().cast::<u8>(), r.len() * 8) };
        Event::decode(bytes)
    });
    dispatch_to(&handlers, &event)
}

pub(crate) fn dispatch_to(handlers: &[u32], event: &Event) -> u32 {
    runtime::run_batch(|| runtime::run_handlers(handlers, event));
    event.result.get()
}
