use super::*;

fn home() -> PathBuf {
    PathBuf::from("/h/u")
}

/// A scratch home directory, unique per test and process.
fn scratch(test: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "chronotile-discovery-{}-{test}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("scratch dir");
    base
}

fn names(roots: &Roots) -> Vec<String> {
    roots.candidates().into_iter().map(|c| c.name).collect()
}

#[test]
fn paths_default_to_home_when_xdg_is_unset() {
    let roots = Roots::new(&home(), None, None);
    assert_eq!(
        roots.default_file,
        PathBuf::from("/h/u/.local/state/opencode/service.json")
    );
    assert_eq!(
        (roots.xdg_file.as_ref(), roots.xdg_profiles_dir.as_ref()),
        (None, None)
    );
    assert_eq!(
        roots.profile_file("work"),
        PathBuf::from("/h/u/.config/ocp/profiles/work/data/state/opencode/service.json")
    );
}

#[test]
fn xdg_dirs_are_added_to_the_home_dirs() {
    let roots = Roots::new(&home(), Some(Path::new("/xs")), Some(Path::new("/xc")));
    assert_eq!(
        roots.default_file,
        PathBuf::from("/h/u/.local/state/opencode/service.json")
    );
    assert_eq!(
        roots.xdg_file,
        Some(PathBuf::from("/xs/opencode/service.json"))
    );
    assert_eq!(
        roots.profiles_dir,
        PathBuf::from("/h/u/.config/ocp/profiles")
    );
    assert_eq!(
        roots.xdg_profiles_dir,
        Some(PathBuf::from("/xc/ocp/profiles"))
    );
}

#[test]
fn relative_xdg_dirs_are_ignored() {
    let roots = Roots::new(&home(), Some(Path::new("rel")), Some(Path::new("")));
    assert_eq!(roots, Roots::new(&home(), None, None));
}

#[test]
fn xdg_dirs_equal_to_the_home_dirs_are_not_repeated() {
    let state = home().join(".local/state");
    let config = home().join(".config");
    let roots = Roots::new(&home(), Some(&state), Some(&config));
    assert_eq!(roots, Roots::new(&home(), None, None));
}

#[cfg(unix)]
#[test]
fn a_symlinked_xdg_state_dir_is_the_same_default() {
    let base = scratch("symlink");
    let state = base.join(".local").join("state");
    std::fs::create_dir_all(&state).expect("state dir");
    let link = base.join("state-link");
    std::os::unix::fs::symlink(&state, &link).expect("symlink");
    let roots = Roots::new(&base, Some(&link), None);
    std::fs::remove_dir_all(&base).expect("clean up");
    assert_eq!(roots.xdg_file, None);
}

#[test]
fn display_names_follow_the_registration_location() {
    let roots = Roots::new(&home(), Some(Path::new("/xs")), None);
    assert_eq!(roots.display_name(&roots.default_file), "default");
    assert_eq!(
        roots.display_name(&roots.profile_file("personal")),
        "personal"
    );
    assert_eq!(
        roots.display_name(Path::new("/xs/opencode/service.json")),
        XDG_DEFAULT_NAME
    );
    assert_eq!(
        roots.display_name(Path::new("/srv/box/service.json")),
        "box"
    );
}

#[test]
fn state_home_inside_a_profile_is_named_after_the_profile() {
    let inside = Path::new("/h/u/.config/ocp/profiles/work/data/state");
    let roots = Roots::new(&home(), Some(inside), None);
    let xdg = roots.xdg_file.clone().expect("xdg file");
    assert_eq!(roots.display_name(&xdg), "work");
    assert_eq!(roots.display_name(&roots.default_file), "default");
}

#[test]
fn candidates_list_the_default_then_profiles_of_both_ocp_roots_once() {
    // Given home profiles zeta + alpha, an XDG ocp root with beta, and
    // $XDG_STATE_HOME pointing into the alpha profile
    let base = scratch("candidates");
    let home_profiles = base.join(".config").join("ocp").join("profiles");
    let xdg_config = base.join("xc");
    for dir in [
        home_profiles.join("zeta"),
        home_profiles.join("alpha"),
        xdg_config.join("ocp").join("profiles").join("beta"),
    ] {
        std::fs::create_dir_all(dir).expect("profile dir");
    }
    let inside = home_profiles.join("alpha").join("data").join("state");
    let roots = Roots::new(&base, Some(&inside), Some(&xdg_config));
    // When the candidates are listed
    let listed = names(&roots);
    std::fs::remove_dir_all(&base).expect("clean up");
    // Then the real default is included and alpha appears once, by name
    assert_eq!(listed, ["default", "alpha", "beta", "zeta"]);
}
