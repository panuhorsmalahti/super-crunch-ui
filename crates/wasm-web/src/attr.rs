//! Attributes, properties, classes, styles, event listeners and node refs.

use crate::event::Event;
use crate::proto::op;
use crate::runtime::{self, rt};
use crate::signal::{Memo, ReadSignal, Signal, effect};
use crate::template::Name;
use crate::view::{write_display, write_int};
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

macro_rules! number_value {
    ($($ty:ty: $value:ident, $out:ident => $write:expr;)*) => {$(
        impl Value for $ty {
            fn with_val(&self, f: impl FnOnce(Val)) {
                let $value = *self;
                let mut $out = Vec::with_capacity(20);
                $write;
                f(Val::Str(std::str::from_utf8(&$out).unwrap_or_default()))
            }
        }
    )*};
}
number_value! {
    u8: v, out => write_int(&mut out, false, v as u64);
    u16: v, out => write_int(&mut out, false, v as u64);
    u32: v, out => write_int(&mut out, false, v as u64);
    u64: v, out => write_int(&mut out, false, v);
    usize: v, out => write_int(&mut out, false, v as u64);
    i32: v, out => write_int(&mut out, v < 0, v.unsigned_abs() as u64);
    i64: v, out => write_int(&mut out, v < 0, v.unsigned_abs());
    isize: v, out => write_int(&mut out, v < 0, v.unsigned_abs() as u64);
    f32: v, out => write_display(&mut out, v);
    f64: v, out => write_display(&mut out, v);
}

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
    value.with_val(|value| {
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
        })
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
    fn bind(self, to: Binding);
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
            fn bind(self, to: Binding) {
                bind_static(self, to);
            }
        }
    )*};
}
static_attribute!(&'static str String Rc<str> bool u8 u16 u32 u64 usize i32 i64 isize f32 f64);

impl<V: Value> Attribute for Option<V> {
    fn bind(self, to: Binding) {
        bind_static(self, to);
    }
}

impl<F, V> Attribute for F
where
    F: Fn() -> V + 'static,
    V: Value,
{
    fn bind(self, to: Binding) {
        let mut last = None;
        effect(move || {
            let value = self();
            if let Some(edited) = to.edited {
                // The DOM may no longer hold what was written last. JS compares.
                edited.get();
                to.write(&value);
            } else if last.is_none() {
                to.write_first(&value);
                last = Some(value);
            } else if last.as_ref() != Some(&value) {
                to.write(&value);
                last = Some(value);
            }
        });
    }
}

macro_rules! signal_attribute {
    ($($name:ident)*) => {$(
        impl<V: Value + Clone> Attribute for $name<V> {
            fn bind(self, to: Binding) {
                (move || self.get()).bind(to)
            }
        }
    )*};
}
signal_attribute!(Signal ReadSignal Memo);

#[doc(hidden)]
pub fn bind(node: u32, name: &Name, target: Target, preset: bool, value: impl Attribute) {
    value.bind(Binding { node, name: name.id(), target, edited: None, preset });
}

#[doc(hidden)]
pub fn listen(node: u32, event: &Name, handler: impl FnMut(&Event) + 'static) {
    let event = event.id();
    let handler = runtime::add_handler(Box::new(handler));
    rt(|r| r.emit([op::LISTEN, node, event, handler]));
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
    value.bind(Binding { node, name: name.id(), target: Target::Prop, edited: Some(edited), preset: true });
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
