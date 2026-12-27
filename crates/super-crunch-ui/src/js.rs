//! Two-way access to everything in the JS world.
//!
//! ```no_run
//! use super_crunch_ui::js;
//!
//! # fn demo() -> Result<(), js::JsError> {
//! let navigator = js::global().get("navigator")?.object()?;
//! let language: String = navigator.get_as("language")?;
//! navigator.call("vibrate", (200,))?;
//! # Ok(()) }
//! ```
//!
//! Calls run immediately and return their result. Inside [`queued`], calls whose
//! result nobody needs go into the current batch instead: about a third cheaper,
//! and in order with the DOM changes around them. A call costs on the order of
//! 50 to 100 ns, so move bulk data with [`TypedView`], not element by element.

use crate::NodeRef;
use crate::proto::{invoke, op, release, value};
use crate::runtime::{self, rt};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::task::{Poll, Waker};

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "ww")]
unsafe extern "C" {
    /// Writes the result to `result` and returns 1 if it is an exception.
    fn js_invoke(op: u32, target: u32, name: *const u8, name_len: usize, args: *const u32, args_len: usize, result: *mut RawValue) -> u32;
    /// Copies bytes between a typed array or buffer and wasm memory.
    fn js_copy(object: u32, offset: usize, ptr: *mut u8, len: usize, into_js: u32);
}

/// Outside a browser there is nothing to call.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
unsafe fn js_invoke(_: u32, _: u32, _: *const u8, _: usize, _: *const u32, _: usize, result: *mut RawValue) -> u32 {
    // SAFETY: the caller passes a valid pointer.
    unsafe { *result = RawValue::default() };
    1
}
#[cfg(not(target_arch = "wasm32"))]
unsafe fn js_copy(_: u32, _: usize, _: *mut u8, _: usize, _: u32) {}

/// A value on its way from JS: a tag and up to eight bytes.
#[derive(Clone, Copy, Default)]
#[repr(C, align(8))]
pub(crate) struct RawValue {
    tag: u32,
    _pad: u32,
    data: [u32; 2],
}

impl RawValue {
    /// # Safety
    /// A string must point to memory from [`alloc`], and may be taken only once.
    pub(crate) unsafe fn take(self) -> JsValue {
        let [a, b] = self.data;
        let wide = a as u64 | (b as u64) << 32;
        match self.tag {
            value::NULL => JsValue::Null,
            value::FALSE => JsValue::Bool(false),
            value::TRUE => JsValue::Bool(true),
            value::NUMBER => JsValue::Number(f64::from_bits(wide)),
            value::BIGINT => JsValue::BigInt(wide as i64),
            value::STRING => {
                // SAFETY: see above; JS writes `b` bytes of UTF-8.
                let bytes = unsafe { Vec::from_raw_parts(a as usize as *mut u8, b as usize, b as usize) };
                JsValue::String(String::from_utf8(bytes).unwrap_or_default())
            }
            value::OBJECT => JsValue::Object(JsObject::from_handle(a)),
            _ => JsValue::Undefined,
        }
    }
}

/// Memory for JS to fill. Taken over by the `Vec` built in [`RawValue::take`].
pub(crate) fn alloc(len: usize) -> *mut u8 {
    let mut bytes = std::mem::ManuallyDrop::new(Vec::<u8>::with_capacity(len));
    debug_assert_eq!(bytes.capacity(), len);
    bytes.as_mut_ptr()
}

/// Any JS value. Strings and numbers are copied; objects stay in JS.
///
/// `{:?}` shows numbers to six decimals: exact formatting of floats would add
/// some 15 kB to every app, for the sake of error messages.
#[derive(Clone, PartialEq, Default)]
pub enum JsValue {
    #[default]
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    BigInt(i64),
    String(String),
    Object(JsObject),
}

