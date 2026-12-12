pub mod applications;
mod icons;
pub mod shell;
pub use icons::load_icon;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, ERROR_HOTKEY_ALREADY_REGISTERED, GetLastError,
            HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM,
        },
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        System::Threading::CreateMutexW,
        UI::{
            Input::KeyboardAndMouse::{
                MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, SetFocus, UnregisterHotKey,
                VK_SPACE,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GetForegroundWindow, GetWindowRect, HWND_TOPMOST, IsWindowVisible, MB_ICONERROR,
                MB_ICONINFORMATION, MB_OK, MessageBoxW, SW_HIDE, SW_SHOW, SWP_NOACTIVATE,
                SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindow, ShowWindowAsync,
                WM_HOTKEY, WM_NCDESTROY,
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
        DefSubclassProc(hwnd, message, wp, lp)
    }
}

fn position(hwnd: HWND) {
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        let work = info.rcWork;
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
