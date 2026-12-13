//! Load PNG application icons for Linux `.desktop` entries and convert them to BGRA for GPUI.
use super::applications::parse_desktop_entry;
use crate::search::Target;
use image::{RgbaImage, imageops::FilterType};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub struct IconLoader {
    side: u32,
    icon_dirs: Vec<PathBuf>,
}

impl IconLoader {
    pub fn new(side: i32) -> Option<Self> {
        let side = u32::try_from(side).ok()?.clamp(16, 256);
        let mut icon_dirs = Vec::new();
        if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
            icon_dirs.push(PathBuf::from(&home).join(".local/share/icons"));
            icon_dirs.push(PathBuf::from(home).join(".icons"));
        }
        icon_dirs.push(PathBuf::from("/usr/local/share/icons"));
        icon_dirs.push(PathBuf::from("/usr/share/icons"));
        icon_dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/icons"));
        icon_dirs.push(PathBuf::from("/usr/share/pixmaps"));
        Some(Self { side, icon_dirs })
    }

    pub fn load(&self, target: &Target) -> Option<RgbaImage> {
        let Target::File(path) = target else {
            return None;
        };
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("desktop"))
        {
            return None;
        }
        let text = fs::read_to_string(path).ok()?;
        let entry = parse_desktop_entry(&text)?;
        if entry.icon.is_empty() {
            return None;
        }
        let icon_path = self.resolve_icon(&entry.icon)?;
        let decoded = image::open(icon_path).ok()?.to_rgba8();
        let mut resized = if decoded.width() != self.side || decoded.height() != self.side {
            image::imageops::resize(&decoded, self.side, self.side, FilterType::Triangle)
        } else {
            decoded
        };
        // GPUI's RenderImage expects BGRA pixel order.
        for pixel in resized.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Some(resized)
    }

    fn resolve_icon(&self, icon: &str) -> Option<PathBuf> {
        let direct = Path::new(icon);
        if direct.is_absolute() && direct.is_file() {
            if direct
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
            {
                return Some(direct.to_path_buf());
            }
            return None;
        }

        let themes = ["hicolor", "Adwaita", "breeze", "Papirus", "Yaru"];
        let sizes = [
            "64x64", "48x48", "128x128", "32x32", "256x256", "96x96", "24x24",
        ];
        for base in &self.icon_dirs {
            if !base.is_dir() {
                continue;
            }
            let direct_png = base.join(format!("{icon}.png"));
            if direct_png.is_file() {
                return Some(direct_png);
            }
            for theme in themes {
                let theme_dir = base.join(theme);
                if !theme_dir.is_dir() {
                    continue;
                }
                for size in sizes {
                    let candidate = theme_dir
                        .join(size)
                        .join("apps")
                        .join(format!("{icon}.png"));
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
        None
    }
}
