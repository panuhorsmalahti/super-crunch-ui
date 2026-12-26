//! A wall of boxes that keep switching between red and green, one DOM element
//! each. The controls set how many boxes there are and how many change per frame.

use super_crunch_ui::*;

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
}

/// Frame statistics, refreshed four times a second.
#[derive(Clone, Copy, PartialEq, Default)]
struct Stats {
    fps: f64,
    /// Milliseconds from the start of a frame until the DOM is up to date.
    work: f64,
    worst: f64,
}

#[derive(Default)]
struct Meter {
    since: f64,
    frames: u32,
    work: f64,
    last: f64,
    worst: f64,
}

impl Meter {
    fn frame(&mut self, start: f64, work: f64) -> Option<Stats> {
        if self.last > 0.0 {
            self.worst = self.worst.max(start - self.last);
        } else {
            self.since = start;
        }
        self.last = start;
        self.frames += 1;
        self.work += work;
        let elapsed = start - self.since;
        (elapsed >= 250.0).then(|| {
            let stats = Stats {
                fps: (self.frames - 1) as f64 * 1000.0 / elapsed,
                work: self.work / self.frames as f64,
                worst: self.worst,
            };
            *self = Meter { since: start, last: start, frames: 1, ..Meter::default() };
            stats
        })
    }
}

fn cells(size: usize, rng: &mut Rng) -> Vec<Signal<bool>> {
    (0..size * size).map(|_| signal(rng.next() & 1 == 0)).collect()
}

fn app() -> View {
    let size = signal(300usize);
    let percent = signal(10u32);
    let running = signal(true);
    let stats = signal(Stats::default());
    let rng = signal(Rng(0x2545_F491));
    // The boxes on screen now. Not read by the view, so plain storage would do.
    let live = signal(Vec::<Signal<bool>>::new());
    let meter = signal(Meter::default());

    // One box is one signal: flipping it touches exactly one element.
    let boxes = move || {
        let size = size.get();
        let cells = untrack(|| rng.update(|r| cells(size, r)));
        let views: Vec<View> = cells.iter().map(|&on| view! { <i class:on={on}/> }).collect();
        untrack(|| live.update(|l| *l = cells));
        views
    };

    let step = move || {
        let start = now();
        live.with(|cells| {
            rng.update(|rng| {
                for _ in 0..cells.len() * percent.peek() as usize / 100 {
                    cells[rng.next() as usize % cells.len()].update(|on| *on = !*on);
                }
            });
        });
        // Once the DOM is updated, so that all of the framework's work counts.
        after_update(move || {
            let work = now() - start;
            let report = meter.update(|m| m.frame(start, work));
            if let Some(report) = report {
                stats.set(report);
            }
        });
    };

    effect(move || {
        if running.get() {
            untrack(|| meter.update(|m| *m = Meter::default()));
            frames(step);
        }
    });

    view! {
        <header>
            <h1>"super-crunch-ui"</h1>
            <output id="fps">{move || format!("{:.0}", stats.get().fps)}</output><span>"fps"</span>
            <span>{move || { let s = stats.get(); format!("update {:.2} ms, worst frame {:.1} ms", s.work, s.worst) }}</span>
            <label>"Changing per frame "
                <input id="percent" type="range" min="1" max="100" value={move || percent.get()}
                    on:input={move |e| percent.set(e.value().parse().unwrap_or(10))}/>
                {percent} "%"
            </label>
            <label>"Grid "
                <select id="size" value={move || size.get()} on:change={move |e| size.set(e.value().parse().unwrap_or(300))}>
                    <option value="50">"50 x 50"</option>
                    <option value="100">"100 x 100"</option>
                    <option value="150">"150 x 150"</option>
                    <option value="200">"200 x 200"</option>
                    <option value="300">"300 x 300"</option>
                </select>
            </label>
            <button id="toggle" on:click={move |_| running.set(!running.peek())}>{move || if running.get() { "Pause" } else { "Run" }}</button>
        </header>
        <main id="grid" style:--size={size}>{boxes}</main>
    }
}

app!(app);
