//! Discover Linux desktop applications from XDG `.desktop` entries and optional configured folders.
use super::config_dir;
use crate::search::{Application, Target};
use serde::Deserialize;
use std::{
    collections::HashSet,
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Default)]
#[serde(default)]
struct Config {
    indexed_directories: Vec<String>,
    excluded_directories: Vec<String>,
}

impl Config {
    fn read() -> Result<Self, String> {
        let Ok(root) = config_dir() else {
            return Ok(Self::default());
        };
        match fs::read_to_string(root.join("config.toml")) {
            Ok(text) => {
                toml::from_str(&text).map_err(|e| format!("Invalid Veltro config.toml. {e}"))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("Could not read Veltro config.toml. {e}")),
        }
    }
}

fn expand(s: &str) -> PathBuf {
    let s = s.trim().trim_matches('"');
    if let Some(rest) = s.strip_prefix("~/")
        && let Some(home) = env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    if s == "~"
        && let Some(home) = env::var_os("HOME")
    {
        return PathBuf::from(home);
    }
    PathBuf::from(s)
}

#[derive(Default)]
pub(super) struct DesktopEntry {
    pub name: String,
    pub comment: String,
    pub generic_name: String,
    pub exec: String,
    pub icon: String,
    pub path: Option<String>,
    pub keywords: Vec<String>,
    pub terminal: bool,
    pub no_display: bool,
    pub hidden: bool,
    pub entry_type: String,
}

pub(super) fn parse_desktop_entry(text: &str) -> Option<DesktopEntry> {
    let mut entry = DesktopEntry::default();
    let mut in_section = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if in_section {
                break;
            }
            in_section = line == "[Desktop Entry]";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "Type" => entry.entry_type = value.to_string(),
            "Name" => entry.name = value.to_string(),
            "Comment" => entry.comment = value.to_string(),
            "GenericName" => entry.generic_name = value.to_string(),
            "Exec" => entry.exec = value.to_string(),
            "Icon" => entry.icon = value.to_string(),
            "Path" if !value.is_empty() => entry.path = Some(value.to_string()),
            "Keywords" => {
                entry.keywords = value
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
            }
            "Terminal" => entry.terminal = value.eq_ignore_ascii_case("true"),
            "NoDisplay" => entry.no_display = value.eq_ignore_ascii_case("true"),
            "Hidden" => entry.hidden = value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    if entry.name.is_empty() || entry.exec.is_empty() {
        return None;
    }
    Some(entry)
}

fn xdg_application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(data_home) = env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(data_home).join("applications"));
    } else if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(&home).join(".local/share/applications"));
        dirs.push(PathBuf::from(home).join(".local/share/flatpak/exports/share/applications"));
    }
    if let Some(data_dirs) = env::var_os("XDG_DATA_DIRS").filter(|v| !v.is_empty()) {
        for dir in env::split_paths(&data_dirs) {
            if !dir.as_os_str().is_empty() {
                dirs.push(dir.join("applications"));
            }
        }
    } else {
        dirs.push(PathBuf::from("/usr/local/share/applications"));
        dirs.push(PathBuf::from("/usr/share/applications"));
    }
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    dirs.push(PathBuf::from("/var/lib/snapd/desktop/applications"));

    let mut seen = HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

fn is_excluded(path: &Path, excluded: &[PathBuf]) -> bool {
    excluded.iter().any(|dir| path.starts_with(dir))
}

fn collect_desktop_files(dir: &Path, excluded: &[PathBuf], depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 || is_excluded(dir, excluded) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_excluded(&path, excluded) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            collect_desktop_files(&path, excluded, depth + 1, out);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("desktop"))
        {
            out.push(path);
        }
    }
}

fn collect_executables(dir: &Path, excluded: &[PathBuf], depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 || is_excluded(dir, excluded) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_excluded(&path, excluded) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_executables(&path, excluded, depth + 1, out);
        } else if meta.is_file() {
            let is_desktop = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("desktop"));
            let is_exec = meta.permissions().mode() & 0o111 != 0;
            if is_desktop || is_exec {
                out.push(path);
            }
        }
    }
}

