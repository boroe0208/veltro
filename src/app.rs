#[cfg(windows)]
use std::rc::Rc;

use gpui::{
    AppContext, Application, AsyncApp, Bounds, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, px, size,
};
#[cfg(windows)]
use gpui_platform_windows::WindowsPlatform;

use crate::{
    platform,
    ui::{self, Launcher},
};

pub fn run() -> gpui::Result<()> {
    let Some(_instance) = platform::Instance::acquire()? else {
        return Ok(());
    };
    #[cfg(windows)]
    let platform = Rc::new(WindowsPlatform::new(false)?);
    #[cfg(target_os = "linux")]
    let platform = gpui_platform_linux::current_platform(false);
    Application::with_platform(platform).run(|cx| {
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.spawn(async move |cx| {
            if let Err(error) = open(cx).await {
                platform::alert(&format!("Could not open Veltro.\n\n{error:#}"));
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    Ok(())
}

async fn open(cx: &mut AsyncApp) -> gpui::Result<()> {
    // Use the saved width for GPUI’s initial placement and the first native resize.
    let saved = cx.background_spawn(async { ui::Appearance::load() }).await;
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
                cx.new(|cx| Launcher::new(window, cx, saved))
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
