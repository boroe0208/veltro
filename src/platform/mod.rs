pub mod applications;
mod icons;
pub mod shell;
pub use icons::IconLoader;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, ERROR_HOTKEY_ALREADY_REGISTERED, GetLastError,
            HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
        },
        Graphics::Gdi::{
            ClientToScreen, CreateRoundRectRgn, DeleteObject, GetMonitorInfoW,
            MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, SetWindowRgn,
        },
        System::Threading::CreateMutexW,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, SetFocus, UnregisterHotKey,
                VK_SPACE,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GetClientRect, GetForegroundWindow, GetWindowRect, HWND_TOPMOST, IsWindowVisible,
                MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW, SW_HIDE, SW_SHOW,
                SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
                ShowWindow, ShowWindowAsync, WINDOWPOS, WM_DPICHANGED, WM_HOTKEY, WM_NCDESTROY,
                WM_SIZE, WM_WINDOWPOSCHANGING,
            },
        },
    },
    core::{HRESULT, HSTRING, Result, w},
};

pub struct Instance(HANDLE);

impl Instance {
    pub fn acquire() -> Result<Option<Self>> {
        // Keep the named handle alive for the entire GPUI event loop.
        unsafe {
            let instance = Self(CreateMutexW(None, false, w!("Local\\WinLaunch.Instance"))?);
            Ok((GetLastError() != ERROR_ALREADY_EXISTS).then_some(instance))
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn appearance_path() -> std::io::Result<std::path::PathBuf> {
    shell::known_folder(&windows::Win32::UI::Shell::FOLDERID_RoamingAppData)
        .map(|root| root.join("WinLaunch/appearance.toml"))
        .ok_or_else(|| std::io::Error::other("Could not locate AppData"))
}

pub fn alert(message: &str) {
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            w!("WinLaunch"),
            MB_ICONERROR | MB_OK,
        );
    }
}

fn hwnd(window: &impl HasWindowHandle) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as _)),
        _ => None,
    }
}

pub fn hide(window: &impl HasWindowHandle) {
    if let Some(hwnd) = hwnd(window) {
        // Defer native messages until GPUI has released its mutable window borrow.
        unsafe {
            let _ = ShowWindowAsync(hwnd, SW_HIDE);
        }
    }
}

const HOTKEY: i32 = 1;

pub enum Hotkey {
    Default,
    Fallback,
}

pub fn fallback_notice() {
    unsafe {
        MessageBoxW(
            None,
            w!(
                "Alt+Space is in use. Press Ctrl+Alt+Space to open WinLaunch this session.\n\nTo use Alt+Space, free the shortcut and restart WinLaunch. Press Ctrl+Q in WinLaunch to quit."
            ),
            w!("WinLaunch"),
            MB_ICONINFORMATION | MB_OK,
        );
    }
}

pub fn install_hotkey(window: &impl HasWindowHandle) -> std::io::Result<Hotkey> {
    let hwnd = hwnd(window).ok_or_else(|| std::io::Error::other("Missing Win32 window handle"))?;
    // The subclass lives with this HWND and never borrows GPUI state.
    unsafe {
        if !SetWindowSubclass(hwnd, Some(messages), HOTKEY as usize, 0).as_bool() {
            return Err(std::io::Error::other("Could not attach the hotkey handler"));
        }
        clip_popup(hwnd);
        let register =
            |mods| RegisterHotKey(Some(hwnd), HOTKEY, mods | MOD_NOREPEAT, VK_SPACE.0.into());
        match register(MOD_ALT) {
            Ok(()) => Ok(Hotkey::Default),
            Err(err) if err.code() == HRESULT::from_win32(ERROR_HOTKEY_ALREADY_REGISTERED.0) => {
                register(MOD_ALT | MOD_CONTROL).map_err(|err| {
                    std::io::Error::other(format!(
                        "Alt+Space is in use and Ctrl+Alt+Space could not be registered.\n{err}"
                    ))
                })?;
                Ok(Hotkey::Fallback)
            }
            Err(err) => Err(std::io::Error::other(err)),
        }
    }
}

unsafe extern "system" fn messages(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if message == WM_HOTKEY && wp.0 == HOTKEY as usize {
            if IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_HIDE);
            } else {
                position(hwnd);
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(Some(hwnd));
            }
            return LRESULT(0);
        }
        if message == WM_NCDESTROY {
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY);
            let _ = RemoveWindowSubclass(hwnd, Some(messages), id);
        }
        if message == WM_WINDOWPOSCHANGING && IsWindowVisible(hwnd).as_bool() {
            // GPUI resizes with SWP_NOMOVE. Center a width change in the same
            // native operation, leaving the search bar at its existing height.
            let pos = &mut *(lp.0 as *mut WINDOWPOS);
            let mut rect = RECT::default();
            if pos.flags.contains(SWP_NOMOVE)
                && !pos.flags.contains(SWP_NOSIZE)
                && GetWindowRect(hwnd, &mut rect).is_ok()
                && pos.cx != rect.right - rect.left
                && let Some(work) = work_area(hwnd)
            {
                pos.x = work.left + (work.right - work.left - pos.cx) / 2;
                pos.y = rect.top;
                pos.flags &= !SWP_NOMOVE;
            }
        }
        let result = DefSubclassProc(hwnd, message, wp, lp);
        if matches!(message, WM_SIZE | WM_DPICHANGED) {
            clip_popup(hwnd);
        }
        result
    }
}

fn clip_popup(hwnd: HWND) {
    // GPUI's client area can be inset from the native frame. Window regions
    // use physical pixels relative to the outer window, including that frame.
    unsafe {
        let mut outer = RECT::default();
        let mut client = RECT::default();
        let mut origin = POINT::default();
        if GetWindowRect(hwnd, &mut outer).is_err()
            || GetClientRect(hwnd, &mut client).is_err()
            || !ClientToScreen(hwnd, &mut origin).as_bool()
            || client.right <= 0
            || client.bottom <= 0
        {
            return;
        }
        let x = origin.x - outer.left;
        let y = origin.y - outer.top;
        let diameter = ((30 * GetDpiForWindow(hwnd) + 48) / 96) as i32;
        let region = CreateRoundRectRgn(
            x,
            y,
            x + client.right + 1,
            y + client.bottom + 1,
            diameter,
            diameter,
        );
        // Windows takes ownership only if the region was applied.
        if !region.is_invalid() && SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
}

fn work_area(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info)
            .as_bool()
            .then_some(info.rcWork)
    }
}

pub fn available_width(window: &impl HasWindowHandle) -> Option<usize> {
    let hwnd = hwnd(window)?;
    let work = work_area(hwnd)?;
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    // Reserve a small margin on either side, in logical pixels.
    let width = ((work.right - work.left) as usize * 96).checked_div(dpi as usize)?;
    Some(width.saturating_sub(32).max(1))
}

fn position(hwnd: HWND) {
    unsafe {
        let Some(work) = work_area(GetForegroundWindow()) else {
            return;
        };
        // GPUI owns client sizing and handles WM_DPICHANGED synchronously.
        // Recenter once if moving between displays changed the outer size.
        let mut rect = RECT::default();
        for _ in 0..2 {
            if GetWindowRect(hwnd, &mut rect).is_err() {
                return;
            }
            let x = work.left + (work.right - work.left - (rect.right - rect.left)) / 2;
            let y = work.top + (work.bottom - work.top - (rect.bottom - rect.top)) / 3;
            if (rect.left, rect.top) == (x, y) {
                break;
            }
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE,
            );
        }
    }
}
