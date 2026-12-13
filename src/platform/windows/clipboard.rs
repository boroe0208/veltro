//! Query Windows clipboard history only while the user is searching it.
use crate::platform::{Clip, Thumbnail};
use windows::{
    ApplicationModel::DataTransfer::{
        Clipboard, ClipboardHistoryItem, ClipboardHistoryItemsResult,
        ClipboardHistoryItemsResultStatus as Status, DataPackage, SetHistoryItemAsContentStatus,
        StandardDataFormats,
    },
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode,
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{HSTRING, Result},
};

pub type ImageKey = String;

pub const HINT: &str = "Type cl to browse Windows history";

struct Runtime;

impl Runtime {
    fn enter() -> Result<Self> {
        // Each operation runs synchronously on one background worker.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub fn history() -> std::result::Result<Vec<Clip>, &'static str> {
    const FAILED: &str = "Couldn’t read Windows clipboard history.";
    let _runtime = Runtime::enter().map_err(|_| FAILED)?;
    let result = Clipboard::GetHistoryItemsAsync()
        .and_then(|op| op.join())
        .map_err(|_| FAILED)?;
    match result.Status().map_err(|_| FAILED)? {
        Status::Success => {}
        Status::ClipboardHistoryDisabled => {
            return Err("Press Win+V to turn on Windows clipboard history.");
        }
        Status::AccessDenied => return Err("Windows denied access to clipboard history."),
        _ => return Err(FAILED),
    }
    let format = StandardDataFormats::Text().map_err(|_| FAILED)?;
    let bitmap = StandardDataFormats::Bitmap().map_err(|_| FAILED)?;
    let items = result.Items().map_err(|_| FAILED)?;
    let mut entries = Vec::new();
    for item in items.into_iter().take(25) {
        let Ok(content) = item.Content() else {
            continue;
        };
        if content.Contains(&bitmap).unwrap_or(false)
            && let Ok(id) = item.Id()
        {
            entries.push(Clip::Image(id.to_string_lossy()));
        } else if content.Contains(&format).unwrap_or(false)
            && let Ok(text) = content.GetTextAsync().and_then(|op| op.join())
            && text.len() <= 65536
        {
            entries.push(Clip::Text(text.to_string_lossy()));
        }
    }
    Ok(entries)
}

// Resolve by stable ID, never by a row that may have moved since the query.
fn find_image(history: &ClipboardHistoryItemsResult, id: &str) -> Option<ClipboardHistoryItem> {
    let items = history.Items().ok()?;
    items
        .into_iter()
        .find(|item| item.Id().is_ok_and(|value| value == id))
}

pub fn thumbnail(id: &str) -> Option<Thumbnail> {
    fn decode(item: &ClipboardHistoryItem) -> Result<Option<Thumbnail>> {
        let reference = item.Content()?.GetBitmapAsync()?.join()?;
        let stream = reference.OpenReadAsync()?.join()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let (width, height) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 32_000_000 {
            return Ok(None);
        }
        let scale = f64::min(96.0 / f64::from(width.max(height)), 1.);
        let w = ((f64::from(width) * scale).round() as u32).max(1);
        let h = ((f64::from(height) * scale).round() as u32).max(1);
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(w)?;
        transform.SetScaledHeight(h)?;
        let bytes = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Straight,
                &transform,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?
            .DetachPixelData()?;
        Ok(
            image::RgbaImage::from_raw(w, h, bytes.to_vec()).map(|pixels| Thumbnail {
                width,
                height,
                pixels,
            }),
        )
    }
    let _runtime = Runtime::enter().ok()?;
    let history = Clipboard::GetHistoryItemsAsync().ok()?.join().ok()?;
    decode(&find_image(&history, id)?).ok()?
}

fn copy_text(text: &str) -> std::result::Result<(), String> {
    const FAILED: &str = "Couldn’t copy to clipboard.";
    let data = DataPackage::new().map_err(|_| FAILED)?;
    data.SetText(&HSTRING::from(text)).map_err(|_| FAILED)?;
    Clipboard::SetContent(&data)
        .and_then(|_| Clipboard::Flush())
        .map_err(|_| FAILED.into())
}

// GPUI runs this future on the foreground OLE thread. Await image lookup
// without blocking the window message pump or moving the write to a worker.
pub async fn copy(clip: &Clip) -> std::result::Result<(), String> {
    const FAILED: &str = "Couldn’t copy. Press Ctrl+R to refresh.";
    match clip {
        Clip::Text(text) => copy_text(text).map_err(|_| FAILED.into()),
        Clip::Image(id) => {
            let history = Clipboard::GetHistoryItemsAsync()
                .map_err(|_| FAILED)?
                .await
                .map_err(|_| FAILED)?;
            let item = find_image(&history, id).ok_or(FAILED)?;
            match Clipboard::SetHistoryItemAsContent(&item) {
                Ok(SetHistoryItemAsContentStatus::Success) => Ok(()),
                _ => Err(FAILED.into()),
            }
        }
    }
}
