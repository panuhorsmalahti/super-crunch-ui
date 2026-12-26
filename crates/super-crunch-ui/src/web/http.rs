use crate::js::{self, FromJs, JsError, JsObject, JsValue, Record, ToJs, Typed};

/// A request being put together. Nothing happens until [`send`](Request::send).
///
/// ```no_run
/// # async fn demo() -> Result<(), super_crunch_ui::js::JsError> {
/// let page = super_crunch_ui::web::fetch("/api/notes").method("POST").body("hello").send().await?;
/// if page.ok() {
///     let text = page.text().await?;
/// }
/// # Ok(()) }
/// ```
#[derive(Clone)]
pub struct Request {
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Body,
    options: Vec<(&'static str, String)>,
}

#[derive(Clone)]
pub enum Body {
    Empty,
    Text(String),
    Bytes(Vec<u8>),
    /// A `Blob`, `FormData`, stream or the like.
    Object(JsObject),
}

impl From<&str> for Body {
    fn from(s: &str) -> Self {
        Body::Text(s.into())
    }
}
impl From<String> for Body {
    fn from(s: String) -> Self {
        Body::Text(s)
    }
}
impl From<Vec<u8>> for Body {
    fn from(b: Vec<u8>) -> Self {
        Body::Bytes(b)
    }
}
impl From<JsObject> for Body {
    fn from(o: JsObject) -> Self {
        Body::Object(o)
    }
}

impl ToJs for Body {
    fn to_js(&self, out: &mut js::Encoder) {
        match self {
            Body::Empty => ().to_js(out),
            Body::Text(s) => s.to_js(out),
            Body::Bytes(b) => Typed(b).to_js(out),
            Body::Object(o) => o.to_js(out),
        }
    }
}

pub fn fetch(url: impl Into<String>) -> Request {
    Request { url: url.into(), method: "GET".into(), headers: Vec::new(), body: Body::Empty, options: Vec::new() }
}

/// Aborts the request if the task waiting for it is dropped.
struct Abort(Option<JsObject>);

impl Drop for Abort {
    fn drop(&mut self) {
        if let Some(controller) = &self.0 {
            let _ = controller.run("abort", ());
        }
    }
}

impl Request {
    pub fn method(mut self, method: &str) -> Self {
        self.method = method.into();
        self
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn body(mut self, body: impl Into<Body>) -> Self {
        self.body = body.into();
        self
    }

    /// A `RequestInit` option such as `credentials`, `cache` or `mode`.
    pub fn option(mut self, name: &'static str, value: &str) -> Self {
        self.options.push((name, value.into()));
        self
    }

    #[cfg(feature = "json")]
    pub fn json(self, value: &impl serde::Serialize) -> Self {
        let body = serde_json::to_string(value).expect("super-crunch-ui: value cannot be represented in JSON");
        self.header("content-type", "application/json").body(body)
    }

    /// Resolves once the headers are there. Dropping the future, for example
    /// because its component went away, aborts the request.
    pub async fn send(self) -> Result<Response, JsError> {
        let controller = js::global().construct("AbortController", ())?;
        let signal = controller.get("signal")?;
        let mut abort = Abort(Some(controller));
        let headers: Vec<Vec<&str>> = self.headers.iter().map(|(k, v)| vec![k.as_str(), v]).collect();
        let mut init: Vec<(&'static str, &dyn ToJs)> =
            vec![("method", &self.method), ("headers", &headers), ("body", &self.body), ("signal", &signal)];
        init.extend(self.options.iter().map(|(k, v)| (*k, v as &dyn ToJs)));
        // Started here rather than in the `await`, whose future would have to
        // keep all of the borrows above.
        let pending = js::global().call("fetch", (&self.url, Record(&init)))?.object()?;
        let response = pending.wait().await;
        abort.0 = None;
        Ok(Response(response?.object()?))
    }
}

#[derive(Clone, Debug)]
pub struct Response(JsObject);

impl Response {
    pub fn status(&self) -> u16 {
        self.0.get_as("status").unwrap_or(0)
    }

    /// The status is 200 to 299.
    pub fn ok(&self) -> bool {
        self.0.get_as("ok").unwrap_or(false)
    }

    pub fn header(&self, name: &str) -> Option<String> {
        self.0.get("headers").ok()?.object().ok()?.call_as("get", (name,)).ok()?
    }

    pub async fn text(&self) -> Result<String, JsError> {
        self.0.call_async("text", ()).await?.to()
    }

    pub async fn bytes(&self) -> Result<Vec<u8>, JsError> {
        self.0.call_async("arrayBuffer", ()).await?.object()?.bytes()
    }

    #[cfg(feature = "json")]
    pub async fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, JsError> {
        let text = self.text().await?;
        serde_json::from_str(&text).map_err(|e| JsError::new("SyntaxError", e.to_string()))
    }

    /// Read the body piece by piece, as it arrives.
    pub async fn chunks(&self, mut f: impl FnMut(Vec<u8>)) -> Result<(), JsError> {
        let reader = self.0.get("body")?.object()?.call("getReader", ())?.object()?;
        loop {
            let part = reader.call_async("read", ()).await?.object()?;
            if part.get_as("done")? {
                return Ok(());
            }
            f(part.get("value")?.object()?.bytes()?);
        }
    }

    /// The JS `Response`.
    pub fn object(&self) -> &JsObject {
        &self.0
    }
}

impl FromJs for Response {
    fn from_js(value: JsValue) -> Result<Self, JsError> {
        value.object().map(Response)
    }
}
