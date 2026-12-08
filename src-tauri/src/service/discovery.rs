//! Where OpenCode services register themselves: the default state dir
//! (`~/.local/state`, plus `$XDG_STATE_HOME` when that is elsewhere) and one
//! state dir per ocp profile (under `~/.config/ocp`, plus `$XDG_CONFIG_HOME/ocp`
//! when that is elsewhere). Two spellings of one file are listed once.
//!
//! Windows uses the same `~/.local/state` layout; this is unverified on a
//! real Windows machine.

use std::path::{Path, PathBuf};

const REGISTRATION: [&str; 2] = ["opencode", "service.json"];
const PROFILE_STATE: [&str; 2] = ["data", "state"];
pub const DEFAULT_NAME: &str = "default";
/// `$XDG_STATE_HOME`'s registration when it is neither the default nor a profile.
pub const XDG_DEFAULT_NAME: &str = "default (XDG_STATE_HOME)";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    /// `~/.local/state/opencode/service.json`.
    pub default_file: PathBuf,
    /// `$XDG_STATE_HOME/opencode/service.json`, when that is another file.
    pub xdg_file: Option<PathBuf>,
    /// `~/.config/ocp/profiles`.
    pub profiles_dir: PathBuf,
    /// `$XDG_CONFIG_HOME/ocp/profiles`, when that is another directory.
    pub xdg_profiles_dir: Option<PathBuf>,
}

/// An auto-discovered registration file and its display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub path: PathBuf,
    pub name: String,
}

fn absolute(value: Option<&Path>) -> Option<&Path> {
    // The XDG spec says relative values are invalid and must be ignored.
    value.filter(|path| path.is_absolute())
}

fn registration_in(state_dir: &Path) -> PathBuf {
    REGISTRATION
        .iter()
        .fold(state_dir.to_path_buf(), |path, part| path.join(part))
}

fn profile_file_in(profiles_dir: &Path, profile: &str) -> PathBuf {
    let state = PROFILE_STATE
        .iter()
        .fold(profiles_dir.join(profile), |path, part| path.join(part));
    registration_in(&state)
}

/// The path with symlinks resolved as far as it exists, so two spellings of
/// one file compare equal even before the file is created.
fn canonical(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut existing = path;
    loop {
        if let Ok(real) = std::fs::canonicalize(existing) {
            return missing.iter().rev().fold(real, |acc, part| acc.join(part));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b || canonical(a) == canonical(b)
}

/// Profile names (sub-directories) of one ocp profiles dir.
fn profile_names(profiles_dir: &Path) -> Vec<String> {
    std::fs::read_dir(profiles_dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default()
}

impl Roots {
    pub fn new(home: &Path, xdg_state: Option<&Path>, xdg_config: Option<&Path>) -> Self {
        let default_file = registration_in(&home.join(".local").join("state"));
        let profiles_dir = home.join(".config").join("ocp").join("profiles");
        let xdg_file = absolute(xdg_state)
            .map(registration_in)
            .filter(|file| !same_path(file, &default_file));
        let xdg_profiles_dir = absolute(xdg_config)
            .map(|config| config.join("ocp").join("profiles"))
            .filter(|dir| !same_path(dir, &profiles_dir));
        Self {
            default_file,
            xdg_file,
            profiles_dir,
            xdg_profiles_dir,
        }
    }

    pub fn from_env() -> Option<Self> {
        let home = dirs::home_dir()?;
        let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        Some(Self::new(&home, state.as_deref(), config.as_deref()))
    }

    /// The ocp profiles dirs, `$XDG_CONFIG_HOME`'s first.
    fn profile_dirs(&self) -> impl Iterator<Item = &Path> {
        self.xdg_profiles_dir
            .as_deref()
            .into_iter()
            .chain(std::iter::once(self.profiles_dir.as_path()))
    }

    /// The profile's registration file: the first that exists, else the one
    /// in the first profiles dir.
    #[cfg(test)]
    pub fn profile_file(&self, profile: &str) -> PathBuf {
        let preferred = self
            .xdg_profiles_dir
            .as_deref()
            .unwrap_or(&self.profiles_dir);
        self.profile_dirs()
            .map(|dir| profile_file_in(dir, profile))
            .find(|path| path.is_file())
            .unwrap_or_else(|| profile_file_in(preferred, profile))
    }

    /// Every place a service may register: the default first, then profiles
    /// by name, then `$XDG_STATE_HOME`'s file. A file reachable two ways (for
    /// example `$XDG_STATE_HOME` inside a profile) is listed once. Whether a
    /// file exists is decided by the caller.
    pub fn candidates(&self) -> Vec<Candidate> {
        let mut profiles: Vec<(String, PathBuf)> = self
            .profile_dirs()
            .flat_map(|dir| {
                profile_names(dir)
                    .into_iter()
                    .map(move |name| (name.clone(), profile_file_in(dir, &name)))
            })
            .collect();
        // Stable: a name in both profiles dirs keeps `$XDG_CONFIG_HOME`'s first.
        profiles.sort_by(|a, b| a.0.cmp(&b.0));
        let paths = std::iter::once(self.default_file.clone())
            .chain(profiles.into_iter().map(|(_, path)| path))
            .chain(self.xdg_file.clone());
        let mut seen: Vec<PathBuf> = Vec::new();
        let mut found = Vec::new();
        for path in paths {
            let real = canonical(&path);
            if seen.contains(&real) {
                continue;
            }
            seen.push(real);
            found.push(Candidate {
                name: self.display_name(&path),
                path,
            });
        }
        found
    }

    /// The ocp profile name, `default`, the `$XDG_STATE_HOME` default, or else
    /// the file's parent directory. A profile wins when `$XDG_STATE_HOME`
    /// points into one.
    pub fn display_name(&self, path: &Path) -> String {
        let real = canonical(path);
        let profile = self.profile_dirs().find_map(|dir| {
            let rest = real.strip_prefix(canonical(dir)).ok()?;
            let name = rest.components().next()?.as_os_str().to_str()?;
            (canonical(&profile_file_in(dir, name)) == real).then(|| name.to_string())
        });
        if let Some(name) = profile {
            return name;
        }
        if real == canonical(&self.default_file) {
            return DEFAULT_NAME.to_string();
        }
        if self
            .xdg_file
            .as_deref()
            .is_some_and(|xdg| canonical(xdg) == real)
        {
            return XDG_DEFAULT_NAME.to_string();
        }
        path.parent().and_then(Path::file_name).map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