impl std::fmt::Debug for JsValue {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        struct Number(f64);
        impl std::fmt::Debug for Number {
            fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                let n = self.0;
                if n.is_nan() {
                    return f.write_str("NaN");
                }
                if n < 0.0 {
                    f.write_str("-")?;
                }
                let magnitude = n.abs();
                if magnitude.is_infinite() {
                    return f.write_str("Infinity");
                }
                if magnitude >= 1e15 {
                    // Too large for exact digits: the leading one and the power of ten.
                    let (mut leading, mut exponent) = (magnitude, 0);
                    while leading >= 10.0 {
                        leading /= 10.0;
                        exponent += 1;
                    }
                    return write!(f, "{}e{exponent}", leading as u64);
                }
                let mut whole = magnitude as u64;
                let mut millionths = ((magnitude - whole as f64) * 1e6 + 0.5) as u64;
                if millionths >= 1_000_000 {
                    whole += 1;
                    millionths = 0;
                }
                write!(f, "{whole}")?;
                if millionths > 0 {
                    let mut width = 6;
                    while millionths % 10 == 0 {
                        millionths /= 10;
                        width -= 1;
                    }
                    write!(f, ".{millionths:0width$}")?;
                }
                Ok(())
            }
        }
        match self {
            JsValue::Undefined => f.write_str("Undefined"),
            JsValue::Null => f.write_str("Null"),
            JsValue::Bool(b) => f.debug_tuple("Bool").field(b).finish(),
            JsValue::Number(n) => f.debug_tuple("Number").field(&Number(*n)).finish(),
            JsValue::BigInt(n) => f.debug_tuple("BigInt").field(n).finish(),
            JsValue::String(s) => f.debug_tuple("String").field(s).finish(),
            JsValue::Object(o) => f.debug_tuple("Object").field(o).finish(),
        }
    }
}

impl JsValue {
    pub fn is_nullish(&self) -> bool {
        matches!(self, JsValue::Undefined | JsValue::Null)
    }

    pub fn object(self) -> Result<JsObject, JsError> {
        FromJs::from_js(self)
    }

    /// Convert to a Rust type.
    pub fn to<T: FromJs>(self) -> Result<T, JsError> {
        T::from_js(self)
    }
}

/// An exception thrown by JS, a rejected promise, or a value of the wrong type.
#[derive(Clone, Debug, PartialEq)]
pub struct JsError {
    /// Such as `TypeError` or `AbortError`.
    pub name: String,
    pub message: String,
    /// What was thrown.
    pub value: JsValue,
}

impl std::fmt::Display for JsError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}: {}", self.name, self.message)
    }
}
impl std::error::Error for JsError {}

impl JsError {
    pub fn new(name: &str, message: impl Into<String>) -> Self {
        JsError { name: name.into(), message: message.into(), value: JsValue::Undefined }
    }

    pub(crate) fn thrown(value: JsValue) -> Self {
        match &value {
            JsValue::Object(o) => {
                let text = |key| o.get_as::<String>(key).unwrap_or_default();
                JsError { name: text("name"), message: text("message"), value }
            }
            JsValue::String(s) => JsError { name: "Error".into(), message: s.clone(), value },
            // What the host answers when it has no browser APIs.
            JsValue::Undefined => JsError::new("Unavailable", "browser APIs cannot be used here"),
            _ => JsError { name: "Error".into(), message: format!("{value:?}"), value },
        }
    }

    /// The app is being prerendered or tested, not running in a browser.
    pub fn is_unavailable(&self) -> bool {
        self.name == "Unavailable"
    }
}

#[derive(Debug, PartialEq)]
struct Handle(u32);

impl Drop for Handle {
    fn drop(&mut self) {
        // At the end of the batch, since queued calls may still refer to it.
        if self.0 != 0 {
            let _ = runtime::try_rt(|r| r.released.push((release::OBJECT, self.0)));
        }
    }
}

/// A JS object or function. It is kept alive until the last clone is dropped.
#[derive(Clone, Debug, PartialEq)]
pub struct JsObject(Rc<Handle>);

