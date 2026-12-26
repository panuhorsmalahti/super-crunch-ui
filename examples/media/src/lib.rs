//! Graphics, sound and video from wasm, through the generated bindings.

mod gl;
mod gpu;

use std::cell::Cell;
use std::rc::Rc;
use super_crunch_ui::js::{self, JsError, queued};
use super_crunch_ui::*;
use super_crunch_ui_api::{
    AudioContext, CanvasRenderingContext2D, HTMLCanvasElement, HTMLVideoElement, Interface, OscillatorNode,
};

/// Bouncing particles; plain data, shared by all renderers.
#[derive(Clone)]
pub struct Particles {
    /// x, y, dx, dy; positions are between 0 and 1.
    pub all: Vec<[f32; 4]>,
}

impl Particles {
    fn new(count: usize) -> Self {
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        };
        let all = (0..count).map(|_| [next(), next(), (next() - 0.5) * 0.01, (next() - 0.5) * 0.01]).collect();
        Particles { all }
    }

    fn step(&mut self) {
        for [x, y, dx, dy] in &mut self.all {
            *x += *dx;
            *y += *dy;
            if !(0.0..=1.0).contains(x) {
                *dx = -*dx;
            }
            if !(0.0..=1.0).contains(y) {
                *dy = -*dy;
            }
        }
    }
}

pub fn canvas(element: NodeRef) -> Result<HTMLCanvasElement, JsError> {
    element.element().map(HTMLCanvasElement::wrap)
}

fn context_2d(element: NodeRef) -> Result<CanvasRenderingContext2D, JsError> {
    canvas(element)?.get_context("2d", None)?.object().map(CanvasRenderingContext2D::wrap)
}

fn draw(context: &CanvasRenderingContext2D, particles: &Particles) -> Result<(), JsError> {
    context.set_fill_style(&"#0d1117")?;
    context.fill_rect(0.0, 0.0, 640.0, 400.0)?;
    context.set_fill_style(&"#4cc38a")?;
    for [x, y, ..] in &particles.all {
        context.fill_rect(*x as f64 * 640.0, *y as f64 * 400.0, 3.0, 3.0)?;
    }
    Ok(())
}

fn canvas_2d() -> View {
    let element = node_ref();
    let batched = signal(true);
    let status = signal(String::new());
    let particles = signal(Particles::new(2000));
    after_update(move || match context_2d(element) {
        Err(error) => status.set(error.to_string()),
        Ok(context) => {
            // Milliseconds spent, and the number of frames.
            let spent = Rc::new(Cell::new((0.0, 0)));
            frames(move || {
                let start = now();
                particles.update(Particles::step);
                let result = particles.with(|p| {
                    if batched.peek() { queued(|| draw(&context, p)) } else { draw(&context, p) }
                });
                if let Err(error) = result {
                    status.set(error.to_string());
                }
                // Queued calls run together with the DOM changes, before this.
                let spent = spent.clone();
                after_update(move || {
                    let (total, count) = spent.get();
                    let (total, count) = (total + now() - start, count + 1);
                    if count == 60 {
                        status.set(format!("{:.2} ms per frame", total / 60.0));
                    }
                    spent.set(if count == 60 { (0.0, 0) } else { (total, count) });
                });
            });
        }
    });
    view! {
        <section>
            <h2>"Canvas 2D"</h2>
            <canvas id="canvas-2d" ref={element} width="640" height="400"/>
            <p><label><input type="checkbox" bind:checked={batched}/>" Batch the calls"</label></p>
            <output>{status}</output>
        </section>
    }
}

