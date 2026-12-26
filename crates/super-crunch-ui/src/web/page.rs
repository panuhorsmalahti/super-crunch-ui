use crate::js::{self, Callback, JsError, JsObject, JsValue};
use crate::{NodeRef, ReadSignal, after_update, on_cleanup, signal};

fn document() -> Result<JsObject, JsError> {
    js::global().get("document")?.object()
}

pub fn set_title(title: &str) {
    let _ = document().and_then(|d| d.set("title", title));
}

fn clipboard() -> Result<JsObject, JsError> {
    js::global().get("navigator")?.object()?.get("clipboard")?.object()
}

/// Needs a user action, such as a click, shortly before.
pub async fn clipboard_write(text: &str) -> Result<(), JsError> {
    clipboard()?.call_async("writeText", (text,)).await?.to()
}

/// The browser may ask the user for permission.
pub async fn clipboard_read() -> Result<String, JsError> {
    clipboard()?.call_async("readText", ()).await?.to()
}

/// Whether a media query such as `(prefers-color-scheme: dark)` matches.
pub fn media_query(query: &str) -> ReadSignal<bool> {
    let matches = signal(false);
    if let Ok(list) = js::global().call_as::<JsObject>("matchMedia", (query,)) {
        matches.set(list.get_as("matches").unwrap_or(false));
        list.on("change", move |e| matches.set(e.get_as("matches").unwrap_or(false)));
    }
    matches.read_only()
}

/// Whether the tab is in the foreground.
pub fn page_visible() -> ReadSignal<bool> {
    let visible = signal(true);
    if let Ok(document) = document() {
        let read = {
            let document = document.clone();
            move || visible.set(document.get_as::<String>("visibilityState").as_deref() != Ok("hidden"))
        };
        read();
        document.on("visibilitychange", move |_| read());
    }
    visible.read_only()
}

/// Width and height of the window's viewport, in CSS pixels.
pub fn viewport_size() -> ReadSignal<(f64, f64)> {
    let size = signal((0.0, 0.0));
    let read = move || {
        let window = js::global();
        if let (Ok(w), Ok(h)) = (window.get_as("innerWidth"), window.get_as("innerHeight")) {
            size.set((w, h));
        }
    };
    read();
    js::global().on("resize", move |_| read());
    size.read_only()
}

/// Watch an element with one of the `*Observer` classes.
fn observe(class: &'static str, element: NodeRef, mut f: impl FnMut(JsObject) + 'static) {
    let callback = Callback::with(move |entries: Vec<JsObject>| {
        if let Some(entry) = entries.into_iter().last() {
            f(entry);
        }
    });
    // The element exists only once the batch is applied.
    after_update(move || {
        if let Ok(observer) = js::global().construct(class, (&callback,)) {
            let _ = observer.run("observe", (element,));
            on_cleanup(move || {
                let _ = observer.run("disconnect", ());
                drop(callback);
            });
        }
    });
}

/// Content width and height of an element, kept up to date.
pub fn element_size(element: NodeRef) -> ReadSignal<(f64, f64)> {
    let size = signal((0.0, 0.0));
    observe("ResizeObserver", element, move |entry| {
        let rect = entry.get("contentRect").and_then(JsValue::object);
        if let Ok(rect) = rect {
            size.set((rect.get_as("width").unwrap_or(0.0), rect.get_as("height").unwrap_or(0.0)));
        }
    });
    size.read_only()
}

/// Whether any part of an element is scrolled into view.
pub fn in_viewport(element: NodeRef) -> ReadSignal<bool> {
    let visible = signal(false);
    observe("IntersectionObserver", element, move |entry| {
        visible.set(entry.get_as("isIntersecting").unwrap_or(false));
    });
    visible.read_only()
}
