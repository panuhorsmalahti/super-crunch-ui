use crate::js::JsError;
use crate::{ReadSignal, Signal, effect, signal, spawn};

/// Data that is loaded asynchronously. See [`resource`].
pub struct Resource<T: 'static> {
    /// The latest result. The old one stays while a new one is loading.
    pub value: ReadSignal<Option<Result<T, JsError>>>,
    pub loading: ReadSignal<bool>,
    reload: Signal<u32>,
}

impl<T> Clone for Resource<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Resource<T> {}

impl<T> Resource<T> {
    pub fn reload(self) {
        self.reload.update(|n| *n += 1);
    }
}

/// Load data, and load it again whenever a signal read by `source` changes. An
/// answer to an outdated question is never shown: that task is cancelled.
pub fn resource<S: 'static, T: 'static, F>(
    source: impl Fn() -> S + 'static,
    load: impl Fn(S) -> F + 'static,
) -> Resource<T>
where
    F: Future<Output = Result<T, JsError>> + 'static,
{
    let value = signal(None);
    let loading = signal(true);
    let reload = signal(0);
    effect(move || {
        reload.get();
        let work = load(source());
        loading.set(true);
        spawn(async move {
            let result = work.await;
            value.update(|v| *v = Some(result));
            loading.set(false);
        });
    });
    Resource { value: value.read_only(), loading: loading.read_only(), reload }
}