pub fn discover() -> Result<Vec<Application>, String> {
    let config = Config::read()?;
    let excluded: Vec<PathBuf> = config
        .excluded_directories
        .iter()
        .map(|s| expand(s))
        .filter(|p| !p.as_os_str().is_empty())
        .collect();

    let mut apps = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut seen_names = HashSet::new();

    for dir in xdg_application_dirs() {
        let mut files = Vec::new();
        collect_desktop_files(&dir, &excluded, 0, &mut files);
        files.sort();
        for path in files {
            let Some(desktop_id) = path
                .strip_prefix(&dir)
                .ok()
                .and_then(|rel| rel.to_str())
                .map(|s| s.replace('/', "-"))
            else {
                continue;
            };
            if !seen_ids.insert(desktop_id) {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Some(entry) = parse_desktop_entry(&text) else {
                continue;
            };
            if entry.hidden || entry.no_display || entry.entry_type != "Application" {
                continue;
            }
            let key = entry.name.to_lowercase();
            if !seen_names.insert(key) {
                continue;
            }
            let mut aliases = entry.keywords;
            if !entry.generic_name.is_empty() {
                aliases.push(entry.generic_name.clone());
            }
            if let Some(cmd) = entry.exec.split_whitespace().next() {
                let bin = Path::new(cmd.trim_matches('"'))
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                if !bin.is_empty() {
                    aliases.push(bin.to_string());
                }
            }
            let description = if !entry.comment.is_empty() {
                entry.comment
            } else {
                entry.generic_name
            };
            apps.push(Application {
                name: entry.name,
                target: Target::File(path.clone()),
                description,
                aliases,
                resolved: Some(path),
            });
        }
    }

    for extra in &config.indexed_directories {
        let dir = expand(extra);
        if dir == Path::new("/") || !dir.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        collect_executables(&dir, &excluded, 0, &mut files);
        files.sort();
        for path in files {
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("desktop"))
            {
                let Ok(text) = fs::read_to_string(&path) else {
                    continue;
                };
                let Some(entry) = parse_desktop_entry(&text) else {
                    continue;
                };
                if entry.hidden || entry.no_display || entry.entry_type != "Application" {
                    continue;
                }
                if !seen_names.insert(entry.name.to_lowercase()) {
                    continue;
                }
                apps.push(Application {
                    name: entry.name,
                    target: Target::File(path.clone()),
                    description: entry.comment,
                    aliases: entry.keywords,
                    resolved: Some(path),
                });
            } else if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if !seen_names.insert(stem.to_lowercase()) {
                    continue;
                }
                apps.push(Application {
                    name: stem.to_string(),
                    target: Target::File(path.clone()),
                    description: String::new(),
                    aliases: Vec::new(),
                    resolved: Some(path),
                });
            }
        }
    }

    Ok(apps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_desktop_entry() {
        let text = "\
[Desktop Entry]
Type=Application
Name=Visual Studio Code
GenericName=Code Editor
Comment=Code Editing. Redefined.
Exec=/usr/share/code/code %F
Icon=vscode
Keywords=vscode;editor;ide;

[Desktop Action new-empty-window]
Name=New Empty Window
Exec=/usr/share/code/code --new-window %F
";
        let entry = parse_desktop_entry(text).expect("valid desktop entry");
        assert_eq!(entry.name, "Visual Studio Code");
        assert_eq!(entry.generic_name, "Code Editor");
        assert_eq!(entry.comment, "Code Editing. Redefined.");
        assert_eq!(entry.exec, "/usr/share/code/code %F");
        assert_eq!(entry.icon, "vscode");
        assert_eq!(entry.keywords, vec!["vscode", "editor", "ide"]);
        assert!(!entry.no_display);
        assert!(!entry.hidden);
    }

    #[test]
    fn respects_hidden_and_nodisplay_flags() {
        let text =
            "[Desktop Entry]\nType=Application\nName=Helper\nExec=/bin/true\nNoDisplay=true\n";
        let entry = parse_desktop_entry(text).expect("parsed");
        assert!(entry.no_display);
    }
}
