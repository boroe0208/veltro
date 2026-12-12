use super::shell::{Apartment, parsing_name};
use crate::search::Target;
use image::RgbaImage;
use windows::Win32::{
    Foundation::SIZE,
    Graphics::Gdi::*,
    UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY, SIIGBF_SCALEUP,
    },
};

/// Share a COM apartment and device context within one background batch.
pub struct IconLoader {
    _com: Apartment,
    dc: HDC,
    size: SIZE,
}

impl IconLoader {
    pub fn new(side: i32) -> Option<Self> {
        let com = Apartment::enter().ok()?;
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return None;
        }
        Some(Self {
            _com: com,
            dc,
            size: SIZE { cx: side, cy: side },
        })
    }

    pub fn load(&self, target: &Target) -> Option<RgbaImage> {
        unsafe {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&parsing_name(target), None).ok()?;
            let bitmap = factory
                .GetImage(self.size, SIIGBF_ICONONLY | SIIGBF_SCALEUP)
                .ok()?;
            let image = read_pixels(self.dc, bitmap);
            let _ = DeleteObject(bitmap.into());
            image
        }
    }
}

impl Drop for IconLoader {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
        }
    }
}

/// GPUI's RenderImage consumes BGRA, matching a 32-bit top-down Windows DIB.
fn read_pixels(dc: HDC, bitmap: HBITMAP) -> Option<RgbaImage> {
    unsafe {
        let mut desc = BITMAP::default();
        if GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut desc).cast()),
        ) == 0
        {
            return None;
        }
        let (width, height) = (desc.bmWidth, desc.bmHeight);
        if !(1..=512).contains(&width) || !(1..=512).contains(&height) {
            return None;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        if rows != height {
            return None;
        }
        if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
        }
        RgbaImage::from_raw(width as u32, height as u32, pixels)
    }
}
