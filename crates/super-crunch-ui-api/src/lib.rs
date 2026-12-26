//! Typed bindings for the browser APIs, generated from the WebIDL in the web
//! standards. Every specification is a Cargo feature: enable `webaudio` for the
//! Web Audio API, `webgpu` for WebGPU, and so on.
//!
//! ```no_run
//! # #[cfg(feature = "webaudio")]
//! # fn demo() -> Result<(), super_crunch_ui::js::JsError> {
//! use super_crunch_ui_api::*;
//!
//! let context = AudioContext::new(None)?;
//! let tone = context.create_oscillator()?;
//! tone.frequency()?.set_value(440.0)?;
//! tone.connect(&*context.destination()?, None, None)?;
//! tone.start(None)?;
//! # Ok(()) }
//! ```
//!
//! * Classes deref to their parent class, and finally to `JsObject`, which
//!   offers `on("event", ..)` and access by name.
//! * Optional arguments are `Option`s. Where a standard accepts several types,
//!   pass a reference to any [`ToJs`](js::ToJs).
//! * Dictionaries are builders: `GainOptions::new().gain(0.5)`.
//! * Setters, and methods that return nothing, can be batched with
//!   [`js::queued`].
//! * Whatever changes the DOM is left out: that is what `view!` is for. The full
//!   list of omissions, with reasons, is in `docs/BROWSER_APIS.md`.

#[macro_use]
mod support;
#[rustfmt::skip]
#[allow(clippy::all, non_upper_case_globals, non_camel_case_types, unused_imports)]
mod generated;

pub use generated::*;
pub use support::{Fallible, Interface};
pub use super_crunch_ui::js;
