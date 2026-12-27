//! A UI framework that keeps all application logic in WebAssembly.
//!
//! State changes update a graph of signals, and each batch of changes becomes
//! one compact list of DOM operations that a small JS runtime applies
//! synchronously. The DOM is never read or diffed.
//!
//! ```
//! use super_crunch_ui::*;
//!
//! fn counter() -> View {
//!     let count = signal(0);
//!     view! {
//!         <button on:click={move |_| count.update(|c| *c += 1)}>
//!             "Clicked " {count} " times"
//!         </button>
//!     }
//! }
//!
//! app!(counter);
//! # fn main() {}
//! ```

mod attr;
mod each;
mod event;
mod hash;
pub mod js;
#[cfg(feature = "verify")]
mod mirror;
mod platform;
pub mod proto;
mod runtime;
mod signal;
mod template;
mod view;
pub mod web;

pub use attr::{Attribute, NodeRef, Value, node_ref};
pub use each::{Items, each};
pub use event::Event;
pub use platform::{Timer, frames, log, next_frame, now, request_frame, set_interval, set_timeout, sleep};
pub use runtime::{after_update, flush, live_counts, on_cleanup, spawn, untrack};
pub use signal::{Memo, ReadSignal, Selector, Signal, effect, memo, selector, signal};
pub use view::{Child, Either, Part, View, show, show_or};
pub use super_crunch_ui_macro::view;

/// Used by generated code. Not a public API.
#[doc(hidden)]
pub mod __private {
    pub use crate::attr::{Target, bind, control, listen, opaque};
    pub use crate::template::{Name, Part, Template};
    use crate::view::{Child, Slot, View};

    /// Lets closures infer their argument type.
    pub fn handler<F: FnMut(&crate::Event)>(f: F) -> F {
        f
    }

    pub fn child<C: Child>(anchor: u32, only_child: bool, child: C) -> C::Part {
        child.part(Slot { anchor, only_child })
    }

    /// Evaluate the parts of a view now, and again when their signals change.
    pub fn group(parts: impl crate::view::Part) {
        crate::view::group(parts);
    }

    pub mod abi {
        use std::cell::Cell;

        thread_local! {
            /// ops pointer, ops length, strings pointer, strings length, and
            /// whether to call `ww_after_update` once they are applied.
            static BATCH: Cell<[u32; 5]> = const { Cell::new([0; 5]) };
        }

        fn publish(ops: &[u32], strings: &[u8]) {
            BATCH.set([ops.as_ptr() as usize as u32, ops.len() as u32, strings.as_ptr() as usize as u32, strings.len() as u32, crate::runtime::has_after_update() as u32]);
        }

        fn publish_batch() {
            let (ops, strings) = crate::runtime::rt(|r| ((r.ops.as_ptr(), r.ops.len()), (r.strings.as_ptr(), r.strings.len())));
            // SAFETY: only the addresses are used.
            unsafe { publish(std::slice::from_raw_parts(ops.0, ops.1), std::slice::from_raw_parts(strings.0, strings.1)) };
        }

        pub fn batch() -> *const u32 {
            BATCH.with(|b| b.as_ptr().cast())
        }

        pub fn start(app: fn() -> super::View) {
            std::panic::set_hook(Box::new(|info| crate::platform::write_log(&info.to_string(), true)));
            crate::mount(app);
            publish_batch();
        }

        pub fn event_buffer(bytes: usize) -> *mut u8 {
            crate::event::buffer(bytes)
        }

        pub fn dispatch() -> u32 {
            let flags = crate::event::dispatch();
            publish_batch();
            flags
        }

        pub fn timer(id: u32) {
            crate::runtime::run_batch(|| crate::runtime::run_timer(id));
            publish_batch();
        }

        pub fn after_update() {
            crate::runtime::run_batch(crate::runtime::run_after_update);
            publish_batch();
        }

        pub fn alloc(bytes: usize) -> *mut u8 {
            crate::js::alloc(bytes)
        }

        /// Run a callback. `args` is memory from `alloc` holding `count` values,
        /// and is freed here.
        ///
        /// # Safety
        /// Only for the JS runtime, which keeps to the above.
        pub unsafe fn callback(id: u32, args: *mut u8, count: usize) -> *const u32 {
            let size = size_of::<crate::js::RawValue>();
            // SAFETY: allocated by `alloc` with this capacity. The values are
            // copied out bytewise, so alignment does not matter.
            let args: Vec<_> = unsafe {
                let block = Vec::from_raw_parts(args, 0, count * size);
                let values = block.as_ptr().cast::<crate::js::RawValue>();
                (0..count).map(|i| values.add(i).read_unaligned().take()).collect()
            };
            let result = crate::runtime::run_batch(|| crate::js::run_callback(id, args));
            publish_batch();
            result
        }