/// `globalThis`: the window, or the scope of a worker.
pub fn global() -> JsObject {
    JsObject::from_handle(0)
}

thread_local! {
    static QUEUED: Cell<bool> = const { Cell::new(false) };
    /// Reused between calls.
    static ARGS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

/// Put calls that return nothing into the batch instead of making them now.
/// They run in order, with each other and with DOM changes, when the batch is
/// applied. Errors are logged. Calls that do return something are not affected.
pub fn queued<R>(f: impl FnOnce() -> R) -> R {
    let before = QUEUED.replace(true);
    let result = f();
    QUEUED.set(before);
    result
}

impl JsObject {
    pub(crate) fn from_handle(id: u32) -> Self {
        JsObject(Rc::new(Handle(id)))
    }

    fn invoke(&self, op: u32, name: &'static str, args: impl Args) -> Result<JsValue, JsError> {
        let mut words = ARGS.take();
        words.clear();
        args.encode(&mut Encoder { words: &mut words, queued: false });
        let mut result = RawValue::default();
        // SAFETY: `words` and everything it points to outlives the call, and
        // `result` is written by the callee. The runtime is not borrowed.
        let (threw, value) = unsafe {
            let threw = js_invoke(op, self.0.0, name.as_ptr(), name.len(), words.as_ptr(), words.len(), &mut result);
            (threw != 0, result.take())
        };
        drop(args);
        ARGS.set(words);
        if threw { Err(JsError::thrown(value)) } else { Ok(value) }
    }

    /// For results nobody needs. Joins the queue inside [`queued`].
    fn invoke_void(&self, op: u32, name: &'static str, args: impl Args) -> Result<(), JsError> {
        if !QUEUED.get() {
            return self.invoke(op, name, args).map(drop);
        }
        let mut ops = rt(|r| std::mem::take(&mut r.ops));
        ops.extend([op::INVOKE, op, self.0.0, name.as_ptr() as usize as u32, name.len() as u32, 0]);
        let start = ops.len();
        args.encode(&mut Encoder { words: &mut ops, queued: true });
        ops[start - 1] = (ops.len() - start) as u32;
        rt(|r| r.ops = ops);
        Ok(())
    }

    /// Read a property.
    pub fn get(&self, name: &'static str) -> Result<JsValue, JsError> {
        self.invoke(invoke::GET, name, ())
    }

    pub fn get_as<T: FromJs>(&self, name: &'static str) -> Result<T, JsError> {
        self.get(name)?.to()
    }

    pub fn set(&self, name: &'static str, value: impl ToJs) -> Result<(), JsError> {
        self.invoke_void(invoke::SET, name, (value,))
    }

    /// Call a method. Arguments are a tuple: `(1, "two")`, or `()`.
    pub fn call(&self, name: &'static str, args: impl Args) -> Result<JsValue, JsError> {
        self.invoke(invoke::CALL, name, args)
    }

    pub fn call_as<T: FromJs>(&self, name: &'static str, args: impl Args) -> Result<T, JsError> {
        self.call(name, args)?.to()
    }

    /// Call a method and ignore what it returns.
    pub fn run(&self, name: &'static str, args: impl Args) -> Result<(), JsError> {
        self.invoke_void(invoke::CALL, name, args)
    }

    /// `new this[name](...args)`; with [`global`], any constructor.
    pub fn construct(&self, name: &'static str, args: impl Args) -> Result<JsObject, JsError> {
        self.invoke(invoke::NEW, name, args)?.object()
    }

    /// Call this object, which has to be a function.
    pub fn apply(&self, args: impl Args) -> Result<JsValue, JsError> {
        self.invoke(invoke::APPLY, "", args)
    }

    /// `this instanceof globalThis[class]`.
    pub fn is_a(&self, class: &'static str) -> bool {
        self.invoke(invoke::INSTANCE_OF, class, ()) == Ok(JsValue::Bool(true))
    }

    /// `name in this`, to find out whether a browser supports something.
    pub fn has(&self, name: &'static str) -> bool {
        self.invoke(invoke::HAS, name, ()) == Ok(JsValue::Bool(true))
    }

    /// `this[key]`, for keys that are not known at compile time.
    pub fn get_key(&self, key: impl ToJs) -> Result<JsValue, JsError> {
        self.invoke(invoke::GET_KEY, "", (key,))
    }

    pub fn set_key(&self, key: impl ToJs, value: impl ToJs) -> Result<(), JsError> {
        self.invoke_void(invoke::SET_KEY, "", (key, value))
    }

    pub fn delete_key(&self, key: impl ToJs) -> Result<(), JsError> {
        self.invoke_void(invoke::DELETE, "", (key,))
    }

    /// The contents of a typed array, `ArrayBuffer` or `DataView`.
    pub fn bytes(&self) -> Result<Vec<u8>, JsError> {
        let len: usize = self.get_as("byteLength")?;
        let mut bytes = vec![0; len];
        // SAFETY: the buffer has `len` bytes.
        unsafe { js_copy(self.0.0, 0, bytes.as_mut_ptr(), len, 0) };
        Ok(bytes)
    }

    /// Copy out of a typed array or buffer, starting at byte `offset`.
    pub fn read_bytes(&self, offset: usize, into: &mut [u8]) {
        // SAFETY: the slice is valid for writes of its length.
        unsafe { js_copy(self.0.0, offset, into.as_mut_ptr(), into.len(), 0) };
    }

    /// Copy into a typed array or buffer, starting at byte `offset`.
    pub fn write_bytes(&self, offset: usize, from: &[u8]) {
        // SAFETY: only read from.
        unsafe { js_copy(self.0.0, offset, from.as_ptr().cast_mut(), from.len(), 1) };
    }

    /// Listen for an event until the surrounding component goes away.
    pub fn on(&self, event: &'static str, f: impl FnMut(JsObject) + 'static) {
        let mut f = f;
        let callback = Callback::new(move |args| {
            if let Some(JsValue::Object(event)) = args.into_iter().next() {
                f(event);
            }
            JsValue::Undefined
        });
        if self.run("addEventListener", (event, &callback)).is_ok() {
            let target = self.clone();
            runtime::on_cleanup(move || {
                let _ = target.run("removeEventListener", (event, &callback));
            });
        }
    }

    /// Wait for a promise. Other values are returned as they are.
    pub async fn wait(&self) -> Result<JsValue, JsError> {
        type Settled = Rc<RefCell<(Option<Result<JsValue, JsError>>, Option<Waker>)>>;
        let state: Settled = Rc::default();
        let settle = |wrap: fn(JsValue) -> Result<JsValue, JsError>| {
            let state = state.clone();
            Callback::new(move |args| {
                let result = wrap(args.into_iter().next().unwrap_or_default());
                let waker = {
                    let mut state = state.borrow_mut();
                    state.0 = Some(result);
                    state.1.take()
                };
                if let Some(waker) = waker {
                    waker.wake();
                }
                JsValue::Undefined
            })
        };
        // Dropping the future drops these, and a late answer then goes nowhere.
        let (done, failed) = (settle(Ok), settle(|e| Err(JsError::thrown(e))));
        global().get("Promise")?.object()?.call("resolve", (self,))?.object()?.call("then", (&done, &failed))?;
        std::future::poll_fn(move |cx| {
            let mut state = state.borrow_mut();
            match state.0.take() {
                Some(result) => Poll::Ready(result),
                None => {
                    state.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }

    /// Call a method that returns a promise, and wait for it.
    pub async fn call_async(&self, name: &'static str, args: impl Args) -> Result<JsValue, JsError> {
        match self.call(name, args)? {
            JsValue::Object(promise) => promise.wait().await,
            value => Ok(value),
        }
    }
}

/// A promise for a value of a known type. `.await` it.
#[derive(Clone, Debug)]
pub struct Promise<T>(JsObject, std::marker::PhantomData<fn() -> T>);

impl<T: FromJs + 'static> IntoFuture for Promise<T> {
    type Output = Result<T, JsError>;
    type IntoFuture = std::pin::Pin<Box<dyn Future<Output = Self::Output>>>;
    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move { self.0.wait().await?.to() })
    }
}

impl<T> FromJs for Promise<T> {
    fn from_js(value: JsValue) -> Result<Self, JsError> {
        Ok(Promise(value.object()?, std::marker::PhantomData))
    }
}

impl<T> ToJs for Promise<T> {
    fn to_js(&self, out: &mut Encoder) {
        self.0.to_js(out)
    }
}

/// Run a future and give JS a promise for its result.
pub fn promise<T: ToJs>(future: impl Future<Output = Result<T, JsError>> + 'static) -> Result<JsObject, JsError> {
    let parts = global().get("Promise")?.object()?.call("withResolvers", ())?.object()?;
    let promise = parts.get("promise")?.object()?;
    // Owned by nobody: JS waits for it, so it must not be cancelled.
    runtime::with_context(runtime::NOBODY, runtime::NIL, || {
        runtime::spawn(async move {
            let _ = match future.await {
                Ok(value) => parts.run("resolve", (value,)),
                Err(error) => match error.value {
                    JsValue::Undefined => parts.run("reject", (error.message,)),
                    value => parts.run("reject", (value,)),
                },
            };
        })
    });
    Ok(promise)
}

// ---- values ----------------------------------------------------------------

/// Writes arguments in the format of `proto::value`.
pub struct Encoder<'a> {
    words: &'a mut Vec<u32>,
    queued: bool,
}

impl Encoder<'_> {
    fn wide(&mut self, tag: u32, bits: u64) {
        self.words.extend([tag, bits as u32, (bits >> 32) as u32]);
    }

    fn string(&mut self, s: &str) {
        self.words.push(value::STRING);
        if self.queued {
            let len = rt(|r| {
                r.strings.extend_from_slice(s.as_bytes());
                runtime::utf16_len(s.as_bytes())
            });
            self.words.push(len);
        } else {
            self.words.extend([s.as_ptr() as usize as u32, s.len() as u32]);
        }
    }

    fn typed(&mut self, kind: u32, bytes: &[u8], elements: usize) {
        self.words.extend([value::TYPED, kind]);
        if self.queued {
            self.words.push(bytes.len() as u32);
            self.words.extend(bytes.chunks(4).map(|c| {
                let mut word = [0; 4];
                word[..c.len()].copy_from_slice(c);
                u32::from_le_bytes(word)
            }));
        } else {
            self.words.extend([bytes.as_ptr() as usize as u32, elements as u32]);
        }
    }
}

