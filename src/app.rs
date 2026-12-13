#[cfg(windows)]
use std::rc::Rc;
use std::sync::mpsc::Receiver;

use gpui::{
    AppContext, Application, AsyncApp, Bounds, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, px, size,
};
#[cfg(windows)]
use gpui_platform_windows::WindowsPlatform;

use crate::{
    platform,
    search::Index,
    ui::{self, Launcher},
};

pub fn run() -> gpui::Result<()> {
    let Some(_instance) = platform::Instance::acquire()? else {
        return Ok(());
    };
    // GPUI must initialize the UI thread's OLE apartment before Shell workers start.
    #[cfg(windows)]
    let platform = Rc::new(WindowsPlatform::new(false)?);
    // Overlap initial app discovery with GPU and window setup.
    let (startup_tx, startup_rx) = std::sync::mpsc::sync_channel(1);
    let startup_index = std::thread::Builder::new()
        .name("veltro-startup-index".into())
        .spawn(move || {
            let _ = startup_tx.send(platform::applications::discover().map(Index::new));
        })
        .ok()
        .map(|_| startup_rx);
    let saved = ui::Appearance::load();

    #[cfg(target_os = "linux")]
    let platform = gpui_platform_linux::current_platform(false);
    Application::with_platform(platform).run(move |cx| {
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.spawn(async move |cx| {
            if let Err(error) = open(cx, saved, startup_index).await {
                platform::alert(&format!("Could not open Veltro.\n\n{error:#}"));
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    Ok(())
}

async fn open(
    cx: &mut AsyncApp,
    saved: std::io::Result<ui::Appearance>,
    startup_index: Option<Receiver<Result<Index, String>>>,
) -> gpui::Result<()> {
    // Use the saved width for GPUI’s initial placement and the first native resize.
    let width = saved.as_ref().copied().unwrap_or_default().width;
    let bounds =
        cx.update(|cx| Bounds::centered(None, size(px(width as f32), px(ui::COMPACT_HEIGHT)), cx));
    let handle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                window_background: WindowBackgroundAppearance::Opaque,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                focus: cfg!(target_os = "linux"),
                show: cfg!(target_os = "linux"),
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title("Veltro");
                cx.new(|cx| Launcher::new(window, cx, saved, startup_index))
            },
        )
        .await?;

    let hotkey = handle.update(cx, |_, window, _| {
        // The Windows backend defers a hidden window's initial placement
        // until GPUI activation. Our hotkey shows it directly through Win32.
        window.resize(bounds.size);
        platform::install_hotkey(window)
    })??;
    if matches!(hotkey, platform::Hotkey::Fallback) {
        platform::fallback_notice();
    }

    Ok(())
}
