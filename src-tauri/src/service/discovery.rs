//! Where OpenCode services register themselves: the default state dir and
//! one state dir per ocp profile.
//!
//! Windows uses the same `~/.local/state` layout; this is unverified on a
//! real Windows machine.

use std::path::{Path, PathBuf};

const REGISTRATION: [&str; 2] = ["opencode", "service.json"];
const PROFILE_STATE: [&str; 2] = ["data", "state"];
pub const DEFAULT_NAME: &str = "default";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    pub default_file: PathBuf,
    pub profiles_dir: PathBuf,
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

impl Roots {
    /// `$XDG_STATE_HOME/opencode/service.json` (else `~/.local/state/...`) and
    /// `$XDG_CONFIG_HOME/ocp/profiles` (else `~/.config/ocp/profiles`).
    pub fn new(home: &Path, xdg_state: Option<&Path>, xdg_config: Option<&Path>) -> Self {
        let state = absolute(xdg_state)
            .map_or_else(|| home.join(".local").join("state"), Path::to_path_buf);
        let config = absolute(xdg_config).map_or_else(|| home.join(".config"), Path::to_path_buf);
        Self {
            default_file: registration_in(&state),
            profiles_dir: config.join("ocp").join("profiles"),
        }
    }

    pub fn from_env() -> Option<Self> {
        let home = dirs::home_dir()?;
        let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        Some(Self::new(&home, state.as_deref(), config.as_deref()))
    }

    pub fn profile_file(&self, profile: &str) -> PathBuf {
        let state = PROFILE_STATE
            .iter()
            .fold(self.profiles_dir.join(profile), |path, part| {
                path.join(part)
            });
        registration_in(&state)
    }

    /// Every place a service may register, default first, then profiles by
    /// name. Whether a file exists is decided by the caller.
    pub fn candidates(&self) -> Vec<Candidate> {
        let mut profiles: Vec<String> = std::fs::read_dir(&self.profiles_dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        profiles.sort();
        let mut found = vec![Candidate {
            name: self.display_name(&self.default_file),
            path: self.default_file.clone(),
        }];
        for profile in profiles {
            let path = self.profile_file(&profile);
            // $XDG_STATE_HOME may itself point into a profile.
            if found.iter().all(|candidate| candidate.path != path) {
                found.push(Candidate {
                    path,
                    name: profile,
                });
            }
        }
        found
    }

    /// The ocp profile name, `default`, or else the file's parent directory.
    /// A profile wins over `default` when `$XDG_STATE_HOME` points into one.
    pub fn display_name(&self, path: &Path) -> String {
        let profile = path
            .strip_prefix(&self.profiles_dir)
            .ok()
            .and_then(|rest| rest.components().next())
            .and_then(|first| first.as_os_str().to_str())
            .filter(|name| self.profile_file(name) == path);
        if let Some(name) = profile {
            return name.to_string();
        }
        if path == self.default_file {
            return DEFAULT_NAME.to_string();
        }
        path.parent().and_then(Path::file_name).map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        PathBuf::from("/home/u")
    }

    #[test]
    fn paths_default_to_home_when_xdg_is_unset() {
        let roots = Roots::new(&home(), None, None);
        assert_eq!(
            roots.default_file,
            PathBuf::from("/home/u/.local/state/opencode/service.json")
        );
        assert_eq!(
            roots.profile_file("work"),
            PathBuf::from("/home/u/.config/ocp/profiles/work/data/state/opencode/service.json")
        );
    }

    #[test]
    fn xdg_dirs_are_respected_when_absolute() {
        let roots = Roots::new(&home(), Some(Path::new("/xs")), Some(Path::new("/xc")));
        assert_eq!(
            roots.default_file,
            PathBuf::from("/xs/opencode/service.json")
        );
        assert_eq!(roots.profiles_dir, PathBuf::from("/xc/ocp/profiles"));
    }

    #[test]
    fn relative_xdg_dirs_are_ignored() {
        let roots = Roots::new(&home(), Some(Path::new("rel")), Some(Path::new("")));
        assert_eq!(roots, Roots::new(&home(), None, None));
    }

    #[test]
    fn display_names_follow_the_registration_location() {
        let roots = Roots::new(&home(), None, None);
        assert_eq!(roots.display_name(&roots.default_file), "default");
        assert_eq!(
            roots.display_name(&roots.profile_file("personal")),
            "personal"
        );
        assert_eq!(
            roots.display_name(Path::new("/srv/box/service.json")),
            "box"
        );
    }

    #[test]
    fn state_home_inside_a_profile_is_named_after_the_profile() {
        let inside = Path::new("/home/u/.config/ocp/profiles/work/data/state");
        let roots = Roots::new(&home(), Some(inside), None);
        assert_eq!(roots.display_name(&roots.default_file), "work");
    }

    #[test]
    fn candidates_list_default_then_profiles_sorted() {
        let base =
            std::env::temp_dir().join(format!("chronotile-discovery-{}", std::process::id()));
        let roots = Roots::new(&base, None, None);
        for profile in ["zeta", "alpha"] {
            std::fs::create_dir_all(roots.profiles_dir.join(profile)).expect("create profile dir");
        }
        let names: Vec<String> = roots.candidates().into_iter().map(|c| c.name).collect();
        std::fs::remove_dir_all(&base).expect("clean up");
        assert_eq!(names, ["default", "alpha", "zeta"]);
    }
}
