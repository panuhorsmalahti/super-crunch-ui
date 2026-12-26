//! The binary protocol between a wasm module and the JS runtime.
//!
//! A batch is a stream of `u32` words plus one UTF-8 string heap. Every `str`
//! operand is a single word holding the string's length in UTF-16 code units;
//! the contents are consumed from the heap strictly in order. That lets JS
//! decode the whole heap with one call and slice it by index.
//!
//! Nothing here is Rust specific. See `PROTOCOL.md`; `js/index.js` holds the
//! other copy of these constants, and `ABI_VERSION` must change with them.

pub const ABI_VERSION: u32 = 2;

/// The element the app is mounted in.
pub const ROOT: u32 = 0;
/// An empty text node at the end of the root. All insertion is "before a node".
pub const ROOT_ANCHOR: u32 = 1;
pub const FIRST_FREE_ID: u32 = 2;

pub mod op {
    pub const DEF_NAME: u32 = 1; // name, str
    pub const DEF_TEMPLATE: u32 = 2; // template, word count, template words...
    pub const CLONE: u32 = 3; // template, base id
    pub const SET_TEXT: u32 = 4; // node, str
    pub const SET_ATTR: u32 = 5; // node, name, str
    pub const DEL_ATTR: u32 = 6; // node, name
    pub const SET_PROP_STR: u32 = 7; // node, name, str
    pub const SET_PROP_BOOL: u32 = 8; // node, name, 0|1
    pub const TOGGLE_CLASS: u32 = 9; // node, name, 0|1
    pub const SET_STYLE: u32 = 10; // node, name, str (empty removes)
    pub const LISTEN: u32 = 11; // node, event name, handler
    pub const INSERT: u32 = 12; // node, before
    pub const REMOVE: u32 = 13; // node
    pub const MOVE_RANGE: u32 = 14; // first, last, before
    pub const REMOVE_RANGE: u32 = 15; // first, last
    pub const CLEAR: u32 = 16; // anchor: remove all of its siblings
    pub const FOCUS: u32 = 17; // node, 0|1 (select contents)
    pub const FREE: u32 = 18; // base id, count
    pub const INVOKE: u32 = 19; // invoke op, target, name pointer, name length, arg words, args...
    pub const RELEASE: u32 = 20; // release kind, id
    pub const OPAQUE: u32 = 21; // node: its contents belong to other code
    pub const ONLY_CLASS: u32 = 22; // node, name, 0|1: the element's one possible class
}

/// Words inside `DEF_TEMPLATE`. Bound nodes get ids `base`, `base + 1`, ... in
/// document order.
pub mod tmpl {
    pub const OPEN: u32 = 1; // namespace (0 html, 1 svg, 2 mathml), str tag
    pub const ATTR: u32 = 2; // str name, str value
    pub const TEXT: u32 = 3; // str
    pub const HOLE: u32 = 4; // empty text node, bound
    pub const BIND: u32 = 5; // bind the innermost open node
    pub const CLOSE: u32 = 6;
    pub const FRAGMENT: u32 = 7; // open a document fragment
}

/// Fixed part of the event record, in bytes. Handler ids follow it, then the
/// UTF-8 bytes of `key` and `value`.
pub const EVENT_HEADER: usize = 64;

pub mod event_flag {
    pub const CTRL: u32 = 1;
    pub const SHIFT: u32 = 2;
    pub const ALT: u32 = 4;
    pub const META: u32 = 8;
    pub const CHECKED: u32 = 16;
    pub const REPEAT: u32 = 32;
}

pub mod dispatch_flag {
    pub const PREVENT_DEFAULT: u32 = 1;
    pub const STOP_PROPAGATION: u32 = 2;
}

/// Access to JS objects: `ww.js_invoke`, and `op::INVOKE` for queued calls.
pub mod invoke {
    pub const GET: u32 = 0; // target[name]
    pub const SET: u32 = 1; // target[name] = arg 0
    pub const CALL: u32 = 2; // target[name](...args)
    pub const NEW: u32 = 3; // new target[name](...args)
    pub const APPLY: u32 = 4; // target(...args)
    pub const INSTANCE_OF: u32 = 5; // target instanceof globalThis[name]
    pub const HAS: u32 = 6; // name in target
    pub const GET_KEY: u32 = 7; // target[arg 0]
    pub const SET_KEY: u32 = 8; // target[arg 0] = arg 1
    pub const DELETE: u32 = 9; // delete target[arg 0]
}

/// Tagged values. In a synchronous call, strings and typed arrays point into
/// wasm memory. In a queued one, strings are in the batch's string heap and
/// typed arrays follow inline, because their memory may be gone by then.
pub mod value {
    pub const UNDEFINED: u32 = 0;
    pub const NULL: u32 = 1;
    pub const FALSE: u32 = 2;
    pub const TRUE: u32 = 3;
    pub const INT: u32 = 4; // i32
    pub const NUMBER: u32 = 5; // f64: low word, high word
    pub const STRING: u32 = 6; // pointer, byte length | str
    pub const OBJECT: u32 = 7; // handle
    pub const CALLBACK: u32 = 8; // callback id
    pub const NODE: u32 = 9; // DOM node id
    pub const TYPED: u32 = 10; // kind, pointer, elements | kind, bytes, words...
    pub const ARRAY: u32 = 11; // count, values...
    pub const RECORD: u32 = 12; // count, (STATIC key, value)...
    pub const BIGINT: u32 = 13; // i64: low word, high word
    pub const STATIC: u32 = 14; // pointer, byte length; JS caches the string
    pub const MISSING: u32 = 15; // an optional argument left out; dropped at the end
}

pub mod release {
    pub const OBJECT: u32 = 0;
    pub const CALLBACK: u32 = 1;
}