/// Something that can be passed to JS.
pub trait ToJs {
    fn to_js(&self, out: &mut Encoder);
}

impl<T: ToJs + ?Sized> ToJs for &T {
    fn to_js(&self, out: &mut Encoder) {
        (**self).to_js(out)
    }
}
impl ToJs for str {
    fn to_js(&self, out: &mut Encoder) {
        out.string(self)
    }
}
impl ToJs for String {
    fn to_js(&self, out: &mut Encoder) {
        out.string(self)
    }
}
impl ToJs for bool {
    fn to_js(&self, out: &mut Encoder) {
        out.words.push(if *self { value::TRUE } else { value::FALSE })
    }
}
macro_rules! small_ints {
    ($($ty:ty)*) => {$(
        impl ToJs for $ty {
            fn to_js(&self, out: &mut Encoder) {
                out.words.extend([value::INT, *self as i32 as u32])
            }
        }
    )*};
}
small_ints!(i8 u8 i16 u16 i32);
macro_rules! numbers {
    ($($ty:ty)*) => {$(
        impl ToJs for $ty {
            fn to_js(&self, out: &mut Encoder) {
                out.wide(value::NUMBER, (*self as f64).to_bits())
            }
        }
    )*};
}
numbers!(u32 usize isize f32 f64);
/// 64-bit integers are passed as numbers, which is what nearly every API wants.
/// Use [`JsValue::BigInt`] where one asks for a `BigInt`.
macro_rules! long_ints {
    ($($ty:ty)*) => {$(
        impl ToJs for $ty {
            fn to_js(&self, out: &mut Encoder) {
                out.wide(value::NUMBER, (*self as f64).to_bits())
            }
        }
    )*};
}
long_ints!(i64 u64);

