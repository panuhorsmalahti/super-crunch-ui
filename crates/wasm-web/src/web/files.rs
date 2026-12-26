use crate::js::{self, FromJs, JsError, JsObject, JsValue, Record, ToJs, Typed};
use crate::{NodeRef, set_timeout};
use std::rc::Rc;

/// A file the user picked or dropped, or any other `Blob`.
#[derive(Clone, Debug, PartialEq)]
pub struct File(JsObject);

impl FromJs for File {
    fn from_js(value: JsValue) -> Result<Self, JsError> {
        value.object().map(File)
    }
}
impl ToJs for File {
    fn to_js(&self, out: &mut js::Encoder) {
        self.0.to_js(out)
    }
}

impl File {
    /// Make one from memory.
    pub fn new(name: &str, mime: &str, contents: &[u8]) -> Result<Self, JsError> {
        struct Parts<'a>(&'a [u8]);
        impl ToJs for Parts<'_> {
            fn to_js(&self, out: &mut js::Encoder) {
                [Typed(self.0)].as_slice().to_js(out)
            }
        }
        js::global().construct("File", (Parts(contents), name, Record(&[("type", &mime)]))).map(File)
    }

    pub fn name(&self) -> String {
        self.0.get_as("name").unwrap_or_default()
    }

    pub fn size(&self) -> u64 {
        self.0.get_as("size").unwrap_or(0)
    }

    /// The MIME type, or an empty string if it is not known.
    pub fn mime(&self) -> String {
        self.0.get_as("type").unwrap_or_default()
    }

    pub async fn bytes(&self) -> Result<Vec<u8>, JsError> {
        self.0.call_async("arrayBuffer", ()).await?.object()?.bytes()
    }

    pub async fn text(&self) -> Result<String, JsError> {
        self.0.call_async("text", ()).await?.to()
    }

    /// Bytes `start..end`, without reading the rest.
    pub fn slice(&self, start: u64, end: u64) -> Result<File, JsError> {
        self.0.call_as("slice", (start, end))
    }

    /// A URL for this file, for use in `src` or `href`.
    pub fn url(&self) -> Result<ObjectUrl, JsError> {
        let url = js::global().get("URL")?.object()?.call_as("createObjectURL", (self,))?;
        Ok(ObjectUrl(Rc::new(Url(url))))
    }

    pub fn object(&self) -> &JsObject {
        &self.0
    }
}

#[derive(Debug)]
struct Url(String);

impl Drop for Url {
    fn drop(&mut self) {
        if let Ok(class) = js::global().get("URL").and_then(JsValue::object) {
            let _ = class.run("revokeObjectURL", (&self.0,));
        }
    }
}

/// Keeps the file in memory until the last clone is dropped.
#[derive(Clone, Debug)]
pub struct ObjectUrl(Rc<Url>);

impl ObjectUrl {
    pub fn as_str(&self) -> &str {
        &self.0.0
    }
}

/// The files chosen in an `<input type="file">`.
pub fn selected_files(input: NodeRef) -> Vec<File> {
    input.element().and_then(|e| e.get_as("files")).unwrap_or_default()
}

/// The files dropped on the page, from the JS event of a `drop`.
pub fn dropped_files(event: &JsObject) -> Vec<File> {
    event.get("dataTransfer").and_then(JsValue::object).and_then(|d| d.get_as("files")).unwrap_or_default()
}

/// Save data to the user's computer.
pub fn download(name: &str, mime: &str, contents: &[u8]) -> Result<(), JsError> {
    let url = File::new(name, mime, contents)?.url()?;
    let link: JsObject = js::global().get("document")?.object()?.call_as("createElement", ("a",))?;
    link.set("href", url.as_str())?;
    link.set("download", name)?;
    link.run("click", ())?;
    // Some browsers read it only a little later, and the component that asked,
    // such as a dialog, may be gone by then.
    crate::runtime::with_context(crate::runtime::NOBODY, crate::runtime::NIL, || set_timeout(60_000.0, move || drop(url)));
    Ok(())
}
