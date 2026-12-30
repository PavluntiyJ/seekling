//! The window of Seekling. It is a port of `src/app`, which is written in Blood.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod indexer;
#[cfg(windows)]
mod menus;
#[cfg(windows)]
mod names;
#[cfg(windows)]
mod rows;
#[cfg(windows)]
mod save;
#[cfg(windows)]
mod search;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod shared;
#[cfg(windows)]
mod start;
#[cfg(windows)]
mod tasks;
#[cfg(all(windows, test))]
mod tests;
#[cfg(windows)]
mod text;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    app::run()
}

/// Linux has a window of its own, in `src/qt`.
#[cfg(not(windows))]
fn main() {}
