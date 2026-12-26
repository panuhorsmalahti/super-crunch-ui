//! Checks for the JS bridge, async tasks and `web`. Each one runs on demand and
//! reports either "ok" or what went wrong.

use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use super_crunch_ui::js::{self, Callback, JsError, JsObject, JsValue, Record, Typed, TypedView, promise, queued};
use super_crunch_ui::web::{self, SharedBytes, SocketEvent, Worker, WorkerScope};
use super_crunch_ui::*;

type Outcome = Result<(), String>;

macro_rules! same {
    ($left:expr, $right:expr) => {
        let (left, right) = (&$left, &$right);
        if left != right {
            return Err(format!("line {}: {left:?} != {right:?}", line!()));
        }
    };
}

fn text(error: JsError) -> String {
    error.to_string()
}

fn class(name: &'static str) -> JsObject {
    js::global().get(name).unwrap().object().unwrap()
}

fn eval_free_object() -> Result<JsObject, String> {
    js::global().construct("Object", ()).map_err(text)
}

async fn values() -> Outcome {
    let object = eval_free_object()?;
    let round_trip = |value: JsValue| {
        object.set("x", &value).map_err(text)?;
        same!(object.get("x").map_err(text)?, value);
        Ok::<_, String>(())
    };
    for value in [
        JsValue::Undefined, JsValue::Null, JsValue::Bool(true), JsValue::Bool(false), JsValue::Number(-1.5e300),
        JsValue::Number(f64::INFINITY), JsValue::BigInt(i64::MIN), JsValue::BigInt(-1), JsValue::String(String::new()),
        JsValue::String("é🎉\u{FEFF}".repeat(10_000)), JsValue::Object(object.clone()),
    ] {
        // Objects get a new handle each time, so compare those by identity in JS.
        if let JsValue::Object(o) = &value {
            object.set("x", o).map_err(text)?;
            same!(class("Object").call_as("is", (object.get("x").map_err(text)?, o)), Ok(true));
        } else {
            round_trip(value)?;
        }
    }
    same!(class("Math").call_as("max", (1, 2.5, 7u32, -1i64)), Ok(7.0));
    same!(class("JSON").call_as("stringify", (Record(&[("a", &1), ("skip", &None::<i32>), ("b", &vec!["x", "y"])]),)), Ok(r#"{"a":1,"b":["x","y"]}"#.to_string()));
    let array: Vec<String> = js::global().get("Array").unwrap().object().unwrap().call_as("from", ("héy",)).map_err(text)?;
    same!(array, ["h", "é", "y"]);
    object.set_key("dynamic", 5).map_err(text)?;
    same!(object.get_key("dynamic"), Ok(JsValue::Number(5.0)));
    same!(object.has("dynamic"), true);
    object.delete_key("dynamic").map_err(text)?;
    same!(object.has("dynamic"), false);
    same!(js::global().construct("Date", (0,)).map_err(text)?.is_a("Date"), true);
    Ok(())
}

async fn typed_arrays() -> Outcome {
    let floats = [1.5f32, -2.0, 3.25];
    let copy = class("Object").call_as::<JsObject>("freeze", (Record(&[("a", &Typed(&floats))]),)).map_err(text)?;
    let array = copy.get("a").unwrap().object().unwrap();
    same!(array.is_a("Float32Array"), true);
    same!(array.call_as("join", (";",)), Ok("1.5;-2;3.25".to_string()));
    same!(array.bytes().map_err(text)?, floats.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<_>>());
    array.write_bytes(4, &9f32.to_le_bytes());
    same!(array.call_as("at", (1,)), Ok(9.0));
    // A view lets JS write straight into our memory.
    let random = [0u8; 64];
    class("crypto").call("getRandomValues", (TypedView(&random),)).map_err(text)?;
    same!(std::hint::black_box(&random).iter().any(|&b| b != 0), true);
    Ok(())
}

async fn errors() -> Outcome {
    let error = js::global().call("noSuchFunction", ()).unwrap_err();
    same!(error.name, "TypeError");
    same!(error.is_unavailable(), false);
    same!(class("JSON").call("parse", ("{",)).unwrap_err().name, "SyntaxError");
    same!(class("JSON").call_as::<u32>("stringify", (1,)).unwrap_err().name, "TypeError");
    Ok(())
}

async fn callbacks() -> Outcome {
    let calls = Rc::new(Cell::new(0));
    let state = signal(0);
    let counter = calls.clone();
    // Runs while wasm is waiting for `map`, inside the current batch.
    let double = Callback::new(move |args| {
        counter.set(counter.get() + 1);
        state.update(|s| *s += 1);
        let n: f64 = args[0].clone().to().unwrap();
        JsValue::String(format!("<{}>", n * 2.0))
    });
    let list: JsObject = class("Array").call_as("of", (1, 2, 3)).map_err(text)?;
    let mapped: Vec<String> = list.call_as("map", (&double,)).map_err(text)?;
    same!(mapped, ["<2>", "<4>", "<6>"]);
    same!((calls.get(), state.peek()), (3, 3));

    // After it is dropped, the function is inert, even if its id is reused.
    let holder = eval_free_object()?;
    holder.set("f", &double).map_err(text)?;
    drop(double);
    sleep(1.0).await;
    let _other = Callback::new(|_| JsValue::Bool(true));
    same!(holder.call("f", (1,)), Ok(JsValue::Undefined));
    same!(calls.get(), 3);
    Ok(())
}

async fn promises() -> Outcome {
    let promises = class("Promise");
    same!(promises.call_async("resolve", ("yes",)).await, Ok(JsValue::String("yes".into())));
    let error = class("Error");
    let reason = error.apply(("no",)).map_err(text)?;
    let rejected = promises.call_async("reject", (reason,)).await.unwrap_err();
    same!((rejected.name.as_str(), rejected.message.as_str()), ("Error", "no"));
    // The other direction.
    let ours = promise(async {
        sleep(1.0).await;
        Ok(42)
    }).map_err(text)?;
    same!(ours.wait().await, Ok(JsValue::Number(42.0)));
    let failing = promise(async { Err::<(), _>(JsError::new("Error", "broken")) }).map_err(text)?;
    same!(failing.wait().await.unwrap_err().message, "broken");
    let start = now();
    sleep(20.0).await;
    next_frame().await;
    same!(now() - start >= 19.0, true);
    Ok(())
}

/// Queued calls run in order with the DOM changes around them.
async fn queue() -> Outcome {
    let document = class("document");
    let log: JsObject = class("Array").call_as("of", ()).map_err(text)?;
    let element: JsObject = document.call_as("querySelector", ("#queue-target",)).map_err(text)?;
    let before: String = element.get_as("textContent").map_err(text)?;
    queued(|| {
        log.run("push", ("é🎉", 1, Typed(&[1u8, 2, 3, 4, 5]), "last")).unwrap();
        // Dropped before the queue runs; it still has to work.
        let temporary: JsObject = class("Array").call_as("of", ("temporary",)).unwrap();
        temporary.run("push", ("x",)).unwrap();
        log.run("push", (&temporary,)).unwrap();
        log.set("extra", "text").unwrap();
    });
    same!(log.get_as("length"), Ok(0));
    sleep(0.0).await;
    same!(log.get_as("length"), Ok(5));
    same!(class("JSON").call_as("stringify", (&log,)), Ok(r#"["é🎉",1,{"0":1,"1":2,"2":3,"3":4,"4":5},"last",["temporary","x"]]"#.to_string()));
    same!(log.get_as("extra"), Ok("text".to_string()));
    same!(before, "target");
    Ok(())
}

async fn listeners() -> Outcome {
    let target = js::global().construct("EventTarget", ()).map_err(text)?;
    let seen = Rc::new(RefCell::new(Vec::new()));
    let fire = |detail: i32| {
        let event = js::global().construct("CustomEvent", ("ping", Record(&[("detail", &detail)]))).unwrap();
        target.call("dispatchEvent", (event,)).unwrap();
    };
    let alive = signal(true);
    let (t, s) = (target.clone(), seen.clone());
    // The effect stands in for a component.
    effect(move || {
        if alive.get() {
            let s = s.clone();
            t.on("ping", move |e| s.borrow_mut().push(e.get_as::<i32>("detail").unwrap()));
        }
    });
    fire(1);
    alive.set(false);
    sleep(0.0).await;
    fire(2);
    same!(*seen.borrow(), [1]);
    Ok(())
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
struct Echo {
    method: String,
    body: String,
    header: Option<String>,
}

async fn http() -> Outcome {
    let response = web::fetch("/echo").method("POST").header("x-test", "é".escape_unicode().to_string().as_str()).json(&vec![1, 2]).send().await.map_err(text)?;
    same!((response.status(), response.ok()), (200, true));
    same!(response.header("content-type"), Some("application/json".to_string()));
    let echo: Echo = response.json().await.map_err(text)?;
    same!(echo, Echo { method: "POST".into(), body: "[1,2]".into(), header: Some("\\u{e9}".into()) });
    let bytes = web::fetch("/echo").method("PUT").body(vec![0xF0, 0x9F, 0x8E, 0x89]).send().await.map_err(text)?;
    same!(bytes.json::<Echo>().await.map_err(text)?.body, "🎉");
    let missing = web::fetch("/missing").send().await.map_err(text)?;
    same!((missing.status(), missing.ok()), (404, false));
    let mut parts = 0;
    let mut size = 0;
    web::fetch("/slow").send().await.map_err(text)?.chunks(|c| { parts += 1; size += c.len() }).await.map_err(text)?;
    same!((parts > 1, size), (true, 6));
    Ok(())
}

/// Removing a component drops its tasks, which aborts their requests.
async fn cancellation() -> Outcome {
    let shown = signal(true);
    let finished = signal(false);
    effect(move || {
        if shown.get() {
            spawn(async move {
                let _ = web::fetch("/never").send().await;
                finished.set(true);
            });
        }
    });
    sleep(30.0).await;
    shown.set(false);
    sleep(30.0).await;
    same!(finished.peek(), false);
    let aborted: String = web::fetch("/aborted").send().await.map_err(text)?.text().await.map_err(text)?;
    same!(aborted, "1");
    Ok(())
}

async fn resources() -> Outcome {
    let id = signal(1);
    let data = web::resource(move || id.get(), |id| async move {
        // The first answer arrives last.
        sleep(if id == 1 { 60.0 } else { 5.0 }).await;
        Ok(id * 10)
    });
    same!(data.loading.peek(), true);
    sleep(5.0).await;
    id.set(2);
    sleep(100.0).await;
    same!((data.loading.peek(), data.value.peek()), (false, Some(Ok(20))));
    Ok(())
}

async fn storage() -> Outcome {
    let storage = web::Storage::local().map_err(text)?;
    storage.set("k", "vä").map_err(text)?;
    same!((storage.get("k"), storage.keys().contains(&"k".into())), (Some("vä".into()), true));
    storage.remove("k");
    same!(storage.get("k"), None);
    let saved = web::stored("saved", "default");
    same!(saved.peek(), "default");
    saved.set("changed".into());
    sleep(0.0).await;
    same!(storage.get("saved"), Some("changed".to_string()));
    same!(web::stored("saved", "default").peek(), "changed");
    storage.remove("saved");
    Ok(())
}

async fn sockets() -> Outcome {
    let events = signal(Vec::new());
    let location = class("location");
    let url = format!("ws://{}/socket", location.get_as::<String>("host").map_err(text)?);
    let socket = web::Socket::connect(&url, move |e| events.update(|l| l.push(e))).map_err(text)?;
    while events.with(Vec::is_empty) {
        sleep(2.0).await;
    }
    socket.send("hello é").map_err(text)?;
    socket.send_bytes(&[1, 2, 255]).map_err(text)?;
    while events.with(Vec::len) < 3 {
        sleep(2.0).await;
    }
    socket.close();
    while events.with(Vec::len) < 4 {
        sleep(2.0).await;
    }
    same!(events.peek()[..3], [SocketEvent::Open, SocketEvent::Text("hello é".into()), SocketEvent::Binary(vec![1, 2, 255])]);
    same!(matches!(events.peek()[3], SocketEvent::Closed { .. }), true);
    Ok(())
}

async fn files() -> Outcome {
    let file = web::File::new("a.txt", "text/plain", "sisältö".as_bytes()).map_err(text)?;
    same!((file.name(), file.size(), file.mime()), ("a.txt".into(), 9, "text/plain".into()));
    same!(file.text().await, Ok("sisältö".to_string()));
    same!(file.slice(0, 3).map_err(text)?.bytes().await, Ok(b"sis".to_vec()));
    let url = file.url().map_err(text)?;
    let read = web::fetch(url.as_str()).send().await.map_err(text)?.text().await;
    same!(read, Ok("sisältö".to_string()));
    let address = url.as_str().to_string();
    drop(url);
    same!(web::fetch(address).send().await.is_err(), true);
    Ok(())
}

fn sum_of_squares(input: Vec<u8>) -> Vec<u8> {
    let sum: u64 = input.iter().map(|&b| b as u64 * b as u64).sum();
    sum.to_le_bytes().to_vec()
}

/// Echoes, with proof that it runs in a worker.
fn echo_worker(scope: WorkerScope) {
    let reply = scope.clone();
    let count = Cell::new(0);
    scope.on_message(move |text: String| {
        count.set(count.get() + 1);
        let place = if js::global().has("document") { "page" } else { "worker" };
        reply.send(format!("{text} {} {place}", count.get())).unwrap();
    });
}

async fn workers() -> Outcome {
    let output = web::run_in_worker(sum_of_squares, vec![3, 4, 200]).await.map_err(text)?;
    same!(output, 40025u64.to_le_bytes().to_vec());

    let worker = Worker::spawn(echo_worker).map_err(text)?;
    let replies = signal(Vec::<String>::new());
    worker.on_message(move |m| replies.update(|r| r.push(m)));
    // Sent before the worker has started, so they have to wait.
    worker.send("a").map_err(text)?;
    worker.send("b").map_err(text)?;
    while replies.with(Vec::len) < 2 {
        sleep(2.0).await;
    }
    same!(replies.peek(), ["a 1 worker", "b 2 worker"]);
    Ok(())
}

/// Adds 1 to a shared counter a thousand times, then reports.
fn count_worker(scope: WorkerScope) {
    let reply = scope.clone();
    scope.on_message(move |buffer: JsObject| {
        let shared = SharedBytes::from_object(buffer).unwrap();
        shared.wait(1, 0).unwrap(); // until everyone is ready
        for _ in 0..1000 {
            shared.add(0, 1).unwrap();
        }
        reply.send(true).unwrap();
    });
}

async fn shared_memory() -> Outcome {
    let shared = SharedBytes::new(64).map_err(text)?;
    shared.write(32, &[1.5f32, 2.5]);
    same!(shared.read::<f32>(32, 2), [1.5, 2.5]);
    let done = signal(0);
    let workers: Vec<Worker> = (0..3).map(|_| {
        let worker = Worker::spawn(count_worker).unwrap();
        worker.on_message(move |_: bool| done.update(|d| *d += 1));
        worker.send(shared.object()).unwrap();
        worker
    }).collect();
    sleep(50.0).await;
    shared.store(1, 1).map_err(text)?;
    shared.notify(1, 3).map_err(text)?;
    while done.peek() < workers.len() {
        sleep(2.0).await;
    }
    same!(shared.load(0), Ok(3000));
    Ok(())
}

async fn page() -> Outcome {
    web::set_title("from wasm");
    let document = class("document");
    same!(document.get_as::<String>("title"), Ok("from wasm".to_string()));
    same!(web::media_query("(min-width: 1px)").peek(), true);
    same!(web::media_query("(max-width: 1px)").peek(), false);
    same!(web::page_visible().peek(), true);
    let (width, height) = web::viewport_size().peek();
    same!((Ok(width), Ok(height)), (js::global().get_as("innerWidth"), js::global().get_as("innerHeight")));
    Ok(())
}

/// Browsers only allow it with a permission or a click, so it has its own test.
async fn clipboard() -> Outcome {
    web::clipboard_write("copied \u{1f4cb}").await.map_err(text)?;
    same!(web::clipboard_read().await.map_err(text)?, "copied \u{1f4cb}");
    Ok(())
}

async fn download() -> Outcome {
    web::download("report.txt", "text/plain", b"contents").map_err(text)
}

/// Only in the offline build, which has the script.
async fn service_worker() -> Outcome {
    let registration = web::register_service_worker(web::WorkerUrls::default()).await.map_err(text)?;
    same!(registration.is_a("ServiceWorkerRegistration"), true);
    let container = class("navigator").get("serviceWorker").map_err(text)?.object().map_err(text)?;
    container.get("ready").map_err(text)?.object().map_err(text)?.wait().await.map_err(text)?;
    Ok(())
}

pub fn view() -> View {
    let result = signal(String::new());
    let run = move |name: &'static str, test: std::pin::Pin<Box<dyn Future<Output = Outcome>>>| {
        result.set(format!("{name}..."));
        spawn(async move {
            let outcome = test.await;
            result.set(format!("{name}: {}", outcome.err().unwrap_or("ok".into())));
        });
    };
    macro_rules! buttons {
        ($($name:ident)*) => {
            view! { $(<button data-check={stringify!($name)} on:click={move |_| run(stringify!($name), Box::pin($name()))}>{stringify!($name)}</button>)* }
        };
    }

    // Measured after every change, in time for the same frame.
    let box_ref = node_ref();
    let wide = signal(false);
    let measured = signal(0.0);
    let observed = web::element_size(box_ref);
    effect(move || {
        wide.get();
        after_update(move || {
            let width = box_ref.element().and_then(|e| e.get_as("offsetWidth"));
            measured.set(width.unwrap_or(-1.0));
        });
    });
    let seen = web::in_viewport(box_ref);
    let dropped = signal(String::new());
    let widget = node_ref();
    after_update(move || {
        if let Ok(element) = widget.element() {
            element.on("drop", move |event| {
                let names = web::dropped_files(&event).iter().map(|f| f.name()).collect::<Vec<_>>();
                dropped.set(format!("{names:?}"));
            });
        }
        // Stands in for a third-party widget.
        if let Ok(element) = widget.element() {
            let _ = element.set("innerHTML", "<b>not ours</b>");
        }
    });
    let router = web::Router::hash();

    view! {
        <section>
            {buttons!(values typed_arrays errors callbacks promises queue listeners http cancellation resources storage sockets files workers shared_memory page clipboard download service_worker)}
            <output id="check">{result}</output>
            <p id="queue-target">"target"</p>
            <button id="widen" on:click={move |_| wide.set(!wide.peek())}>"widen"</button>
            <div id="box" ref={box_ref} style:width={move || if wide.get() { "200px" } else { "100px" }}/>
            <output id="measured">{measured}</output>
            <output id="observed">{move || observed.get().0}</output>
            <output id="seen">{move || if seen.get() { "in view" } else { "out of view" }}</output>
            <output id="dropped">{dropped}</output>
            <div id="widget" ref={widget} opaque/>
            <nav><a id="to-user" href={router.href("/users/7?tab=a%20b")}>"user"</a></nav>
            <output id="route">{move || router.path().with(|p| match web::matches("/users/:id", p) {
                Some(params) => format!("user {} {:?}", params.get("id").unwrap(), router.query("tab")),
                None => format!("other {p}"),
            })}</output>
        </section>
    }
}
