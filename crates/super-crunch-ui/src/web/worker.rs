//! Workers run the same wasm module on another thread, with a memory of their
//! own. They have everything except the DOM, and talk through messages.

use crate::js::{self, Callback, Element, FromJs, JsError, JsObject, ToJs, Typed};
use crate::runtime;
use std::cell::RefCell;
use std::rc::Rc;

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "ww")]
unsafe extern "C" {
    /// Starts a worker that calls the function at `entry` in the module's table,
    /// and returns a handle to it.
    fn worker_start(entry: u32) -> u32;
}

/// The other side, as seen from inside a worker.
#[derive(Clone)]
pub struct WorkerScope(JsObject);

/// A running worker. Terminated when the last clone is dropped.
#[derive(Clone)]
pub struct Worker(Rc<Running>);

struct Running {
    object: JsObject,
    listeners: RefCell<Vec<Callback>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.object.run("terminate", ());
    }
}

fn message_callback<T: FromJs>(mut f: impl FnMut(T) + 'static) -> Callback {
    Callback::with(move |event: JsObject| match event.get("data").and_then(T::from_js) {
        Ok(data) => f(data),
        Err(error) => crate::platform::write_log(&format!("worker message: {error}"), true),
    })
}

impl Worker {
    /// Run `entry` in a new worker. It has to be a plain function: closures
    /// refer to this thread's memory, which the worker does not share.
    pub fn spawn(entry: fn(WorkerScope)) -> Result<Self, JsError> {
        #[cfg(target_arch = "wasm32")]
        {
            // A function pointer is its index in the module's table, and the
            // worker has the same module.
            // SAFETY: a call with a plain value.
            let handle = unsafe { worker_start(entry as usize as u32) };
            Ok(Worker(Rc::new(Running { object: JsObject::from_handle(handle), listeners: RefCell::default() })))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = entry;
            Err(JsError::thrown(js::JsValue::Undefined))
        }
    }

    pub fn send(&self, message: impl ToJs) -> Result<(), JsError> {
        self.0.object.run("postMessage", (message,))
    }

    /// Handle messages from the worker, as long as it runs.
    pub fn on_message<T: FromJs>(&self, f: impl FnMut(T) + 'static) {
        self.listen("message", message_callback(f));
    }

    /// Called if the worker crashes.
    pub fn on_error(&self, mut f: impl FnMut(String) + 'static) {
        self.listen("error", Callback::with(move |e: JsObject| f(e.get_as("message").unwrap_or_default())));
    }

    fn listen(&self, event: &'static str, callback: Callback) {
        let _ = self.0.object.run("addEventListener", (event, &callback));
        self.0.listeners.borrow_mut().push(callback);
    }
}

impl WorkerScope {
    pub fn send(&self, message: impl ToJs) -> Result<(), JsError> {
        self.0.run("postMessage", (message,))
    }

    pub fn on_message<T: FromJs>(&self, f: impl FnMut(T) + 'static) {
        let callback = message_callback(f);
        let _ = self.0.run("addEventListener", ("message", &callback));
        std::mem::forget(callback); // as long as the worker runs
    }
}

/// Entry point for `js/worker.js`.
pub(crate) fn start(entry: u32) {
    // SAFETY: `entry` came out of the cast in `Worker::spawn`, and function
    // pointers have the same value in every instance of a module.
    #[cfg(target_arch = "wasm32")]
    let entry: fn(WorkerScope) = unsafe { std::mem::transmute(entry as usize) };
    #[cfg(target_arch = "wasm32")]
    runtime::run_batch(|| entry(WorkerScope(js::global())));
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (entry, WorkerScope(js::global()), runtime::NIL);
}

/// Run a function on another thread. Dropping the future stops it.
///
/// This starts a worker for each call, which takes a few milliseconds. For many
/// small jobs, keep one [`Worker`] and send it messages.
pub async fn run_in_worker(work: fn(Vec<u8>) -> Vec<u8>, input: Vec<u8>) -> Result<Vec<u8>, JsError> {
    fn serve(scope: WorkerScope) {
        let reply = scope.clone();
        scope.on_message(move |job: JsObject| {
            let run = || {
                let work: u32 = job.get_as("work")?;
                let input = job.get("input")?.object()?.bytes()?;
                #[cfg(target_arch = "wasm32")]
                // SAFETY: the index of a `fn(Vec<u8>) -> Vec<u8>`, see below.
                let output = unsafe { std::mem::transmute::<usize, fn(Vec<u8>) -> Vec<u8>>(work as usize) }(input);
                #[cfg(not(target_arch = "wasm32"))]
                let output = if work == 0 { input } else { Vec::new() };
                reply.send(Typed(&output))
            };
            if let Err(error) = run() {
                crate::platform::write_log(&format!("worker: {error}"), true);
            }
        });
    }
    let worker = Worker::spawn(serve)?;
    let parts = js::global().get("Promise")?.object()?.call("withResolvers", ())?.object()?;
    let promise = parts.get("promise")?.object()?;
    let failed = parts.clone();
    worker.on_message(move |output: JsObject| {
        let _ = parts.run("resolve", (output,));
    });
    worker.on_error(move |message| {
        let _ = failed.run("reject", (message,));
    });
    worker.send(js::Record(&[("work", &(work as usize as u32)), ("input", &Typed(&input))]))?;
    drop(input);
    let output = promise.wait().await?.object()?.bytes();
    drop(worker);
    output
}

