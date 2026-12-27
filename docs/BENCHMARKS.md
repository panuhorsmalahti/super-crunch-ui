# Benchmarks

Production builds, run one after the other in changing order.

```sh
npm run bench:tracker  # the issue tracker: a realistic app
npm run bench          # table rows, after js-framework-benchmark
npm run bench:grid     # boxes that change every frame
npm run bench:load     # loading, with a slower network and processor
npm run bench:bridge   # calls into browser APIs
npm run bench:report   # update the tables below
```

## The issue tracker

This is the test that resembles a real app, and the one to judge by: 20,000
issues with a search box, filters with counts, sortable columns, pages of 100
rows, a panel that edits the selected issue, a board, and batches of 200 changes
as a server would push them. It exists three times: `examples/tracker` in
super-crunch-ui, `bench/apps/tracker-react.jsx` and `bench/apps/tracker-solid.jsx`.

* **The same work.** Every version keeps the same data and uses the same
  algorithms: sort everything with a comparator, filter, take a page. Nothing is
  indexed or updated incrementally, in any of them.
* **The same page.** After each interaction the driver compares the pages of all
  versions, element by element, and fails if they differ.
* **Each written the usual way.** React has one reducer, `useMemo` for what is
  derived, memoised components and rows keyed by id. Solid has signals, memos,
  a store reconciled by id, and `<For>`. There is no hand-written version: nobody
  builds an app like this without a framework.
* **Two kinds of interactions.** Where the rows are replaced (searching,
  filtering, paging, switching views), most of the script time is the browser
  creating and removing elements, which costs every version the same. Where data
  changes (editing, updates from the server, sorting), most of it is the app's
  own sorting and filtering, and there the difference is between Rust in wasm and
  JavaScript more than between frameworks.
* **The processor is warmed up before each sample.** One that has been idle runs
  slowly for the first few milliseconds of work. The quicker a version is, the
  more of its time falls into that span, and so does the layout that follows,
  although that is the same work for every version. Without the warm-up,
  super-crunch-ui measures about a tenth slower and the others the same as with
  it. `npm run bench:tracker -- --warm 0` shows it.
* **Loading** is measured too, as the time until a click does something. All
  versions create the 20,000 issues when they start.

## The table and the grid

Stress tests of one thing each: creating and changing table rows, and changing
many elements in every frame. Here every app exists four times, the fourth in
plain JavaScript written for speed.

* **Script time is what a framework controls.** Style, layout and paint follow
  from the changed document, and are the same work for everybody. They dominate
  most rows of "whole frame", which is why the differences there are smaller.
* **Vanilla is the floor.** It knows exactly what to change and has no
  abstractions. Differences of a few percent around it are noise.
* **The table is measured with the same warm-up as the tracker**, for the same
  reason.
* **Where super-crunch-ui beats vanilla in the grid**, batching is at least part of
  the reason. Boxes are picked at random, so some are picked several times.
  Vanilla writes to the DOM each time, super-crunch-ui and plain React once per
  frame. The more boxes change, the more this matters. Vanilla could collect its
  changes too, which should close most of the gap.
* **At 100 x 100, a fast laptop shows no difference in frame rate.** Every version
  reaches the 60 frames per second of the display, React included. What differs is
  how much of each frame is left for other work, and when a slower processor or a
  larger grid starts to drop frames.
* **"react (tuned)"** gives every box its own state, so that React does not have to
  look at the whole grid. Plain "react" keeps the grid in one state, with memoised
  boxes.

## Loading

* **The first paint of the tracker comes from prerendering**, not from wasm.
  React and Solid can do the same with a server or a build step, which these
  versions do not have. "Not prerendered" shows super-crunch-ui without it.
* **A prerendered page can be seen before it can be used.** Until the app has
  started, clicks do nothing. "Ready" is when they do.
