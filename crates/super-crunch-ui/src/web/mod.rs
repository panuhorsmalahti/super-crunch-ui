//! Hand-written wrappers for the browser APIs that most apps need.
//!
//! Everything else is in the generated `super-crunch-ui-api` crate, or reachable by
//! name through [`crate::js`]. During prerendering none of these exist; calls
//! fail with an error whose `is_unavailable()` is true, and signals keep their
//! defaults.

mod files;
mod http;
mod page;
mod resource;
mod router;
mod socket;
mod storage;
mod worker;

pub use files::{File, ObjectUrl, download, dropped_files, selected_files};
pub use http::{Body, Request, Response, fetch};
pub use page::{
    clipboard_read, clipboard_write, element_size, in_viewport, media_query, page_visible, set_title, viewport_size,
};
pub use resource::{Resource, resource};
pub use router::{Params, Router, matches};
pub use socket::{Socket, SocketEvent};
pub use storage::{Storage, stored};
pub use worker::{
    SharedBytes, Worker, WorkerScope, WorkerUrls, register_service_worker, run_in_worker,
};
pub(crate) use worker::start as start_worker;
