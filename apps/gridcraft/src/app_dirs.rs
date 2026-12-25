//! The one place a GridCraft data root is resolved, so the nightly profile and the platform
//! default can never disagree.
//!
//! The desktop's settings and logs live under [`config_dir`]: `ui.json`, `prefs.json` and `logs/`
//! (see `logging`). The control channel's token folder is resolved by `gridcraft_mcp` from the
//! same root at start-up. A nightly takes its root from the Launcher's validated profile and
//! nothing else, so stable has no environment override of its own: the platform's published
//! folder is the whole story.
//!
//! The exception is the left file-list sidebar's two portable files: `memory.yaml` (history of
//! file paths) and `setting.yaml` (`local.opened`/`local.history` format templates). Per the
//! user's request those live beside the running executable ([`portable_dir`]), not in
//! [`config_dir`], so a copy of `gridcraft.exe` carries its file list with it. Every other
//! preference stays under [`config_dir`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};

fn default_config_dir(platform: &str, env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    // Shared with `gridcraft-cli mcp`, which finds the open window's agent connection there.
    gridcraft_mcp::agents::settings_dir_for(platform, env)
}

/// The folder the settings and the log files live in.
pub fn config_dir_for(platform: &str, env: &impl Fn(&str) -> Option<OsString>, nightly_root: Option<&std::path::Path>) -> Option<PathBuf> {
    match nightly_root {
        // The profile was already validated (absolute, fenced, writable) before this runs.
        Some(root) => Some(root.to_path_buf()),
        None => default_config_dir(platform, env),
    }
}

pub fn config_dir() -> Option<PathBuf> {
    config_dir_for(std::env::consts::OS, &|key| std::env::var_os(key), crate::launch_profile::current().root())
}

/// The folder containing the running executable, where the portable `memory.yaml` and
/// `setting.yaml` live. `None` when the executable's path has no folder to write beside.
pub fn portable_dir() -> Option<PathBuf> {
    portable_dir_of(&std::env::current_exe().ok()?)
}

/// The folder of `exe`: the pure part of [`portable_dir`]. A bare file name has an empty parent,
/// which is not a portable profile folder, so it has none.
fn portable_dir_of(exe: &Path) -> Option<PathBuf> {
    exe.parent().filter(|parent| !parent.as_os_str().is_empty()).map(Path::to_path_buf)
}

/// Where the log files live: `logs` in the settings folder, next to `ui.json`.
pub fn log_dir() -> Option<PathBuf> {
    Some(config_dir()?.join("logs"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: BTreeMap<String, OsString> = pairs.iter().map(|(k, v)| ((*k).to_string(), OsString::from(v))).collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn each_platform_keeps_its_published_folder() {
        // The base is joined with the host's own separator, so these hold on any machine the gate
        // runs on: what each platform publishes is the folder name, not how the host spells a slash.
        let appdata = PathBuf::from(r"C:\Users\u\AppData\Roaming");
        assert_eq!(config_dir_for("windows", &env(&[("APPDATA", &appdata.to_string_lossy())]), None), Some(appdata.join("GridCraft")));
        let home = PathBuf::from("/home/u");
        assert_eq!(
            config_dir_for("macos", &env(&[("HOME", &home.to_string_lossy())]), None),
            Some(home.join("Library/Application Support/GridCraft"))
        );
        assert_eq!(config_dir_for("linux", &env(&[("HOME", &home.to_string_lossy())]), None), Some(home.join(".config").join("gridcraft")));
        assert_eq!(
            config_dir_for("linux", &env(&[("XDG_CONFIG_HOME", "/xdg"), ("HOME", &home.to_string_lossy())]), None),
            Some(PathBuf::from("/xdg").join("gridcraft"))
        );
        assert_eq!(config_dir_for("linux", &env(&[("XDG_CONFIG_HOME", "")]), None), None);
    }

    #[test]
    fn an_empty_xdg_config_home_falls_back_to_the_home_folder() {
        let home = PathBuf::from("/home/u");
        let home_str = home.to_string_lossy().into_owned();
        assert_eq!(
            config_dir_for("linux", &env(&[("XDG_CONFIG_HOME", ""), ("HOME", &home_str)]), None),
            Some(home.join(".config").join("gridcraft"))
        );
        assert_eq!(
            config_dir_for("linux", &env(&[("XDG_CONFIG_HOME", "/xdg"), ("HOME", &home_str)]), None),
            Some(PathBuf::from("/xdg").join("gridcraft"))
        );
    }

    #[test]
    fn the_nightly_profile_is_the_whole_answer() {
        let profile = std::path::Path::new("/var/lib/gridcraft-nightly/profile");
        assert_eq!(config_dir_for("linux", &env(&[("XDG_CONFIG_HOME", "/xdg"), ("HOME", "/home/u")]), Some(profile)), Some(profile.to_path_buf()));
        assert_eq!(config_dir_for("linux", &env(&[("HOME", "/home/u")]), Some(profile)).unwrap().join("logs"), profile.join("logs"));
    }

    #[test]
    fn the_portable_folder_is_the_folder_of_the_executable() {
        let folder = PathBuf::from("portable").join("gridcraft");
        let exe = folder.join("gridcraft.exe");
        assert_eq!(portable_dir_of(&exe), Some(folder));
    }

    #[test]
    fn an_executable_without_a_folder_has_no_portable_folder() {
        assert_eq!(portable_dir_of(std::path::Path::new("gridcraft.exe")), None);
        assert_eq!(portable_dir_of(std::path::Path::new("")), None);
    }
}
