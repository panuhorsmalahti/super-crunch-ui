//! Attributes, properties, classes, styles, event listeners and node refs.

use crate::event::Event;
use crate::proto::op;
use crate::runtime::{self, rt};
use crate::signal::{Memo, ReadSignal, Signal, effect};
use crate::template::Name;
use crate::view::{Part, Read, digits, group, write_display};
use std::rc::Rc;

/// Which part of an element a `name={value}` in a view refers to.
#[derive(Clone, Copy, PartialEq)]
pub enum Target {
    /// `true` is an empty attribute; `false` and `None` remove it.
    Attr,
    /// `aria-*`: booleans are spelled out.
    Aria,
    Prop,
    Class,
    /// The element has no other classes, so the attribute can simply be written.
    /// Browsers are much slower at changing a list of classes.
    OnlyClass,
    Style,
}

pub enum Val<'a> {
    None,
    Bool(bool),
    Str(&'a str),
}

pub trait Value: PartialEq + 'static {
    fn with_val(&self, f: impl FnOnce(Val));
}

macro_rules! str_value {
    ($($ty:ty)*) => {$(
        impl Value for $ty {
            fn with_val(&self, f: impl FnOnce(Val)) {
                f(Val::Str(self))
            }
        }
    )*};
}
str_value!(&'static str String Rc<str>);

macro_rules! integer_value {
    ($($ty:ty: $value:ident => $negative:expr, $magnitude:expr;)*) => {$(
        impl Value for $ty {
            fn with_val(&self, f: impl FnOnce(Val)) {
                let $value = *self;
                f(Val::Str(digits(&mut [0; 20], $negative, $magnitude)))
            }
        }
    )*};
}
integer_value! {
    u8: v => false, v as u64;
    u16: v => false, v as u64;
    u32: v => false, v as u64;
    u64: v => false, v;
    usize: v => false, v as u64;
    i32: v => v < 0, v.unsigned_abs() as u64;
    i64: v => v < 0, v.unsigned_abs();
    isize: v => v < 0, v.unsigned_abs() as u64;
}

macro_rules! float_value {
    ($($ty:ty)*) => {$(
        impl Value for $ty {
            fn with_val(&self, f: impl FnOnce(Val)) {
                let mut out = Vec::with_capacity(24);
                write_display(&mut out, *self);
                f(Val::Str(std::str::from_utf8(&out).unwrap_or_default()))
            }
        }
    )*};
}
float_value!(f32 f64);

impl Value for bool {
    fn with_val(&self, f: impl FnOnce(Val)) {
        f(Val::Bool(*self))
    }
}

impl<V: Value> Value for Option<V> {
    fn with_val(&self, f: impl FnOnce(Val)) {
        match self {
            Some(v) => v.with_val(f),
            None => f(Val::None),
        }
    }
}

fn write(node: u32, name: u32, target: Target, value: &impl Value) {
    value.with_val(|value| write_val(node, name, target, value));
}

/// Not generic, so that there is one copy of this, not one per type of value.
#[inline(never)]
fn write_val(node: u32, name: u32, target: Target, value: Val) {
    rt(|r| match (target, value) {
        (Target::Attr | Target::Aria, Val::Str(s)) => {
            r.emit([op::SET_ATTR, node, name]);
            r.emit_str(s);
        }
        (Target::Attr, Val::Bool(true)) => {
            r.emit([op::SET_ATTR, node, name]);
            r.emit_str("");
        }
        (Target::Aria, Val::Bool(b)) => {
            r.emit([op::SET_ATTR, node, name]);
            r.emit_str(if b { "true" } else { "false" });
        }
        (Target::Attr | Target::Aria, _) => r.emit([op::DEL_ATTR, node, name]),
        (Target::Prop, Val::Bool(b)) => r.emit([op::SET_PROP_BOOL, node, name, b as u32]),
        (Target::Prop, value) => {
            r.emit([op::SET_PROP_STR, node, name]);
            r.emit_str(if let Val::Str(s) = value { s } else { "" });
        }
        (Target::Class, value) => {
            r.emit([op::TOGGLE_CLASS, node, name, matches!(value, Val::Bool(true)) as u32])
        }
        (Target::OnlyClass, value) => {
            r.emit([op::ONLY_CLASS, node, name, matches!(value, Val::Bool(true)) as u32])
        }
        (Target::Style, value) => {
            r.emit([op::SET_STYLE, node, name]);
            r.emit_str(if let Val::Str(s) = value { s } else { "" });
        }
    });
}

/// One attribute, property, class or style of one element.
#[derive(Clone, Copy)]
pub struct Binding {
    node: u32,
    name: u32,
    target: Target,
    /// For form controls: notified after the user edits, to write the value again.
    edited: Option<Signal<()>>,
    /// The template already has something here, so even "absent" has to be written.
    preset: bool,
}

impl Binding {
    fn write(self, value: &impl Value) {
        write(self.node, self.name, self.target, value);
    }

    /// The first write, to a freshly cloned element.
    fn write_first(self, value: &impl Value) {
        let mut absent = false;
        if !self.preset {
            value.with_val(|v| {
                absent = match self.target {
                    Target::Attr | Target::Class | Target::OnlyClass => matches!(v, Val::None | Val::Bool(false)),
                    Target::Aria | Target::Style => matches!(v, Val::None),
                    Target::Prop => false,
                }
            });
        }
        if !absent {
            self.write(value);
        }
    }
}

/// Anything that can be written as `name={expr}`: a [`Value`], or a signal or
/// closure that produces one.
pub trait Attribute {
    /// What the view evaluates again when signals change; `()` for a plain value.
    type Part: Part;
    fn bind(self, to: Binding) -> Self::Part;
}

fn bind_static(value: impl Value, to: Binding) {
    match to.edited {
        None => to.write_first(&value),
        Some(edited) => effect(move || {
            edited.get();
            to.write(&value);
        }),
    }
}

macro_rules! static_attribute {
    ($($ty:ty)*) => {$(
        impl Attribute for $ty {
            type Part = ();
            fn bind(self, to: Binding) {
                bind_static(self, to);
            }
        }
    )*};
}
static_attribute!(&'static str String Rc<str> bool u8 u16 u32 u64 usize i32 i64 isize f32 f64);

impl<V: Value> Attribute for Option<V> {
    type Part = ();
    fn bind(self, to: Binding) {
        bind_static(self, to);
    }
}

/// A `name={closure}` or `name={signal}`, as a part of its view.
pub struct Bound<R, V> {
    read: R,
    to: Binding,
    last: Option<V>,
}

impl<R: Read<V>, V: Value> Part for Bound<R, V> {
    const DYNAMIC: bool = true;
    #[inline]
    fn run(&mut self) {
        let value = self.read.read();
        if let Some(edited) = self.to.edited {
            // The DOM may no longer hold what was written last. JS compares.
            edited.get();
            self.to.write(&value);
        } else if self.last.is_none() {
            self.to.write_first(&value);
            self.last = Some(value);
        } else if self.last.as_ref() != Some(&value) {
            self.to.write(&value);
            self.last = Some(value);
        }
    }
}

impl<F, V> Attribute for F
where
    F: Fn() -> V + 'static,
    V: Value,
{
    type Part = Bound<F, V>;
    fn bind(self, to: Binding) -> Self::Part {
        Bound { read: self, to, last: None }
    }
}

macro_rules! signal_attribute {
    ($($name:ident)*) => {$(
        impl<V: Value + Clone> Attribute for $name<V> {
            type Part = Bound<Self, V>;
            fn bind(self, to: Binding) -> Self::Part {
                Bound { read: self, to, last: None }
            }
        }
    )*};
}
signal_attribute!(Signal ReadSignal Memo);

#[doc(hidden)]
pub fn bind<A: Attribute>(node: u32, name: &Name, target: Target, preset: bool, value: A) -> A::Part {
    value.bind(Binding { node, name: name.id(), target, edited: None, preset })
}

#[doc(hidden)]
pub fn listen(node: u32, event: &Name, handler: impl FnMut(&Event) + 'static) {
    #[inline(never)]
    fn add(node: u32, event: &Name, handler: runtime::Handler) {
        let event = event.id();
        let handler = runtime::add_handler(handler);
        rt(|r| r.emit([op::LISTEN, node, event, handler]));
    }
    add(node, event, Box::new(handler));
}

/// `value={..}` or `checked={..}` on a form control. The state in wasm decides
/// what the control shows: the property is written again after each edit, so an
/// edit that the handler rejected is undone.
#[doc(hidden)]
pub fn control(
    node: u32,
    name: &Name,
    value: impl Attribute,
    event: &Name,
    mut handler: impl FnMut(&Event) + 'static,
) {
    let edited = crate::signal(());
    // Not with the rest of the view: this one also runs after every edit.
    group(value.bind(Binding { node, name: name.id(), target: Target::Prop, edited: Some(edited), preset: true }));
    listen(node, event, move |e| {
        handler(e);
        edited.update(|_| ());
    });
}

/// `opaque`: whatever is inside belongs to other code, and is not verified.
#[doc(hidden)]
pub fn opaque(node: u32) {
    rt(|r| r.emit([op::OPAQUE, node]));
}

/// A handle to an element, filled in by `ref={..}`.
#[derive(Clone, Copy, PartialEq)]
pub struct NodeRef(Signal<Option<u32>>);

pub fn node_ref() -> NodeRef {
    NodeRef(crate::signal(None))
}

impl NodeRef {
    #[doc(hidden)]
    pub fn attach(self, node: u32) {
        self.0.set(Some(node));
    }

    /// The element's node id, once it exists.
    pub(crate) fn node(self) -> Option<u32> {
        self.0.peek()
    }

    /// The element as a JS object. It exists only after the first
    /// [`after_update`](crate::after_update).
    pub fn element(self) -> Result<crate::js::JsObject, crate::js::JsError> {
        // `Object(x)` is `x` itself, but as a call it returns a handle for it.
        crate::js::global().call_as("Object", (self,))
    }

    /// Focus the element once the current batch is in the document.
    pub fn focus(self) {
        if let Some(node) = self.0.peek() {
            rt(|r| r.focus(node, false));
        }
    }

    /// Like [`focus`](Self::focus), and select the contents.
    pub fn focus_and_select(self) {
        if let Some(node) = self.0.peek() {
            rt(|r| r.focus(node, true));
        }
    }
}
