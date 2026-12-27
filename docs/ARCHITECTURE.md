# Architecture

## The path of an event

```
 browser                      js/index.js                         wasm
 ───────                      ───────────                         ────
 click ──────────────────────▶ collect handler ids
                               write event into wasm memory
                               ww_dispatch() ───────────────────▶ run handlers
                                                                  signals change
                                                                  effects run, emit ops
                               read the batch from memory ◀────── return
                               apply ops to the DOM
 style, layout, paint ◀─────── return
```

One event is one call into wasm, and its DOM changes are complete when the event
handler returns. There is no scheduler and no extra frame of delay. Batches are
read directly from wasm memory: nothing is copied or serialised.

## Why operations, and not a virtual DOM

Wasm cannot reach the DOM, so something has to cross the boundary. Crossing it for
every change costs a call each time, plus the decoding of every string. Sending
a tree and comparing it costs time in proportion to the page. A list of
operations costs time in proportion to the change.

Operations are `u32` words. All strings of a batch are concatenated, and
operations hold only their lengths, in UTF-16 units. JS decodes the text once and
takes substrings, which engines do without copying. [PROTOCOL.md](PROTOCOL.md)
has the details.

## State (`runtime.rs`, `signal.rs`)

Signals, memos and effects form a graph. A write marks what depends on it: direct
dependents as dirty, indirect ones as "check". When the batch ends, effects run
in order; one marked "check" first asks its sources whether they really changed.
So a memo that computes the same value again stops the update there, and nothing
runs twice or sees a mixture of old and new state.

Everything lives in one array of slots. Handles such as `Signal<T>` are an index
and a version, so they are `Copy` and can be moved into any closure. Using one
whose component is gone panics with a message instead of reading something else.

Slots also form a tree of ownership. An effect owns what is created while it runs,
and frees it before it runs again. List items and `show` branches are owners too.
Handlers, timers, callbacks and async tasks run on behalf of the owner that
created them, so removing a component stops its timers, cancels its tasks and
aborts its requests.

## Views (`template.rs`, `view.rs`, `each.rs`, the macro)

`view!` splits markup into a static part and the places that can change. The
static part becomes a template that JS builds once and then copies with
`cloneNode`, the fastest way to create elements. Places that change get
consecutive node ids, in document order, so one operation creates and names any
number of nodes.

A `{value}` in the markup is an empty text node. It shows text itself, or marks
the position before which other content is inserted. No comment nodes or wrapper
elements are needed.

All text and attribute values of one `view!` share one effect. When a signal
that any of them reads changes, each is evaluated again and compared with what
it wrote last, and only those that differ are written. One effect per view, not
one per value, makes a view cheaper to create and to remove, which is what long
lists consist of. The price is that the other values of the same view are
evaluated again as well, so an expensive computation belongs in a `memo`.
Whatever produces structure has an effect of its own: a child view, `show`, a
list. So has a form control.

`each` keeps list items by key. It skips what stayed in place at both ends, then
finds the longest run of items already in order and moves only the others. An
item's signal owns everything its view created, so removing an item frees all of
it at once.

Form controls are controlled by state: after each edit, the property is written
again from the signal. If a handler rejects a character, it disappears.

## Startup (`bin/build.mjs`, `bin/prerender.mjs`)

A production build runs the app in Node, reads the resulting document from the
mirror, and writes it into `index.html`. Small stylesheets go into the page too,
so the first screen needs a single round trip. Hints make the browser fetch the
script and the module at the same time, and wasm compiles while it downloads.

When the app starts, it builds its document off screen and exchanges it for the
prerendered one within one task, so nothing flickers. This is not hydration: there
is no matching of existing nodes, and no way for it to go wrong. The price is
that the first screen is built twice.

For a first screen with tens of thousands of elements that price is too high:
the browser is busy with the prerendered page while the app could already run.
Such an app turns prerendering off in its `Cargo.toml`, as `examples/grid` does,
and the build points it out when a first screen is large:

```toml
[package.metadata.super-crunch-ui]
prerender = false
```

Apps that need data from the browser get an "Unavailable" error while
prerendering, and usually show the same as while loading.

## The verifier (`mirror.rs`, `js/verify.js`)

With the `verify` feature, every batch is also interpreted inside wasm, by code
that shares nothing with the JS that changes the DOM. After each batch, both
documents are compared: structure, node identity, text, attributes, properties,
styles, handlers. A difference means a bug in one of the two, or that other
code changed the page. For the latter there is a `MutationObserver` as well.

`opaque` on an element says that its contents belong to someone else, such as a
map or an editor widget.

## Browser APIs (`js.rs`, `js/bridge.js`, `web/`)

JS objects stay in a table in JS, and Rust holds an index. Dropping the last clone
frees the entry. There are ten primitive operations, such as get, set, call and
construct, which together reach everything that JS can. Exceptions become `Err`.

Calls run immediately by default. Inside `queued(|| ..)`, calls whose result is
not needed join the current batch, in order with the DOM operations around them.

Promises are futures, run by an executor that is part of the runtime. Tasks run in
the microtask of the promise that wakes them, so awaiting adds no delay.

`crates/super-crunch-ui-api` is generated from the WebIDL of all web standards. Every
method is a thin wrapper over the primitives, and the linker drops unused ones.

Workers instantiate the same module with a memory of their own and start at a
given function. They exchange messages, or use `SharedBytes` for shared memory.
Threads that share the whole Rust heap would need a nightly compiler and a
rebuilt standard library, so they are not offered.

## Limits

* Input during startup is lost until wasm runs.
* If a batch fails to apply, the app stops: wasm and the DOM could no longer be
  trusted to agree.
* A panic ends the app, as `panic = "abort"` keeps the module small.
* Search engines and link previews see the prerendered first screen, not other
  routes. There is no server rendering per request.