fn audio() -> View {
    let playing = signal(None::<(AudioContext, OscillatorNode)>);
    let status = signal(String::from("silent"));
    let pitch = signal(String::from("440"));
    let start = move || -> Result<(), JsError> {
        let context = AudioContext::new(None)?;
        let tone = context.create_oscillator()?;
        let volume = context.create_gain()?;
        volume.gain()?.set_value(0.1)?;
        tone.frequency()?.set_value(pitch.peek().parse().unwrap_or(440.0))?;
        tone.connect(&volume, None, None)?;
        volume.connect(&*context.destination()?, None, None)?;
        tone.start(None)?;
        status.set(format!("playing at {} Hz sample rate", context.sample_rate()?));
        playing.update(|p| *p = Some((context, tone)));
        Ok(())
    };
    let stop = move || {
        if let Some((context, tone)) = playing.update(Option::take) {
            let _ = tone.stop(None);
            let _ = context.close();
            status.set("silent".into());
        }
    };
    effect(move || {
        let hertz: f32 = pitch.get().parse().unwrap_or(440.0);
        playing.with(|p| {
            if let Some((_, tone)) = p {
                let _ = tone.frequency().and_then(|f| f.set_value(hertz));
            }
        });
    });
    on_cleanup(stop);
    view! {
        <section>
            <h2>"Web Audio"</h2>
            <p>
                <button id="tone" on:click={move |_| {
                    if playing.with(Option::is_some) {
                        stop();
                    } else if let Err(error) = start() {
                        status.set(error.to_string());
                    }
                }}>{move || if playing.with(Option::is_some) { "Stop" } else { "Play a tone" }}</button>
                " " <input type="range" min="110" max="880" bind:value={pitch}/>
            </p>
            <output id="audio-status">{status}</output>
        </section>
    }
}

/// Films the 2D canvas and plays it back in a `<video>`.
fn video() -> View {
    let element = node_ref();
    let status = signal(String::from("stopped"));
    let play = move || {
        spawn(async move {
            let run = async {
                let document = js::global().get("document")?.object()?;
                let source: js::JsObject = document.call_as("querySelector", ("#canvas-2d",))?;
                let stream = HTMLCanvasElement::wrap(source).capture_stream(None)?;
                let video = HTMLVideoElement::wrap(element.element()?);
                video.set_src_object(&stream)?;
                video.play()?.await?;
                Ok::<_, JsError>(format!("playing {} x {}", video.video_width()?, video.video_height()?))
            };
            status.set(run.await.unwrap_or_else(|e| e.to_string()));
        });
    };
    view! {
        <section>
            <h2>"Video"</h2>
            <video id="video" ref={element} muted playsinline/>
            <p><button id="film" on:click={move |_| play()}>"Film the first canvas"</button></p>
            <output id="video-status">{status}</output>
        </section>
    }
}

/// How much a call into JS costs, and what batching saves.
fn cost() -> View {
    let element = node_ref();
    let report = signal(String::new());
    let measure = move || {
        let Ok(context) = context_2d(element) else { return };
        const CALLS: usize = 100_000;
        let math = js::global().get("Math").and_then(|m| m.object()).unwrap();
        let time = |f: &dyn Fn()| {
            f(); // warm up
            let start = now();
            f();
            now() - start
        };
        let read = time(&|| (0..CALLS).for_each(|_| drop(math.call("abs", (1.5,)))));
        let direct = time(&|| (0..CALLS).for_each(|i| drop(context.move_to(i as f64, 1.0))));
        let start = now();
        queued(|| (0..CALLS).for_each(|i| drop(context.move_to(i as f64, 1.0))));
        after_update(move || {
            let batched = now() - start;
            let each = |ms: f64| ms * 1e6 / CALLS as f64;
            report.set(format!(
                "a call with a result: {:.0} ns, without: {:.0} ns, batched: {:.0} ns",
                each(read), each(direct), each(batched)
            ));
        });
    };
    view! {
        <section>
            <h2>"What a call costs"</h2>
            <canvas ref={element} width="10" height="10" hidden/>
            <p><button id="measure" on:click={move |_| measure()}>"Measure"</button></p>
            <output id="cost">{report}</output>
        </section>
    }
}

fn app() -> View {
    view! {
        <h1>"Graphics, sound and video"</h1>
        <main>{canvas_2d()} {gl::view()} {gpu::view()} {video()} {audio()} {cost()}</main>
    }
}

app!(app);