impl ToJs for () {
    fn to_js(&self, out: &mut Encoder) {
        out.words.push(value::UNDEFINED)
    }
}
impl<T: ToJs> ToJs for Option<T> {
    fn to_js(&self, out: &mut Encoder) {
        match self {
            Some(v) => v.to_js(out),
            None => out.words.push(value::UNDEFINED),
        }
    }
}
impl ToJs for JsObject {
    fn to_js(&self, out: &mut Encoder) {
        out.words.extend([value::OBJECT, self.0.0])
    }
}
impl ToJs for JsValue {
    fn to_js(&self, out: &mut Encoder) {
        match self {
            JsValue::Undefined => out.words.push(value::UNDEFINED),
            JsValue::Null => out.words.push(value::NULL),
            JsValue::Bool(v) => v.to_js(out),
            JsValue::Number(v) => v.to_js(out),
            JsValue::BigInt(v) => out.wide(value::BIGINT, *v as u64),
            JsValue::String(v) => v.to_js(out),
            JsValue::Object(v) => v.to_js(out),
        }
    }
}
impl ToJs for NodeRef {
    fn to_js(&self, out: &mut Encoder) {
        match self.node() {
            Some(node) => out.words.extend([value::NODE, node]),
            None => out.words.push(value::NULL),
        }
    }
}
/// Becomes a JS array.
impl<T: ToJs> ToJs for [T] {
    fn to_js(&self, out: &mut Encoder) {
        out.words.extend([value::ARRAY, self.len() as u32]);
        for v in self {
            v.to_js(out);
        }
    }
}
impl<T: ToJs> ToJs for Vec<T> {
    fn to_js(&self, out: &mut Encoder) {
        self[..].to_js(out)
    }
}

