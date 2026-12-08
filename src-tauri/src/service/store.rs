//! `services.json`: manually added services. Holds remote passwords, so it
//! is written with mode 0600 on unix and never returned to the webview.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "services.json";

/// Deliberately not `Debug`: a remote entry holds a password.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ManualEntry {
    File { path: PathBuf },
    Remote { url: String, password: String },
}

impl ManualEntry {
    pub fn key(&self) -> String {
        match self {
            Self::File { path } => file_key(path),
            Self::Remote { url, .. } => format!("remote:{url}"),
        }
    }
}

pub fn file_key(path: &Path) -> String {
    format!("file:{}", path.display())
}

#[derive(Default, Serialize, Deserialize)]
struct StoreFile {
    #[serde(default)]
    services: Vec<ManualEntry>,
}

/// Missing or unreadable files yield no entries; a corrupt file is logged.
pub fn load(config_dir: &Path) -> Vec<ManualEntry> {
    let path = config_dir.join(FILE_NAME);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    match serde_json::from_str::<StoreFile>(&raw) {
        Ok(store) => store.services,
        Err(err) => {
            log::warn!("ignoring an unreadable {FILE_NAME}: {err}");
            Vec::new()
        }
    }
}

/// Writes atomically (temp file + rename) with owner-only permissions.
pub fn save(config_dir: &Path, entries: &[ManualEntry]) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    let json = serde_json::to_vec_pretty(&StoreFile {
        services: entries.to_vec(),
    })?;
    let target = config_dir.join(FILE_NAME);
    let temp = config_dir.join(format!("{FILE_NAME}.tmp"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    #[cfg(unix)]
    {
        // `mode` only applies on creation; a stale temp file keeps its old mode.
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(&json)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temp, &target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("chronotile-store-{tag}-{}", std::process::id()))
    }

    #[test]
    fn entries_round_trip_through_the_file() {
        let dir = temp_dir("roundtrip");
        let entries = vec![
            ManualEntry::File {
                path: PathBuf::from("/a/service.json"),
            },
            ManualEntry::Remote {
                url: "http://h:1".into(),
                password: "pw".into(),
            },
        ];
        save(&dir, &entries).expect("save");
        let keys: Vec<String> = load(&dir).iter().map(ManualEntry::key).collect();
        std::fs::remove_dir_all(&dir).expect("clean up");
        assert_eq!(keys, ["file:/a/service.json", "remote:http://h:1"]);
    }

    #[cfg(unix)]
    #[test]
    fn file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("mode");
        save(&dir, &[]).expect("save");
        let mode = std::fs::metadata(dir.join(FILE_NAME))
            .expect("stat")
            .permissions()
            .mode();
        std::fs::remove_dir_all(&dir).expect("clean up");
        assert_eq!(mode & 0o777, 0o600);
    }
}
