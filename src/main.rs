#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(windows, target_os = "linux"))]
mod app;
mod calc;
#[cfg(any(windows, target_os = "linux"))]
mod platform;
mod search;
#[cfg(any(windows, target_os = "linux"))]
mod ui;

#[cfg(not(all(
    any(target_os = "windows", target_os = "linux"),
    target_arch = "x86_64"
)))]
fn main() {
    compile_error!("Veltro requires Windows x64 or Linux x64.");
}

#[cfg(all(
    any(target_os = "windows", target_os = "linux"),
    target_arch = "x86_64"
))]
fn main() {
    if let Err(error) = app::run() {
        platform::alert(&format!("Could not start Veltro.\n\n{error:#}"));
    }
}