/// Numbers that go to JS as a typed array rather than one by one.
pub trait Element: Copy {
    #[doc(hidden)]
    const KIND: u32;
}
macro_rules! elements {
    ($($ty:ty = $kind:literal)*) => {$(
        impl Element for $ty {
            const KIND: u32 = $kind;
        }
    )*};
}
elements!(u8 = 0 i8 = 1 u16 = 2 i16 = 3 u32 = 4 i32 = 5 f32 = 6 f64 = 7);

pub(crate) fn as_bytes<T: Element>(data: &[T]) -> &[u8] {
    // SAFETY: `Element` is only implemented for plain numbers.
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), size_of_val(data)) }
}

/// Passes a slice as a typed array holding a copy of it.
pub struct Typed<'a, T>(pub &'a [T]);
impl<T: Element> ToJs for Typed<'_, T> {
    fn to_js(&self, out: &mut Encoder) {
        out.typed(T::KIND, as_bytes(self.0), self.0.len())
    }
}

/// Passes a slice as a typed array that looks straight into wasm memory. Only
/// for calls that are done with it when they return. Queued calls get a copy.
pub struct TypedView<'a, T>(pub &'a [T]);
impl<T: Element> ToJs for TypedView<'_, T> {
    fn to_js(&self, out: &mut Encoder) {
        out.typed(T::KIND | 0x100, as_bytes(self.0), self.0.len())
    }
}

/// A plain object: `Record(&[("method", &"POST"), ("keepalive", &true)])`.
pub struct Record<'a>(pub &'a [(&'static str, &'a dyn ToJs)]);
impl ToJs for Record<'_> {
    fn to_js(&self, out: &mut Encoder) {
        out.words.extend([value::RECORD, self.0.len() as u32]);
        for (key, value) in self.0 {
            out.words.extend([value::STATIC, key.as_ptr() as usize as u32, key.len() as u32]);
            value.to_js(out);
        }
    }
}