        /// Run the entry point of a worker.
        pub fn worker(entry: u32) {
            crate::web::start_worker(entry);
            publish_batch();
        }

        type Reply = std::pin::Pin<Box<dyn Future<Output = Option<crate::js::JsObject>>>>;

        /// Hand the fetch handler to the generated `sw.js`.
        pub fn service_worker(handler: fn(crate::js::JsObject) -> Reply) {
            use crate::js::{Callback, JsValue, global, promise};
            crate::runtime::run_batch(|| {
                let callback = Callback::new(move |args| {
                    let Some(JsValue::Object(request)) = args.into_iter().next() else { return JsValue::Undefined };
                    promise(async move { Ok(handler(request).await) }).map_or(JsValue::Undefined, JsValue::Object)
                });
                let _ = global().set("__superCrunchFetch", &callback);
                std::mem::forget(callback); // as long as the worker runs
            });
            publish_batch();
        }

        /// Publish the serialized mirror. False if it was not compiled in.
        pub fn mirror() -> bool {
            #[cfg(feature = "verify")]
            {
                thread_local! {
                    static TREE: std::cell::RefCell<(Vec<u32>, Vec<u8>)> = const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
                }
                let tree = crate::runtime::rt(|r| r.mirror.serialize());
                publish(&tree.0, &tree.1);
                TREE.set(tree); // moving a Vec does not move its contents
            }
            cfg!(feature = "verify")
        }
    }
}

/// Render an app into the root. `app!` does this; call it directly in tests.
pub fn mount(app: impl FnOnce() -> View) {
    runtime::run_batch(|| app().insert(proto::ROOT_ANCHOR));
}

/// Export an app from a `cdylib`, given its root component.
#[macro_export]
macro_rules! app {
    ($root:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_abi() -> u32 {
            $crate::proto::ABI_VERSION
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_start() {
            $crate::__private::abi::start(|| $root())
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_batch() -> *const u32 {
            $crate::__private::abi::batch()
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_event_buffer(bytes: usize) -> *mut u8 {
            $crate::__private::abi::event_buffer(bytes)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_dispatch() -> u32 {
            $crate::__private::abi::dispatch()
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_timer(id: u32) {
            $crate::__private::abi::timer(id)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_after_update() {
            $crate::__private::abi::after_update()
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_alloc(bytes: usize) -> *mut u8 {
            $crate::__private::abi::alloc(bytes)
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn ww_callback(id: u32, args: *mut u8, count: usize) -> *const u32 {
            unsafe { $crate::__private::abi::callback(id, args, count) }
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_worker(entry: u32) {
            $crate::__private::abi::worker(entry)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_mirror() -> bool {
            $crate::__private::abi::mirror()
        }
    };
}

/// Answer requests in a service worker, with an
/// `async fn(request: JsObject) -> Option<JsObject>`. Return a JS `Response`, or
/// `None` to leave the request to the cache and the network. Used by apps built
/// with `--offline`, next to `app!`.
#[macro_export]
macro_rules! service_worker {
    ($handler:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn ww_service_worker() {
            $crate::__private::abi::service_worker(|request| Box::pin($handler(request)))
        }
    };
}

/// Run apps and inspect the DOM they would produce, without a browser.
#[cfg(feature = "verify")]
pub mod testing {
    use crate::Event;
    use crate::runtime::{rt, run_batch};

    /// Run state changes the way an event handler would.
    pub fn act<R>(f: impl FnOnce() -> R) -> R {
        run_batch(|| crate::untrack(f))
    }

    /// The document as text. `.name=` marks properties; empty text nodes are left out.
    pub fn html() -> String {
        rt(|r| r.mirror.html())
    }

    /// Fire an event at the element with this `id` attribute.
    pub fn fire(id: &str, event_type: &str, event: Event) {
        let handlers = rt(|r| r.mirror.handlers(id, event_type));
        crate::event::dispatch_to(&handlers, &event);
    }

    /// Number of ops words in the last batch.
    pub fn last_ops() -> Vec<u32> {
        rt(|r| r.ops.clone())
    }

    /// Run the pending `after_update` hooks, as the JS runtime would.
    pub fn after_update() {
        run_batch(crate::runtime::run_after_update);
    }

    /// DOM nodes alive in the mirror, attached or not, including templates.
    pub fn mirror_nodes() -> usize {
        rt(|r| r.mirror.node_count())
    }
}
