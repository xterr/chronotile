//! Tauri events emitted to the webview.

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Runtime};
use tokio::sync::mpsc;

use crate::sync::Signals;

pub const DATA_CHANGED: &str = "chronotile://data-changed";
pub const SERVICES_CHANGED: &str = "chronotile://services-changed";
pub const LIVE_CHANGED: &str = "chronotile://live-changed";
/// Not debounced: a session started or stopped waiting on the user.
pub const ATTENTION_CHANGED: &str = "chronotile://attention-changed";
const DATA_DEBOUNCE: Duration = Duration::from_secs(1);
const LIVE_DEBOUNCE: Duration = Duration::from_secs(2);

pub struct TauriSignals<R: Runtime> {
    app: AppHandle<R>,
    data: mpsc::UnboundedSender<()>,
    live: mpsc::UnboundedSender<()>,
}

/// Emits `event` at most once per `delay`, after the first change of a burst.
fn debounced<R: Runtime>(
    app: AppHandle<R>,
    event: &'static str,
    delay: Duration,
) -> mpsc::UnboundedSender<()> {
    let (sender, mut changes) = mpsc::unbounded_channel::<()>();
    tauri::async_runtime::spawn(async move {
        while changes.recv().await.is_some() {
            tokio::time::sleep(delay).await;
            while changes.try_recv().is_ok() {}
            if let Err(err) = app.emit(event, ()) {
                log::warn!("could not emit {event}: {err}");
            }
        }
    });
    sender
}

impl<R: Runtime> TauriSignals<R> {
    /// `data-changed` is emitted at most once per second and `live-changed`
    /// at most once every two seconds.
    pub fn new(app: AppHandle<R>) -> Arc<Self> {
        let data = debounced(app.clone(), DATA_CHANGED, DATA_DEBOUNCE);
        let live = debounced(app.clone(), LIVE_CHANGED, LIVE_DEBOUNCE);
        Arc::new(Self { app, data, live })
    }
}

impl<R: Runtime> Signals for TauriSignals<R> {
    fn data_changed(&self) {
        // Only fails once the debounce task is gone, i.e. at shutdown.
        let _ = self.data.send(());
    }

    fn services_changed(&self) {
        if let Err(err) = self.app.emit(SERVICES_CHANGED, ()) {
            log::warn!("could not emit {SERVICES_CHANGED}: {err}");
        }
    }

    fn live_changed(&self) {
        let _ = self.live.send(());
    }

    fn attention_changed(&self) {
        if let Err(err) = self.app.emit(ATTENTION_CHANGED, ()) {
            log::warn!("could not emit {ATTENTION_CHANGED}: {err}");
        }
    }
}
