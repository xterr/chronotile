//! Service registry: auto-discovered and manual services plus their live status.

pub mod discovery;
pub mod store;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Serialize;

use crate::api::client::{base_url, ApiError, Target};
use crate::error::{AppError, AppResult};
use discovery::Roots;
use store::ManualEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceStatus {
    Online,
    #[default]
    Offline,
    Unauthorized,
    Incompatible,
}

impl ServiceStatus {
    pub const fn from_error(err: &ApiError) -> Self {
        match err {
            ApiError::Unauthorized => Self::Unauthorized,
            ApiError::Incompatible(_) => Self::Incompatible,
            ApiError::Offline
            | ApiError::Registration(_)
            | ApiError::NotFound
            | ApiError::Status(_)
            | ApiError::Http(_) => Self::Offline,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Local,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

/// Mutable, in-memory state of one service.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Runtime {
    pub status: ServiceStatus,
    pub version: Option<String>,
    pub syncing: bool,
    pub progress: Option<Progress>,
}

/// A configured service. Deliberately not `Debug`: `target` may hold a password.
#[derive(Clone)]
pub struct ServiceDef {
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub auto: bool,
    /// Registration path or URL; never the password.
    pub location: String,
    pub target: Target,
}

/// The `Service` object of the command contract.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Service {
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub auto: bool,
    pub location: String,
    pub status: ServiceStatus,
    pub version: Option<String>,
    pub syncing: bool,
    pub progress: Option<Progress>,
    pub last_synced: Option<i64>,
    pub sessions: i64,
}

impl Service {
    pub fn new(
        def: &ServiceDef,
        runtime: Runtime,
        last_synced: Option<i64>,
        sessions: i64,
    ) -> Self {
        Self {
            key: def.key.clone(),
            name: def.name.clone(),
            kind: def.kind,
            auto: def.auto,
            location: def.location.clone(),
            status: runtime.status,
            version: runtime.version,
            syncing: runtime.syncing,
            progress: runtime.progress,
            last_synced,
            sessions,
        }
    }
}

fn file_def(path: PathBuf, name: String, auto: bool) -> ServiceDef {
    ServiceDef {
        key: store::file_key(&path),
        name,
        kind: Kind::Local,
        auto,
        location: path.display().to_string(),
        target: Target::File(path),
    }
}

fn remote_def(url: &str, password: &str) -> ServiceDef {
    let name = base_url(url)
        .ok()
        .and_then(|parsed| {
            let host = parsed.host_str()?.to_string();
            Some(match parsed.port_or_known_default() {
                Some(port) => format!("{host}:{port}"),
                None => host,
            })
        })
        .unwrap_or_else(|| url.to_string());
    ServiceDef {
        key: format!("remote:{url}"),
        name,
        kind: Kind::Remote,
        auto: false,
        location: url.to_string(),
        target: Target::Remote {
            url: url.to_string(),
            password: password.to_string(),
        },
    }
}

pub struct Registry {
    roots: Option<Roots>,
    config_dir: PathBuf,
    runtime: Mutex<HashMap<String, Runtime>>,
    /// Serialises read-modify-write cycles of `services.json`.
    store_lock: Mutex<()>,
}

impl Registry {
    pub fn new(roots: Option<Roots>, config_dir: PathBuf) -> Self {
        Self {
            roots,
            config_dir,
            runtime: Mutex::new(HashMap::new()),
            store_lock: Mutex::new(()),
        }
    }

    /// Discovered services (whose registration file exists, or that already
    /// have cached data, so a stopped service shows as offline) followed by
    /// the manual entries. Keys are unique.
    pub fn definitions(&self, cached_keys: &HashSet<String>) -> Vec<ServiceDef> {
        let mut defs: Vec<ServiceDef> = Vec::new();
        if let Some(roots) = &self.roots {
            for candidate in roots.candidates() {
                let key = store::file_key(&candidate.path);
                if candidate.path.is_file() || cached_keys.contains(&key) {
                    defs.push(file_def(candidate.path, candidate.name, true));
                }
            }
        }
        for entry in store::load(&self.config_dir) {
            if defs.iter().any(|def| def.key == entry.key()) {
                continue;
            }
            defs.push(match entry {
                ManualEntry::File { path } => {
                    let name = self.file_name(&path);
                    file_def(path, name, false)
                }
                ManualEntry::Remote { url, password } => remote_def(&url, &password),
            });
        }
        defs
    }

    fn file_name(&self, path: &Path) -> String {
        match &self.roots {
            Some(roots) => roots.display_name(path),
            None => path.display().to_string(),
        }
    }

    pub fn runtime(&self, key: &str) -> Runtime {
        let map = self.runtime.lock().unwrap_or_else(PoisonError::into_inner);
        map.get(key).cloned().unwrap_or_default()
    }

    /// Applies `change` and reports whether anything visible changed.
    pub fn update<F: FnOnce(&mut Runtime)>(&self, key: &str, change: F) -> bool {
        let mut map = self.runtime.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = map.entry(key.to_string()).or_default();
        let before = entry.clone();
        change(entry);
        *entry != before
    }

    pub fn forget(&self, key: &str) {
        let mut map = self.runtime.lock().unwrap_or_else(PoisonError::into_inner);
        map.remove(key);
    }

    /// Persists a manual entry and returns its definition. Adding a service
    /// that is already known returns the existing definition.
    pub fn add_manual(
        &self,
        entry: ManualEntry,
        cached_keys: &HashSet<String>,
    ) -> AppResult<ServiceDef> {
        let key = entry.key();
        if let Some(def) = self
            .definitions(cached_keys)
            .into_iter()
            .find(|def| def.key == key)
        {
            return Ok(def);
        }
        let _guard = self
            .store_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut entries = store::load(&self.config_dir);
        entries.push(entry);
        store::save(&self.config_dir, &entries)?;
        drop(_guard);
        self.definitions(cached_keys)
            .into_iter()
            .find(|def| def.key == key)
            .ok_or(AppError::UnknownService(key))
    }

    /// Removes a manual entry. Auto-discovered services cannot be removed.
    pub fn remove_manual(&self, key: &str) -> AppResult<()> {
        let _guard = self
            .store_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut entries = store::load(&self.config_dir);
        let before = entries.len();
        entries.retain(|entry| entry.key() != key);
        if entries.len() == before {
            return Err(AppError::Invalid(format!(
                "{key} is not a manually added service"
            )));
        }
        store::save(&self.config_dir, &entries)?;
        Ok(())
    }
}
