# super-crunch-ui

A UI framework that runs all application logic in WebAssembly. State changes
become one compact batch of DOM operations, which a small JS runtime applies in
the same event. Apps are written in Rust; the protocol works for any language
that compiles to wasm.

```rust
use super_crunch_ui::*;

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

`site/` has the examples, and three apps built with super-crunch-ui and with other
frameworks: an issue tracker with 20,000 issues (React, Solid), and a grid and a
table as stress tests (React, Solid, plain JavaScript). `site/compare.html`
switches between them.
`.github/workflows/pages.yml` publishes the same files to GitHub Pages; choose
"GitHub Actions" as the source under Settings, Pages.

## What it does

* **Fine-grained updates.** A signal knows which views and lists depend on it.
  When it changes, only their values are evaluated again, and only those that
  differ are written. No tree is rendered again or compared.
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

## Contents

| | |
|---|---|
| `crates/super-crunch-ui` | the framework |
| `crates/super-crunch-ui-macro` | `view!` |
| `crates/super-crunch-ui-api` | generated bindings for browser APIs |
| `js/` | the browser runtime and the verifier |
| `bin/` | `super-crunch-ui dev` and `super-crunch-ui build` |
| `examples/` | `board`, `tracker`, `grid`, `rows`, `media` |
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
npx super-crunch-ui build DIR         # production build in DIR/dist, for a web server
npx super-crunch-ui build DIR --single-file   # one HTML file, also opens from disk
npx super-crunch-ui build DIR --offline       # with a service worker
npm run bench:tracker          # also bench, bench:grid, bench:load, bench:bridge
npm run bindings               # regenerate crates/super-crunch-ui-api
```
