//! Tauri events emitted to the webview.

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Runtime};
use tokio::sync::mpsc;

use crate::sync::Signals;

pub const DATA_CHANGED: &str = "chronotile://data-changed";
pub const SERVICES_CHANGED: &str = "chronotile://services-changed";
const DATA_DEBOUNCE: Duration = Duration::from_secs(1);

pub struct TauriSignals<R: Runtime> {
    app: AppHandle<R>,
    data: mpsc::UnboundedSender<()>,
}

impl<R: Runtime> TauriSignals<R> {
    /// `data-changed` is emitted at most once per second, after the first
    /// change of a burst.
    pub fn new(app: AppHandle<R>) -> Arc<Self> {
        let (data, mut changes) = mpsc::unbounded_channel::<()>();
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            while changes.recv().await.is_some() {
                tokio::time::sleep(DATA_DEBOUNCE).await;
                while changes.try_recv().is_ok() {}
                if let Err(err) = handle.emit(DATA_CHANGED, ()) {
                    log::warn!("could not emit {DATA_CHANGED}: {err}");
                }
            }
        });
        Arc::new(Self { app, data })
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
}
