#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod model;
mod scanner;

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod i18n;
#[cfg(windows)]
mod shell;
#[cfg(windows)]
mod store;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod tree;
#[cfg(windows)]
mod ui_kit;

fn main() {
    #[cfg(windows)]
    app::run();
    #[cfg(not(windows))]
    eprintln!("1P CanDel 은 Windows 에서만 실행됩니다. / 1P CanDel runs on Windows only.");
}
