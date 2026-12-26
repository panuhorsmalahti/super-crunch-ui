use crate::js::{self, JsError, JsObject};
use crate::{Signal, effect, signal};

/// `localStorage` or `sessionStorage`.
#[derive(Clone)]
pub struct Storage(JsObject);

impl Storage {
    /// Kept until the user clears it. Fails if the browser blocks storage.
    pub fn local() -> Result<Self, JsError> {
        js::global().get("localStorage")?.object().map(Storage)
    }

    /// Kept until the tab is closed.
    pub fn session() -> Result<Self, JsError> {
        js::global().get("sessionStorage")?.object().map(Storage)
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.0.call_as("getItem", (key,)).ok()?
    }

    /// Fails when the quota is used up.
    pub fn set(&self, key: &str, value: &str) -> Result<(), JsError> {
        self.0.run("setItem", (key, value))
    }

    pub fn remove(&self, key: &str) {
        let _ = self.0.run("removeItem", (key,));
    }

    pub fn keys(&self) -> Vec<String> {
        let len = self.0.get_as("length").unwrap_or(0u32);
        (0..len).filter_map(|i| self.0.call_as("key", (i,)).ok()?).collect()
    }
}

/// A signal that is saved in `localStorage` and follows changes made in other
/// tabs.
pub fn stored(key: &'static str, default: impl Into<String>) -> Signal<String> {
    let storage = Storage::local().ok();
    let default = default.into();
    let value = signal(storage.as_ref().and_then(|s| s.get(key)).unwrap_or_else(|| default.clone()));
    if let Some(storage) = storage {
        js::global().on("storage", move |event| {
            if event.get_as::<Option<String>>("key") == Ok(Some(key.into())) {
                let new: Option<String> = event.get_as("newValue").unwrap_or_default();
                value.set(new.unwrap_or_else(|| default.clone()));
            }
        });
        let mut first = true;
        effect(move || {
            let text = value.get();
            if !std::mem::take(&mut first) {
                let _ = storage.set(key, &text);
            }
        });
    }
    value
}