/// An optional argument. Unlike a plain `None`, which is `undefined`, leaving it
/// out shortens the argument list, as some overloads require.
pub struct Opt<T>(pub Option<T>);
impl<T: ToJs> ToJs for Opt<T> {
    fn to_js(&self, out: &mut Encoder) {
        match &self.0 {
            Some(v) => v.to_js(out),
            None => out.words.push(value::MISSING),
        }
    }
}

/// Any number of arguments, for functions that take a variable number.
pub struct Spread<'a, T>(pub &'a [T]);
impl<T: ToJs> ToJs for Spread<'_, T> {
    fn to_js(&self, out: &mut Encoder) {
        for v in self.0 {
            v.to_js(out);
        }
    }
}

/// Call arguments: a tuple of up to sixteen values.
pub trait Args {
    #[doc(hidden)]
    fn encode(&self, out: &mut Encoder);
}
impl Args for () {
    fn encode(&self, _: &mut Encoder) {}
}
macro_rules! tuples {
    ($($name:ident)*) => {
        impl<$($name: ToJs),*> Args for ($($name,)*) {
            #[allow(non_snake_case)]
            fn encode(&self, out: &mut Encoder) {
                let ($($name,)*) = self;
                $($name.to_js(out);)*
            }
        }
    };
}
tuples!(A);
tuples!(A B);
tuples!(A B C);
tuples!(A B C D);
tuples!(A B C D E);
tuples!(A B C D E F);
tuples!(A B C D E F G);
tuples!(A B C D E F G H);
tuples!(A B C D E F G H I);
tuples!(A B C D E F G H I J);
tuples!(A B C D E F G H I J K);
tuples!(A B C D E F G H I J K L);
tuples!(A B C D E F G H I J K L M);
tuples!(A B C D E F G H I J K L M N);
tuples!(A B C D E F G H I J K L M N O);
tuples!(A B C D E F G H I J K L M N O P);

/// Something that can be made from a JS value.
pub trait FromJs: Sized {
    fn from_js(value: JsValue) -> Result<Self, JsError>;
}

fn wrong_type<T>(wanted: &str, value: &JsValue) -> Result<T, JsError> {
    Err(JsError::new("TypeError", format!("expected {wanted}, got {value:?}")))
}

impl FromJs for JsValue {
    fn from_js(value: JsValue) -> Result<Self, JsError> {
        Ok(value)
    }
}
impl FromJs for () {
    fn from_js(_: JsValue) -> Result<Self, JsError> {
        Ok(())
    }
}
impl FromJs for JsObject {
    fn from_js(value: JsValue) -> Result<Self, JsError> {
        match value {
            JsValue::Object(o) => Ok(o),
            other => wrong_type("an object", &other),
        }
    }
}
impl FromJs for String {
    fn from_js(value: JsValue) -> Result<Self, JsError> {
        match value {
            JsValue::String(s) => Ok(s),
            other => wrong_type("a string", &other),
        }
    }
}
impl FromJs for bool {
    fn from_js(value: JsValue) -> Result<Self, JsError> {
        match value {
            JsValue::Bool(b) => Ok(b),
            other => wrong_type("a boolean", &other),
        }
    }
}
macro_rules! from_number {
    ($($ty:ty)*) => {$(
        impl FromJs for $ty {
            fn from_js(value: JsValue) -> Result<Self, JsError> {
                match value {
                    JsValue::Number(n) => Ok(n as $ty),
                    JsValue::BigInt(n) => Ok(n as $ty),
                    other => wrong_type("a number", &other),
                }
            }
        }
    )*};
}
from_number!(i8 u8 i16 u16 i32 u32 i64 u64 isize usize f32 f64);
impl<T: FromJs> FromJs for Option<T> {
    fn from_js(value: JsValue) -> Result<Self, JsError> {
        if value.is_nullish() { Ok(None) } else { T::from_js(value).map(Some) }
    }
}
/// From anything iterable by index: arrays, `NodeList`, `FileList`.
impl<T: FromJs> FromJs for Vec<T> {
    fn from_js(value: JsValue) -> Result<Self, JsError> {
        let list = value.object()?;
        (0..list.get_as::<u32>("length")?).map(|i| list.get_key(i)?.to()).collect()
    }
}