* **Prerendering has a price on huge pages, so the grid does without it.** It
  has 90,000 boxes. Prerendered, the browser lays them out for the page as it
  arrives and again when the app takes over: the page appears sooner but reacts
  much later. "Prerendered" shows that. An app turns prerendering off with
  `prerender = false` under `[package.metadata.super-crunch-ui]` in its
  `Cargo.toml`.
* **super-crunch-ui is a larger download than Solid, and for the tracker than
  React too.** Its apps carry their own allocator, string handling and
  collections inside the wasm module, where JavaScript gets those from the
  browser. On a slow network that decides when a page is ready: Solid's tracker,
  a fifth of the size, is ready first.

These are tests on one computer, in one browser. Measure your own app.

<!-- results: generated by `npm run bench:report`, do not edit below -->

Apple M3 Pro, headless Chromium 161.0.8219.4, 2026-12-27. The best value of each row is bold.

## Issue tracker

**Script time.** Milliseconds from the event until the DOM is up to date, with 20,000 issues.

| | super-crunch-ui | solid | react |
|---|--:|--:|--:|
| search: type one letter | **1.45** | 1.84 | 1.71 |
| search: narrow to two words | **1.74** | 2.32 | 2.17 |
| search: clear | **1.13** | 1.88 | 1.81 |
| filter by status | **0.96** | 1.77 | 1.55 |
| filter by assignee | **1.04** | 1.85 | 1.64 |
| sort by title | **5.44** | 12.05 | 11.98 |
| reverse the sort | **5.87** | 12.61 | 12.53 |
| next page | **0.95** | 1.76 | 1.47 |
| open an issue | **0.33** | 0.38 | 0.61 |
| switch to another issue | **0.22** | 0.25 | 0.48 |
| close the issue | **0.18** | 0.23 | 0.47 |
| edit its title, one key | **2.14** | 5.92 | 5.95 |
| change its status | **2.11** | 5.94 | 5.86 |
| toggle one of its labels | **2.16** | 5.96 | 5.90 |
| receive 200 changes | **2.65** | 7.18 | 7.10 |
| close all matching issues | **3.29** | 7.52 | 7.48 |
| switch to the board | **1.00** | 1.94 | 1.63 |
| switch back to the list | **1.01** | 1.76 | 1.52 |
| load all data again | **6.45** | 11.11 | 10.95 |
| relative to super-crunch-ui (geometric mean) | **1.00** | 1.84 | 1.92 |

**Script, style and layout.** The same, plus the work the browser does because of it.

| | super-crunch-ui | solid | react |
|---|--:|--:|--:|
| search: type one letter | **3.40** | 3.77 | 3.63 |
| search: narrow to two words | **4.20** | 4.78 | 4.63 |
| search: clear | **5.13** | 5.73 | 5.67 |
| filter by status | **3.85** | 4.56 | 4.36 |
| filter by assignee | **4.33** | 5.14 | 4.98 |
| sort by title | **8.79** | 15.40 | 15.36 |
| reverse the sort | **9.12** | 15.96 | 15.84 |
| next page | **4.32** | 5.13 | 4.80 |
| open an issue | **1.69** | 1.78 | 2.01 |
| switch to another issue | **0.75** | 0.79 | 0.95 |
| close the issue | **0.94** | 0.98 | 1.31 |
| edit its title, one key | **2.56** | 6.26 | 6.33 |
| change its status | **2.63** | 6.36 | 6.30 |
| toggle one of its labels | **2.61** | 6.29 | 6.25 |
| receive 200 changes | **5.95** | 10.54 | 10.47 |
| close all matching issues | **6.42** | 10.84 | 10.73 |
| switch to the board | **3.27** | 4.10 | 3.85 |
| switch back to the list | **4.86** | 5.48 | 5.32 |
| load all data again | **9.81** | 14.53 | 14.41 |
| relative to super-crunch-ui (geometric mean) | **1.00** | 1.42 | 1.43 |

## Loading the issue tracker

**First contentful paint.** Milliseconds, empty cache.

