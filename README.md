# wasm-web

A UI framework that runs all application logic in WebAssembly. State changes
become one compact batch of DOM operations, which a small JS runtime applies in
the same event. Apps are written in Rust; the protocol works for any language
that compiles to wasm.

```rust
use wasm_web::*;

fn counter() -> View {
    let count = signal(0);
    view! {
        <button on:click={move |_| count.update(|c| *c += 1)}>
            "Clicked " {count} " times"
        </button>
    }
}

app!(counter);
```

## Try it

Needs Rust with the `wasm32-unknown-unknown` target, and Node 22 or later.

```sh
npm install
npm run dev                 # the task board at a local address, with live reload
npm run site                # everything as plain HTML files in site/
open site/index.html        # works from disk, without a server
npm run build               # only the examples, as examples/*/dist/index.html
```

`site/` has the examples, and the same grid and table built with wasm-web, React,
Solid and plain JavaScript. `site/compare.html` switches between them.
`.github/workflows/pages.yml` publishes the same files to GitHub Pages; choose
"GitHub Actions" as the source under Settings, Pages.

## What it does

* **Fine-grained updates.** Signals know which text node, attribute or list
  depends on them. Nothing is re-rendered or compared.
* **Every element.** All HTML, SVG and MathML tags, attributes, properties and
  events. `view!` rejects misspelled syntax when compiling.
* **A verifier.** In development, the framework keeps its own copy of the
  document inside wasm, builds it from the same operations, and compares it with
  the real DOM after every batch, node by node. It also reports changes made by
  other code. Production builds contain none of this.
* **Instant first screen.** The build runs the app once and puts the result into
  `index.html`, so the page is visible before any script has loaded.
* **All browser APIs.** Rust can use any JS object. Common needs have hand-written
  modules, and the rest has typed bindings generated from the web standards. See
  [docs/BROWSER_APIS.md](docs/BROWSER_APIS.md).

## Is it a good idea?

Yes, with limits you should know about. Measurements are in
[docs/BENCHMARKS.md](docs/BENCHMARKS.md).

* **Wasm cannot touch the DOM**, so every change passes through JS. Batching
  makes that cheap enough: script time is well below React's, roughly level with
  Solid's, and within a factor of two of hand-written JavaScript.
* **The browser is usually the bottleneck.** Style, layout and paint cost the same
  for everybody, and often take longer than the script. In a 100 x 100 grid on a
  fast laptop, React reaches 60 frames per second as well. The difference shows
  with larger documents and slower processors.
* **Solid is close.** A good JS framework with fine-grained updates gets most of
  the benefit. The case for wasm-web is strongest if you want Rust, have heavy
  computation next to the UI, or value the verifier.
* **Downloads are larger than Solid's**, and grow with the app. The prerendered
  first screen hides that, but the page reacts to input only once wasm has
  started.
* **Single calls into browser APIs are slow** compared with JS, at 50 to 100 ns
  each. Move data in bulk.

## Contents

| | |
|---|---|
| `crates/wasm-web` | the framework |
| `crates/wasm-web-macro` | `view!` |
| `crates/wasm-web-api` | generated bindings for browser APIs |
| `js/` | the browser runtime and the verifier |
| `bin/` | `wasm-web dev` and `wasm-web build` |
| `examples/` | `board`, `grid`, `rows`, `media` |
| `bench/` | benchmarks, with the same apps in React, Solid and plain JS |
| `tests/` | browser tests |

* [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how it works, and why
* [docs/PROTOCOL.md](docs/PROTOCOL.md): the binary interface, for other languages
* [docs/BROWSER_APIS.md](docs/BROWSER_APIS.md): browser APIs, status and coverage
* [docs/BENCHMARKS.md](docs/BENCHMARKS.md): results and how they are measured

## Commands

```sh
npm test                       # native and browser tests
BROWSER=firefox npm test       # or webkit; install with `npx playwright install`
npx wasm-web build DIR         # production build in DIR/dist, for a web server
npx wasm-web build DIR --single-file   # one HTML file, also opens from disk
npx wasm-web build DIR --offline       # with a service worker
npm run bench                  # also bench:grid, bench:load, bench:bridge
npm run bindings               # regenerate crates/wasm-web-api
```
