// SPDX-License-Identifier: GPL-3.0-only
//! The bridge between GTK's main loop and the Tokio runtime for the network (HTTP and Crafty's
//! WebSocket). GTK widgets live on the main thread; work goes to Tokio with [`run`], and the main
//! loop awaits the result.

use std::future::Future;
use std::sync::OnceLock;

use tokio::runtime::Runtime;

static RT: OnceLock<Runtime> = OnceLock::new();

pub fn rt() -> &'static Runtime {
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("craftyctrl-rt")
            .enable_all()
            .build()
            .expect("could not start the Tokio runtime")
    })
}

/// Runs `fut` on Tokio and returns its output to whoever awaits this (usually the GTK main loop).
pub async fn run<F, T>(fut: F) -> T
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let r = rt().spawn(fut).await;
    not_mid_tap().await;
    match r {
        Ok(v) => v,
        Err(e) => std::panic::resume_unwind(e.into_panic()),
    }
}

static TOUCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Notes whether a finger (or mouse button) is down in `win`, for [`run`].
pub fn watch_touch(win: &impl gtk::prelude::IsA<gtk::Widget>) {
    use gtk::prelude::*;
    let c = gtk::EventControllerLegacy::new();
    c.set_propagation_phase(gtk::PropagationPhase::Capture);
    c.connect_event(|_, e| {
        match e.event_type() {
            gtk::gdk::EventType::TouchBegin | gtk::gdk::EventType::ButtonPress => TOUCHED.store(true, std::sync::atomic::Ordering::Relaxed),
            gtk::gdk::EventType::TouchEnd | gtk::gdk::EventType::TouchCancel | gtk::gdk::EventType::ButtonRelease => TOUCHED.store(false, std::sync::atomic::Ordering::Relaxed),
            _ => {}
        }
        gtk::glib::Propagation::Proceed
    });
    win.add_controller(c);
}

/// An answer that comes in during a tap waits for the finger to lift (at most 0.6 s): the screens build
/// their rows anew with it, and a row that goes away under the finger never gets its tap.
async fn not_mid_tap() {
    for _ in 0..12 {
        if !TOUCHED.load(std::sync::atomic::Ordering::Relaxed) || !gtk::glib::MainContext::default().is_owner() {
            return;
        }
        gtk::glib::timeout_future(std::time::Duration::from_millis(50)).await;
    }
}

/// Spawns a future on the GTK main loop (for code that touches widgets).
pub fn spawn_local<F: Future<Output = ()> + 'static>(fut: F) {
    gtk::glib::MainContext::default().spawn_local(fut);
}

/// Aborts the Tokio task it owns when dropped.
pub struct TaskGuard(Option<tokio::task::JoinHandle<()>>);

impl TaskGuard {
    pub fn from_handle(h: tokio::task::JoinHandle<()>) -> Self {
        Self(Some(h))
    }
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        if let Some(h) = self.0.take() {
            h.abort();
        }
    }
}

/// Like join_all, but at most 8 requests at a time (in order): a panel with hundreds of servers
/// must not open hundreds of connections at once (that ran out of file descriptors).
pub async fn join_limited<F: std::future::Future>(futs: Vec<F>) -> Vec<F::Output> {
    use futures_util::stream::StreamExt;
    futures_util::stream::iter(futs).buffered(8).collect().await
}
