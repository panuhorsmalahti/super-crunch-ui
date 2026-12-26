//! Browser services outside the DOM. Outside wasm these are inert.

use crate::runtime::{self, Kind, State, rt};
use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Poll, Waker};

#[cfg(target_arch = "wasm32")]
mod js {
    #[link(wasm_import_module = "ww")]
    unsafe extern "C" {
        pub fn timer_start(id: u32, kind: u32, ms: f64);
        pub fn timer_stop(id: u32);
        pub fn now() -> f64;
        pub fn log(ptr: *const u8, len: usize, error: u32);
    }
}

const TIMEOUT: u32 = 0;
const INTERVAL: u32 = 1;
const FRAME: u32 = 2;
const FRAMES: u32 = 3;

fn start_timer(kind: u32, ms: f64, f: Box<dyn FnMut()>) -> Timer {
    let (id, version) = rt(|r| r.create(Kind::Timer(Some(f), matches!(kind, INTERVAL | FRAMES)), State::Clean));
    #[cfg(target_arch = "wasm32")]
    // SAFETY: a call with plain values.
    unsafe {
        js::timer_start(id, kind, ms)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let _ = ms;
    Timer { id, version }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn stop_timer(id: u32) {
    // SAFETY: a call with plain values. Unknown ids are ignored.
    unsafe { js::timer_stop(id) };
}

/// A running timer. It also stops when the component that started it goes away.
#[derive(Clone, Copy)]
pub struct Timer {
    id: u32,
    version: u32,
}

impl Timer {
    pub fn cancel(self) {
        runtime::dispose(self.id, self.version);
    }
}

fn once(f: impl FnOnce() + 'static) -> Box<dyn FnMut()> {
    let mut f = Some(f);
    Box::new(move || {
        if let Some(f) = f.take() {
            f()
        }
    })
}

pub fn set_timeout(ms: f64, f: impl FnOnce() + 'static) -> Timer {
    start_timer(TIMEOUT, ms, once(f))
}

pub fn set_interval(ms: f64, f: impl FnMut() + 'static) -> Timer {
    start_timer(INTERVAL, ms, Box::new(f))
}

/// Run `f` right before the next paint.
pub fn request_frame(f: impl FnOnce() + 'static) -> Timer {
    start_timer(FRAME, 0.0, once(f))
}

/// Run `f` before every paint, until cancelled.
pub fn frames(f: impl FnMut() + 'static) -> Timer {
    start_timer(FRAMES, 0.0, Box::new(f))
}

/// Wait, in a [`spawn`](crate::spawn)ed task.
pub async fn sleep(ms: f64) {
    wait_for(|wake| set_timeout(ms, wake)).await
}

/// Wait until right before the next paint.
pub async fn next_frame() {
    wait_for(request_frame).await
}

/// A future that is ready once `start`'s callback has run.
async fn wait_for(start: impl FnOnce(Box<dyn FnOnce()>) -> Timer) {
    struct Stop(Timer);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.cancel();
        }
    }
    let state = Rc::new(RefCell::new((false, None::<Waker>)));
    let shared = state.clone();
    let _stop = Stop(start(Box::new(move || {
        let waker = {
            let mut state = shared.borrow_mut();
            state.0 = true;
            state.1.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    })));
    std::future::poll_fn(|cx| {
        let mut state = state.borrow_mut();
        if state.0 {
            return Poll::Ready(());
        }
        state.1 = Some(cx.waker().clone());
        Poll::Pending
    })
    .await
}

/// `performance.now()`.
pub fn now() -> f64 {
    #[cfg(target_arch = "wasm32")]
    // SAFETY: no arguments.
    return unsafe { js::now() };
    #[cfg(not(target_arch = "wasm32"))]
    0.0
}

pub fn log(message: &str) {
    write_log(message, false);
}

pub(crate) fn write_log(message: &str, error: bool) {
    #[cfg(target_arch = "wasm32")]
    // SAFETY: the pointer and length describe a live string.
    unsafe {
        js::log(message.as_ptr(), message.len(), error as u32)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (message, error);
}
