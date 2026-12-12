#![windows_subsystem = "windows"]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod platform;
mod search;
#[cfg(windows)]
mod ui;

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
fn main() {
    compile_error!("WinLaunch requires Windows x64. Use the x86_64-pc-windows-msvc target.");
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
fn main() {
    if let Err(error) = app::run() {
        platform::alert(&format!("Could not start WinLaunch.\n\n{error:#}"));
    }
}
