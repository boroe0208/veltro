//! Linux desktop integration (XDG directories, single-instance lock, and window lifecycle).
pub mod applications;
pub mod clipboard;
mod icons;
pub mod shell;
pub use icons::IconLoader;

use std::{
    env,
    fs::{self, File},
    io,
    path::PathBuf,
    process::{Command, Stdio},
};

pub struct Instance {
    _lock: File,
}

impl Instance {
    pub fn acquire() -> io::Result<Option<Self>> {
        let dir = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(env::temp_dir);
        let path = dir.join("veltro.lock");
        let file = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _lock: file })),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(err)) => Err(err),
        }
    }
}

pub(super) fn config_dir() -> io::Result<PathBuf> {
    if let Some(dir) = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir).join("veltro"));
    }
    let home = env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .ok_or_else(|| io::Error::other("Could not locate home directory"))?;
    Ok(PathBuf::from(home).join(".config/veltro"))
}

pub fn appearance_path() -> io::Result<PathBuf> {
    Ok(config_dir()?.join("appearance.toml"))
}

pub fn alert(message: &str) {
    eprintln!("Veltro: {message}");
    let _ = Command::new("notify-send")
        .args(["Veltro", message])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn hide(window: &mut gpui::Window) {
    window.remove_window();
}

pub enum Hotkey {
    Default,
    #[allow(dead_code)]
    Fallback,
}

pub fn fallback_notice() {}

pub fn install_hotkey(_window: &gpui::Window) -> io::Result<Hotkey> {
    Ok(Hotkey::Default)
}

pub fn available_width(_window: &gpui::Window) -> Option<usize> {
    None
}
