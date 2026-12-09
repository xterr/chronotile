//! Service-level operations behind the commands: add, remove, rebuild,
//! status listing and API clients.

use std::sync::{Arc, PoisonError};

use super::Engine;
use crate::api::client::ApiClient;
use crate::cache::{self, write};
use crate::error::{blocking, AppError, AppResult};
use crate::service::store::ManualEntry;
use crate::service::{Service, ServiceDef};

impl Engine {
    /// Deletes every cached row of a service (no-op when it has none). With
    /// `keep_live`, its id and live-recorded attention counts stay.
    async fn delete_rows(&self, key: &str, keep_live: bool) -> AppResult<()> {
        let cache = self.cache.clone();
        let owned = key.to_string();
        blocking(move || {
            let mut conn = cache.connect()?;
            if let Some(id) = cache::find_service_id(&conn, &owned)? {
                if keep_live {
                    write::clear_service(&mut conn, id)?;
                } else {
                    write::delete_service(&mut conn, id)?;
                }
            }
            Ok(())
        })
        .await
    }

    /// Drops every cached row of a service and syncs it from scratch.
    pub async fn rebuild(self: &Arc<Self>, key: &str) -> AppResult<()> {
        let worker = self.worker(key)?;
        let _guard = worker.lock.lock().await;
        self.delete_rows(key, true).await?;
        self.signals.data_changed();
        self.sync_locked(&worker, true).await
    }

    pub async fn add(self: &Arc<Self>, entry: ManualEntry) -> AppResult<Service> {
        let def = self
            .registry
            .add_manual(entry, &self.cached_keys().await?)?;
        self.ensure_workers().await?;
        // Report a real status right away instead of the initial "offline".
        self.check_health(&def).await;
        self.spawn_sync(&def.key, true);
        let services = self.services().await?;
        services
            .into_iter()
            .find(|service| service.key == def.key)
            .ok_or(AppError::UnknownService(def.key))
    }

    /// Removes a manual service and every cached row of it.
    pub async fn remove(self: &Arc<Self>, key: &str) -> AppResult<()> {
        self.registry.remove_manual(key)?;
        let worker = {
            let mut map = self.workers.lock().unwrap_or_else(PoisonError::into_inner);
            map.remove(key)
        };
        if let Some(worker) = &worker {
            worker.stop();
        }
        // Wait for an in-flight sync to notice the cancellation.
        let _guard = match &worker {
            Some(worker) => Some(worker.lock.lock().await),
            None => None,
        };
        self.delete_rows(key, false).await?;
        self.registry.forget(key);
        self.signals.services_changed();
        self.signals.data_changed();
        Ok(())
    }

    /// Every configured service with its status and cache summary.
    pub async fn services(self: &Arc<Self>) -> AppResult<Vec<Service>> {
        let defs = self.ensure_workers().await?;
        let cache = self.cache.clone();
        let summaries = blocking(move || Ok(cache::service_summaries(&cache.connect()?)?)).await?;
        Ok(defs
            .iter()
            .map(|def| {
                let (sessions, last_synced) = summaries.get(&def.key).copied().unwrap_or((0, None));
                Service::new(def, self.registry.runtime(&def.key), last_synced, sessions)
            })
            .collect())
    }

    /// Definitions and connected clients of the given keys (unknown keys are skipped).
    pub async fn clients(
        self: &Arc<Self>,
        keys: &[String],
    ) -> AppResult<Vec<(ServiceDef, ApiClient)>> {
        let defs = self.ensure_workers().await?;
        Ok(defs
            .into_iter()
            .filter(|def| keys.contains(&def.key))
            .filter_map(|def| {
                let client = ApiClient::connect(&self.http, &def.target).ok()?;
                Some((def, client))
            })
            .collect())
    }

    pub async fn client(self: &Arc<Self>, key: &str) -> AppResult<ApiClient> {
        let defs = self.ensure_workers().await?;
        let def = defs
            .iter()
            .find(|def| def.key == key)
            .ok_or_else(|| AppError::UnknownService(key.to_string()))?;
        Ok(ApiClient::connect(&self.http, &def.target)?)
    }
}
