use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub path: String,
    /// `opencode` for a SQLite database, `claude-code` for a transcripts directory.
    pub kind: String,
    pub is_default: bool,
    pub size_bytes: u64,
    pub sessions: i64,
    pub first_activity: Option<i64>,
    pub last_activity: Option<i64>,
}

pub fn open_readonly(path: &str) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("open {path}: {e}"))?;
    conn.busy_timeout(std::time::Duration::from_millis(5000))
        .map_err(|e| e.to_string())?;
    Ok(conn)
}

pub const KIND_OPENCODE: &str = "opencode";
pub const KIND_CLAUDE_CODE: &str = "claude-code";

/// opencode sources are database files; a Claude Code source is the directory
/// holding its per-project transcript folders.
pub fn is_claude_code(path: &str) -> bool {
    Path::new(path).is_dir()
}

/// Where Claude Code keeps its transcripts: `$CLAUDE_CONFIG_DIR` (which may list
/// several directories), the XDG location newer releases use, and `~/.claude`.
/// `~/.claude/transcripts` is deliberately not a candidate: the oh-my-opencode
/// plugin writes opencode sessions there, and reading it would count them twice.
fn claude_code_candidates() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(dirs) = std::env::var("CLAUDE_CONFIG_DIR") {
        roots.extend(dirs.split(',').map(str::trim).filter(|d| !d.is_empty()).map(PathBuf::from));
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".config/claude"));
        roots.push(home.join(".claude"));
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for root in roots {
        let candidate = root.join("projects");
        let canonical = candidate.canonicalize().unwrap_or_else(|_| candidate.clone());
        if candidate.is_dir() && !out.iter().any(|p| p.canonicalize().ok().as_ref() == Some(&canonical)) {
            out.push(candidate);
        }
    }
    out
}

fn default_candidates() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".local/share"));
        #[cfg(target_os = "macos")]
        roots.push(home.join("Library/Application Support"));
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(dir) = dirs::data_local_dir() {
            roots.push(dir);
        }
        if let Some(dir) = dirs::data_dir() {
            roots.push(dir);
        }
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for root in roots {
        let candidate = root.join("opencode/opencode.db");
        if candidate.is_file() && !out.contains(&candidate) {
            out.push(candidate);
        }
    }
    out.extend(claude_code_candidates());
    out
}

fn derive_name(path: &Path) -> String {
    let components: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    if let Some(idx) = components.iter().position(|c| c == "profiles") {
        if let Some(profile) = components.get(idx + 1) {
            return profile.clone();
        }
    }
    path.parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "custom".to_string())
}

fn probe_claude_code(name: &str, path: &Path, is_default: bool) -> Result<Profile, String> {
    let path_str = path.to_string_lossy().to_string();
    let files = crate::cache::claude_code::session_files(path);
    let mut sessions = 0i64;
    let mut size_bytes = 0u64;
    let mut first: Option<i64> = None;
    let mut last: Option<i64> = None;
    for file in &files {
        let Ok(meta) = std::fs::metadata(file) else { continue };
        size_bytes += meta.len();
        if !crate::cache::claude_code::is_subagent_file(file) {
            sessions += 1;
        }
        let to_ms = |t: std::io::Result<std::time::SystemTime>| {
            t.ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
        };
        if let Some(created) = to_ms(meta.created()).or(to_ms(meta.modified())) {
            first = Some(first.map_or(created, |f| f.min(created)));
        }
        if let Some(modified) = to_ms(meta.modified()) {
            last = Some(last.map_or(modified, |l| l.max(modified)));
        }
    }
    Ok(Profile {
        id: path_str.clone(),
        name: name.to_string(),
        path: path_str,
        kind: KIND_CLAUDE_CODE.to_string(),
        is_default,
        size_bytes,
        sessions,
        first_activity: first,
        last_activity: last,
    })
}

pub fn probe(name: &str, path: &Path, is_default: bool) -> Result<Profile, String> {
    if path.is_dir() {
        return probe_claude_code(name, path, is_default);
    }
    let path_str = path.to_string_lossy().to_string();
    let conn = open_readonly(&path_str)?;
    let sessions: i64 = conn
        .query_row("SELECT COUNT(*) FROM session", [], |r| r.get(0))
        .map_err(|e| format!("not an opencode database ({path_str}): {e}"))?;
    let (first, last): (Option<i64>, Option<i64>) = conn
        .query_row(
            "SELECT MIN(time_created), MAX(time_updated) FROM session",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((None, None));
    let size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    Ok(Profile {
        id: path_str.clone(),
        name: name.to_string(),
        path: path_str,
        kind: KIND_OPENCODE.to_string(),
        is_default,
        size_bytes,
        sessions,
        first_activity: first,
        last_activity: last,
    })
}

pub fn known_paths(custom_paths: &[String]) -> Vec<String> {
    let mut out: Vec<String> = default_candidates()
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    for path in custom_paths {
        if !out.contains(path) && Path::new(path).exists() {
            out.push(path.clone());
        }
    }
    out
}

pub fn discover_profiles(custom_paths: &[String]) -> Vec<Profile> {
    let mut out: Vec<Profile> = default_candidates()
        .iter()
        .filter_map(|p| probe(&profile_name(&p.to_string_lossy()), p, true).ok())
        .collect();
    for raw in custom_paths {
        let path = PathBuf::from(raw);
        if out.iter().any(|existing| existing.path == *raw) {
            continue;
        }
        if let Ok(profile) = probe(&profile_name(raw), &path, false) {
            out.push(profile);
        }
    }
    out
}

pub fn validate_known_path(path: &str, custom_paths: &[String]) -> Result<(), String> {
    let is_default = default_candidates()
        .iter()
        .any(|p| p.to_string_lossy() == path);
    if is_default || custom_paths.iter().any(|p| p == path) {
        Ok(())
    } else {
        Err(format!("unknown database path: {path}"))
    }
}

/// A picked Claude Code folder may be the config directory itself (`~/.claude`)
/// or its `projects` child; both resolve to the directory holding transcripts.
pub fn normalize_custom_path(path: &str) -> String {
    let pb = PathBuf::from(path);
    if pb.is_dir() && pb.join("projects").is_dir() {
        return pb.join("projects").to_string_lossy().to_string();
    }
    path.to_string()
}

pub fn add_custom_path(path: &str) -> Result<Profile, String> {
    let pb = PathBuf::from(path);
    if pb.is_dir() {
        if pb.file_name().is_some_and(|n| n == "transcripts") {
            return Err(format!("{path} holds opencode transcripts, not Claude Code sessions"));
        }
        if crate::cache::claude_code::session_files(&pb).is_empty() {
            return Err(format!("no Claude Code sessions found in {path}"));
        }
        return probe(&profile_name(path), &pb, false);
    }
    if !pb.is_file() {
        return Err(format!("file not found: {path}"));
    }
    probe(&profile_name(path), &pb, false)
}

/// Display name of a source, without probing it.
pub fn profile_name(path: &str) -> String {
    let pb = Path::new(path);
    let is_default = default_candidates().iter().any(|p| p == pb);
    match (pb.is_dir(), is_default) {
        (true, true) => "Claude Code".to_string(),
        (true, false) => pb
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().trim_start_matches('.').to_string())
            .unwrap_or_else(|| KIND_CLAUDE_CODE.to_string()),
        (false, true) => "default".to_string(),
        (false, false) => derive_name(pb),
    }
}
