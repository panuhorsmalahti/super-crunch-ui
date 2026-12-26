use crate::js::{self, Callback, FromJs, JsError, JsObject, JsValue, TypedView};
use crate::on_cleanup;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum SocketEvent {
    Open,
    Text(String),
    Binary(Vec<u8>),
    /// The last event. `clean` is false if the connection was lost.
    Closed { code: u16, reason: String, clean: bool },
}

/// A WebSocket. Closed when the component that opened it goes away.
#[derive(Clone)]
pub struct Socket(JsObject);

impl Socket {
    pub fn connect(url: &str, on_event: impl FnMut(SocketEvent) + 'static) -> Result<Self, JsError> {
        let socket = js::global().construct("WebSocket", (url,))?;
        socket.set("binaryType", "arraybuffer")?;
        let on_event = Rc::new(RefCell::new(on_event));
        let mut callbacks = Vec::new();
        let mut listen = |name: &'static str, convert: fn(JsObject) -> Result<SocketEvent, JsError>| {
            let on_event = on_event.clone();
            let callback = Callback::with(move |event: JsObject| {
                if let Ok(event) = convert(event) {
                    on_event.borrow_mut()(event);
                }
            });
            let result = socket.run("addEventListener", (name, &callback));
            callbacks.push(callback);
            result
        };
        listen("open", |_| Ok(SocketEvent::Open))?;
        listen("message", |e| {
            Ok(match e.get("data")? {
                JsValue::String(text) => SocketEvent::Text(text),
                data => SocketEvent::Binary(data.object()?.bytes()?),
            })
        })?;
        listen("close", |e| {
            Ok(SocketEvent::Closed { code: e.get_as("code")?, reason: e.get_as("reason")?, clean: e.get_as("wasClean")? })
        })?;
        let owned = socket.clone();
        on_cleanup(move || {
            let _ = owned.run("close", ());
            drop(callbacks);
        });
        Ok(Socket(socket))
    }

    /// Fails unless the socket is open.
    pub fn send(&self, text: &str) -> Result<(), JsError> {
        self.0.run("send", (text,))
    }

    pub fn send_bytes(&self, bytes: &[u8]) -> Result<(), JsError> {
        self.0.run("send", (TypedView(bytes),))
    }

    pub fn close(&self) {
        let _ = self.0.run("close", ());
    }
}

impl FromJs for Socket {
    fn from_js(value: JsValue) -> Result<Self, JsError> {
        value.object().map(Socket)
    }
}
