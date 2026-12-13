#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(target_os = "linux", derive(serde::Deserialize))]
pub enum Clip {
    Text(String),
    Image(clipboard::ImageKey),
}

pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub pixels: image::RgbaImage,
}