/// Memory that several workers can use at once: a `SharedArrayBuffer`. Send
/// [`object`](SharedBytes::object) to a worker, and wrap it again there.
///
/// Browsers only allow this on pages that are cross-origin isolated (the
/// `Cross-Origin-Opener-Policy` and `Cross-Origin-Embedder-Policy` headers).
#[derive(Clone)]
pub struct SharedBytes {
    buffer: JsObject,
    /// An `Int32Array` over the buffer, for atomics.
    words: JsObject,
}

impl SharedBytes {
    /// `len` is in bytes, and has to be a multiple of four.
    pub fn new(len: usize) -> Result<Self, JsError> {
        Self::from_object(js::global().construct("SharedArrayBuffer", (len,))?)
    }

    pub fn from_object(buffer: JsObject) -> Result<Self, JsError> {
        let words = js::global().construct("Int32Array", (&buffer,))?;
        Ok(SharedBytes { buffer, words })
    }

    pub fn object(&self) -> &JsObject {
        &self.buffer
    }

    /// Not atomic: use the methods below to agree on who may access what.
    pub fn read<T: Element + Default>(&self, offset: usize, count: usize) -> Vec<T> {
        let mut out = vec![T::default(); count];
        // SAFETY: `Element` is only implemented for plain numbers.
        let bytes = unsafe { std::slice::from_raw_parts_mut(out.as_mut_ptr().cast::<u8>(), size_of_val(&out[..])) };
        self.buffer.read_bytes(offset, bytes);
        out
    }

    pub fn write<T: Element>(&self, offset: usize, data: &[T]) {
        self.buffer.write_bytes(offset, js::as_bytes(data));
    }

    fn atomic(&self, method: &'static str, index: usize, value: i32) -> Result<i32, JsError> {
        js::global().get("Atomics")?.object()?.call_as(method, (&self.words, index, value))
    }

    /// Atomically read the `i32` at `index`, which counts in units of four bytes.
    pub fn load(&self, index: usize) -> Result<i32, JsError> {
        js::global().get("Atomics")?.object()?.call_as("load", (&self.words, index))
    }

    pub fn store(&self, index: usize, value: i32) -> Result<(), JsError> {
        self.atomic("store", index, value).map(drop)
    }

    /// Returns the value before the addition.
    pub fn add(&self, index: usize, value: i32) -> Result<i32, JsError> {
        self.atomic("add", index, value)
    }

    /// Block until the value at `index` is no longer `current`. Only in workers.
    pub fn wait(&self, index: usize, current: i32) -> Result<(), JsError> {
        js::global().get("Atomics")?.object()?.run("wait", (&self.words, index, current))
    }

    /// Wake up to `count` workers that wait on `index`.
    pub fn notify(&self, index: usize, count: i32) -> Result<i32, JsError> {
        self.atomic("notify", index, count)
    }
}

/// Where the script and scope of a service worker are.
pub struct WorkerUrls {
    pub script: &'static str,
    pub scope: &'static str,
}

impl Default for WorkerUrls {
    fn default() -> Self {
        WorkerUrls { script: "./sw.js", scope: "./" }
    }
}

/// Register the service worker that `super-crunch-ui build --offline` generates, or one
/// of your own.
pub async fn register_service_worker(urls: WorkerUrls) -> Result<JsObject, JsError> {
    let container = js::global().get("navigator")?.object()?.get("serviceWorker")?.object()?;
    let module = js::Record(&[("scope", &urls.scope), ("type", &"module")]);
    match container.call_async("register", (urls.script, module)).await {
        Ok(registration) => registration.object(),
        // Some browsers only take classic scripts.
        Err(_) => container.call_async("register", (urls.script, js::Record(&[("scope", &urls.scope)]))).await?.object(),
    }
}