| | super-crunch-ui | super-crunch-ui, not prerendered | solid | react |
|---|--:|--:|--:|--:|
| this machine, no delay | **64** | 79 | 73 | 84 |
| fast 4G, 4x slower CPU | **197** | 350 | 315 | 383 |
| slow 4G, 4x slower CPU | **284** | 834 | 548 | 824 |

**Ready.** Milliseconds until a click on "Next" turns the page.

| | super-crunch-ui | super-crunch-ui, not prerendered | solid | react |
|---|--:|--:|--:|--:|
| this machine, no delay | 70 | 57 | **54** | 64 |
| fast 4G, 4x slower CPU | 305 | 294 | **258** | 325 |
| slow 4G, 4x slower CPU | 785 | 777 | **490** | 766 |

**Transferred.** Kilobytes, compressed.

| | super-crunch-ui | super-crunch-ui, not prerendered | solid | react |
|---|--:|--:|--:|--:|
| whole page | 73 | 70 | **14** | 64 |

## Table rows

**Script time.** Milliseconds from the click until the DOM is up to date.

| | vanilla | super-crunch-ui | solid | react |
|---|--:|--:|--:|--:|
| create 1,000 rows | **1.38** | 1.81 | 1.88 | 4.59 |
| replace 1,000 rows | **3.15** | 3.60 | 4.18 | 8.22 |
| update every 10th of 1,000 | **0.09** | 0.19 | 0.20 | 0.70 |
| select row | **0.02** | 0.04 | 0.07 | 0.45 |
| swap rows | **0.04** | 0.11 | 0.26 | 4.36 |
| remove row | **0.04** | 0.08 | 0.22 | 0.80 |
| create 10,000 rows | **13.34** | 17.88 | 17.41 | 144.88 |
| append 1,000 to 10,000 | **1.39** | 2.23 | 2.69 | 7.73 |
| clear 1,000 rows | **1.81** | 2.15 | 2.12 | 3.35 |
| relative to vanilla (geometric mean) | **1.00** | 1.64 | 2.26 | 9.01 |

**Script, style and layout.** The same, plus the work the browser does because of it.

| | vanilla | super-crunch-ui | solid | react |
|---|--:|--:|--:|--:|
| create 1,000 rows | **15.44** | 15.45 | 15.52 | 18.33 |
| replace 1,000 rows | **16.72** | 17.18 | 17.68 | 21.79 |
| update every 10th of 1,000 | **2.13** | 2.19 | 2.15 | 2.67 |
| select row | **0.05** | 0.06 | 0.09 | 0.47 |
| swap rows | **2.23** | 2.32 | 2.53 | 16.98 |
| remove row | **3.79** | 3.89 | 4.05 | 4.54 |
| create 10,000 rows | 171.85 | **171.84** | 177.00 | 310.20 |
| append 1,000 to 10,000 | **35.42** | 37.94 | 36.79 | 42.80 |
| clear 1,000 rows | **1.84** | 2.19 | 2.15 | 3.40 |
| relative to vanilla (geometric mean) | **1.00** | 1.07 | 1.13 | 2.06 |

## Grid of boxes

**Update.** Milliseconds of script per frame, median.

| | vanilla | super-crunch-ui | solid | react (tuned) | react |
|---|--:|--:|--:|--:|--:|
| 100 x 100, 1% | **0.14** | 0.17 | 0.27 | 1.38 | 1.53 |
| 100 x 100, 10% | **0.47** | 0.58 | 1.21 | 2.00 | 1.97 |
| 100 x 100, 50% | 1.06 | **0.95** | 2.52 | 2.90 | 2.39 |
| 200 x 200, 10% | 1.72 | **1.55** | 4.34 | 13.50 | 8.45 |
| 200 x 200, 50% | 6.01 | **3.95** | 18.47 | 21.52 | 11.23 |
| 300 x 300, 10% | 4.64 | **3.79** | 13.07 | 23.01 | 20.31 |
| 300 x 300, 50% | 17.88 | **9.94** | 52.16 | 55.14 | 28.63 |
| 100 x 100, 10%, 4x slower CPU | **1.21** | 1.34 | 3.93 | 7.84 | 7.18 |
| 100 x 100, 50%, 4x slower CPU | 4.45 | **3.65** | 11.43 | 15.05 | 10.53 |