// ---- callbacks -------------------------------------------------------------

struct CallbackSlot<F: ?Sized> {
    /// What the closure creates or spawns belongs to where it was made.
    owner: runtime::Owner,
    f: RefCell<F>,
}
type CallbackFn = Rc<CallbackSlot<dyn FnMut(Vec<JsValue>) -> JsValue>>;

thread_local! {
    static CALLBACKS: RefCell<(Vec<Option<CallbackFn>>, Vec<u32>)> = const { RefCell::new((Vec::new(), Vec::new())) };
    static RESULT: RefCell<(Vec<u32>, JsValue)> = const { RefCell::new((Vec::new(), JsValue::Undefined)) };
}

struct CallbackId(u32);

impl Drop for CallbackId {
    fn drop(&mut self) {
        let f = CALLBACKS.try_with(|c| c.borrow_mut().0[self.0 as usize].take());
        // The id is reused only after JS has forgotten it; see `callback_released`.
        let _ = runtime::try_rt(|r| r.released.push((release::CALLBACK, self.0)));
        drop(f);
    }
}

/// A Rust closure as a JS function. Once the last clone is dropped, the function
/// does nothing when called.
#[derive(Clone)]
pub struct Callback(Rc<CallbackId>);

impl Callback {
    pub fn new(f: impl FnMut(Vec<JsValue>) -> JsValue + 'static) -> Self {
        let f: CallbackFn = Rc::new(CallbackSlot { owner: runtime::current_owner(), f: RefCell::new(f) });
        let id = CALLBACKS.with_borrow_mut(|(slots, free)| match free.pop() {
            Some(id) => {
                slots[id as usize] = Some(f);
                id
            }
            None => {
                slots.push(Some(f));
                slots.len() as u32 - 1
            }
        });
        Callback(Rc::new(CallbackId(id)))
    }

    /// For the common case of one argument and no result.
    pub fn with<T: FromJs>(mut f: impl FnMut(T) + 'static) -> Self {
        Callback::new(move |args| {
            match T::from_js(args.into_iter().next().unwrap_or_default()) {
                Ok(value) => f(value),
                Err(error) => crate::platform::write_log(&format!("callback: {error}"), true),
            }
            JsValue::Undefined
        })
    }
}

impl ToJs for Callback {
    fn to_js(&self, out: &mut Encoder) {
        out.words.extend([value::CALLBACK, self.0.0])
    }
}

pub(crate) fn callback_released(id: u32) {
    CALLBACKS.with_borrow_mut(|(_, free)| free.push(id));
}

/// Run a callback, and return a pointer to its encoded result.
pub(crate) fn run_callback(id: u32, args: Vec<JsValue>) -> *const u32 {
    let f = CALLBACKS.with_borrow(|c| c.0.get(id as usize).cloned().flatten());
    let result = f.map_or(JsValue::Undefined, |slot| match slot.f.try_borrow_mut() {
        Ok(mut f) => runtime::with_context(slot.owner, runtime::NIL, || f(args)),
        Err(_) => {
            crate::platform::write_log("super-crunch-ui: a callback was called while it was already running", true);
            JsValue::Undefined
        }
    });
    RESULT.with_borrow_mut(|(words, kept)| {
        *kept = result; // a string has to live until JS has read it
        words.clear();
        kept.to_js(&mut Encoder { words, queued: false });
        words.as_ptr()
    })
}
