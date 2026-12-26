//! What the generated code is made of.

pub use super_crunch_ui::js::{
    self, Callback, Encoder, FromJs, JsError, JsObject, JsValue, Opt, Promise, Spread, ToJs,
};
use std::rc::Rc;

pub type Fallible<T> = std::result::Result<T, JsError>;

/// A JS class. The Rust type derefs to that of the parent class, and in the end
/// to [`JsObject`].
pub trait Interface: Sized + FromJs + ToJs {
    const NAME: &'static str;

    fn js(&self) -> &JsObject;

    /// Trust that the object is of this class.
    fn wrap(object: JsObject) -> Self;

    /// `None` if the object is not an instance of this class.
    fn cast(object: &JsObject) -> Option<Self> {
        object.is_a(Self::NAME).then(|| Self::wrap(object.clone()))
    }
}

/// The global object with this name, such as a class or namespace.
pub(crate) fn named(name: &'static str) -> Fallible<JsObject> {
    js::global().get(name)?.object()
}

macro_rules! interface {
    ($name:ident, $js:literal, $parent:ty, $wrap:expr, $unwrap:expr) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name($parent);

        impl std::ops::Deref for $name {
            type Target = $parent;
            fn deref(&self) -> &$parent {
                &self.0
            }
        }
        impl Interface for $name {
            const NAME: &'static str = $js;
            fn js(&self) -> &JsObject {
                $unwrap(&self.0)
            }
            fn wrap(object: JsObject) -> Self {
                $name($wrap(object))
            }
        }
        impl ToJs for $name {
            fn to_js(&self, out: &mut Encoder) {
                self.js().to_js(out)
            }
        }
        impl FromJs for $name {
            fn from_js(value: JsValue) -> Fallible<Self> {
                value.object().map(Self::wrap)
            }
        }
    };
    ($name:ident, $js:literal) => {
        interface!($name, $js, JsObject, std::convert::identity, std::convert::identity);
    };
    ($name:ident, $js:literal, $parent:ident) => {
        interface!($name, $js, $parent, <$parent as Interface>::wrap, Interface::js);
    };
}

/// The options of a dictionary, or an object that came from JS.
#[derive(Clone, Default)]
pub(crate) struct Fields {
    set: Vec<(&'static str, Rc<dyn ToJs>)>,
    object: Option<JsObject>,
}

impl Fields {
    pub(crate) fn set(&mut self, name: &'static str, value: impl ToJs + 'static) {
        self.set.retain(|(n, _)| *n != name);
        self.set.push((name, Rc::new(value)));
    }

    pub(crate) fn get<T: FromJs>(&self, name: &'static str) -> Fallible<T> {
        match &self.object {
            Some(object) => object.get_as(name),
            None => Err(JsError::new("TypeError", "only dictionaries that came from JS can be read")),
        }
    }

    pub(crate) fn from_js(value: JsValue) -> Fallible<Self> {
        Ok(Fields { set: Vec::new(), object: Some(value.object()?) })
    }

    pub(crate) fn encode(&self, out: &mut Encoder) {
        match &self.object {
            Some(object) => object.to_js(out),
            None => {
                let fields: Vec<(&'static str, &dyn ToJs)> = self.set.iter().map(|(n, v)| (*n, &**v)).collect();
                js::Record(&fields).to_js(out)
            }
        }
    }
}

macro_rules! dictionary {
    ($name:ident) => {
        #[derive(Clone, Default)]
        pub struct $name(Fields);

        impl ToJs for $name {
            fn to_js(&self, out: &mut Encoder) {
                self.0.encode(out)
            }
        }
        impl FromJs for $name {
            fn from_js(value: JsValue) -> Fallible<Self> {
                Fields::from_js(value).map($name)
            }
        }
    };
}

macro_rules! enumeration {
    ($name:ident { $($variant:ident = $text:literal),* $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($variant,)*
            /// A value newer than these bindings.
            Unknown,
        }
        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)*
                    $name::Unknown => "",
                }
            }
        }
        impl ToJs for $name {
            fn to_js(&self, out: &mut Encoder) {
                self.as_str().to_js(out)
            }
        }
        impl FromJs for $name {
            fn from_js(value: JsValue) -> Fallible<Self> {
                Ok(match value.to::<String>()?.as_str() {
                    $($text => $name::$variant,)*
                    _ => $name::Unknown,
                })
            }
        }
    };
}