**Whole frame.** Milliseconds of main-thread work per frame: script, style, layout and paint. Median.

| | vanilla | super-crunch-ui | solid | react (tuned) | react |
|---|--:|--:|--:|--:|--:|
| 100 x 100, 1% | 3.95 | **3.88** | 3.97 | 4.72 | 5.00 |
| 100 x 100, 10% | **4.53** | 4.64 | 4.97 | 5.55 | 5.59 |
| 100 x 100, 50% | 6.24 | **6.02** | 7.19 | 7.59 | 7.12 |
| 200 x 200, 10% | 16.52 | **16.09** | 19.90 | 29.08 | 23.41 |
| 200 x 200, 50% | 28.08 | **25.22** | 40.58 | 42.75 | 32.09 |
| 300 x 300, 10% | 45.27 | **42.60** | 52.97 | 62.09 | 59.66 |
| 300 x 300, 50% | 71.39 | **59.99** | 104.33 | 104.75 | 78.97 |
| 100 x 100, 10%, 4x slower CPU | **14.24** | 14.28 | 17.31 | 22.10 | 21.02 |
| 100 x 100, 50%, 4x slower CPU | 25.67 | **23.72** | 32.39 | 36.49 | 31.59 |

**Frames per second.** The display allows 60.

| | vanilla | super-crunch-ui | solid | react (tuned) | react |
|---|--:|--:|--:|--:|--:|
| 100 x 100, 1% | 60 | 60 | 60 | 60 | 60 |
| 100 x 100, 10% | 60 | 60 | 60 | 60 | 60 |
| 100 x 100, 50% | 60 | 60 | 60 | 60 | 60 |
| 200 x 200, 10% | 54 | **60** | 40 | 34 | 40 |
| 200 x 200, 50% | 35 | **39** | 25 | 24 | 31 |
| 300 x 300, 10% | 22 | **23** | 18 | 15 | 17 |
| 300 x 300, 50% | 14 | **16** | 9 | 9 | 12 |
| 100 x 100, 10%, 4x slower CPU | **60** | 59 | 55 | 44 | 46 |
| 100 x 100, 50%, 4x slower CPU | 38 | **41** | 31 | 27 | 32 |

## Loading the grid

**First contentful paint.** Milliseconds, empty cache, 300 x 300 boxes.

| | vanilla | super-crunch-ui | super-crunch-ui, prerendered | solid | react |
|---|--:|--:|--:|--:|--:|
| this machine, no delay | 303 | 279 | **248** | 331 | 349 |
| fast 4G, 4x slower CPU | 1171 | 1081 | **317** | 1257 | 1348 |
| slow 4G, 4x slower CPU | 1353 | 1439 | **400** | 1452 | 1775 |

**Ready.** Milliseconds until the boxes change.

| | vanilla | super-crunch-ui | super-crunch-ui, prerendered | solid | react |
|---|--:|--:|--:|--:|--:|
| this machine, no delay | 225 | **84** | 447 | 257 | 268 |
| fast 4G, 4x slower CPU | 911 | **368** | 2662 | 1011 | 1116 |
| slow 4G, 4x slower CPU | 1098 | **712** | 2753 | 1211 | 1540 |

**Transferred.** Kilobytes, compressed.

| | vanilla | super-crunch-ui | super-crunch-ui, prerendered | solid | react |
|---|--:|--:|--:|--:|--:|
| whole page | **2** | 36 | 56 | 6 | 60 |

## Browser API calls

**One call.** Nanoseconds.

| | from JS | from wasm | queued in wasm |
|---|--:|--:|--:|
| Math.abs(x), with a result | **5** | 73 |  |
| context.moveTo(x, y), without | **5** | 94 | 54 |
