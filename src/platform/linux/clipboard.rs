//! The Linux launcher exits when dismissed. CopyQ owns the clipboard after we exit.
use crate::platform::{Clip, Thumbnail};
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub const HINT: &str = "Type cl to browse CopyQ history";

#[derive(Clone, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(test, derive(Default))]
pub struct ImageKey {
    row: usize,
    hash: String,
}

pub fn history() -> Result<Vec<Clip>, &'static str> {
    // Only fixed code goes into the script. JSON preserves newlines, quotes and tabs.
    let script = r#"
        var clips = [];
        var count = Math.min(25, size());
        for (var i = 0; i < count; ++i) {
            if (str(read('?', i)).split(String.fromCharCode(10)).indexOf('image/png') >= 0) {
                var png = read('image/png', i);
                if (png.length > 0 && png.length <= 16777216)
                    clips.push({Image: {row: i, hash: str(sha256sum(png))}});
            } else {
                var text = str(read('text/plain', i));
                if (text.length > 0 && text.length <= 65536) clips.push({Text: text});
            }
        }
        JSON.stringify(clips)
    "#;
    let output = Command::new("copyq")
        .args(["eval", script])
        .output()
        .map_err(|_| "Install and start CopyQ to browse clipboard history.")?;
    if !output.status.success() {
        return Err("Start CopyQ to browse clipboard history.");
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Couldn’t read CopyQ history.")
}

// Check the bytes again before previewing or copying. CopyQ row numbers can change.
fn image(key: &ImageKey, action: &str) -> Option<Vec<u8>> {
    let script = r#"
        var data = read('image/png', Number(str(arguments[1])));
        if (data.length > 16777216 || str(sha256sum(data)) !== str(arguments[2])) fail();
        if (str(arguments[3]) === 'copy') copy('image/png', data);
        else print(data);
    "#;
    let output = Command::new("copyq")
        .args(["eval", script, &key.row.to_string(), &key.hash, action])
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

pub fn thumbnail(key: &ImageKey) -> Option<Thumbnail> {
    let data = image(key, "preview")?;
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let mut pixels = decoded.thumbnail(96, 96).into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Thumbnail {
        width: decoded.width(),
        height: decoded.height(),
        pixels,
    })
}

fn pipe_to_command(program: &str, args: &[&str], text: &str) -> bool {
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let written = child
        .stdin
        .take()
        .is_some_and(|mut stdin| stdin.write_all(text.as_bytes()).is_ok());
    // Dropping stdin closes the pipe so clipboard helpers can fork and exit cleanly.
    child.wait().is_ok_and(|status| status.success()) && written
}

fn copy_text(text: &str) -> Result<(), String> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        && pipe_to_command("wl-copy", &[], text)
    {
        return Ok(());
    }
    for (program, args) in [
        ("copyq", &["copy", "-"][..]),
        ("xclip", &["-selection", "clipboard"][..]),
        ("xsel", &["--clipboard", "--input"][..]),
    ] {
        if pipe_to_command(program, args, text) {
            return Ok(());
        }
    }
    Err("Install wl-copy, CopyQ, xclip, or xsel to persist copied text.".into())
}

pub fn copy(clip: &Clip) -> Result<(), String> {
    const FAILED: &str = "Couldn’t copy. Press Ctrl+R to refresh.";
    match clip {
        Clip::Image(key) => image(key, "copy").map(|_| ()).ok_or_else(|| FAILED.into()),
        Clip::Text(text) => copy_text(text),
    }
}
