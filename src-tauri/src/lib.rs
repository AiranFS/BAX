mod air;
mod app;
mod battle;
mod commands;
mod data_transfer;
#[cfg(windows)]
pub mod game_watch;
mod hotkeys;
mod local_export;
mod notices;
mod overlay;
mod placement;
mod replay_label_colors;
mod snap;
mod tray;
mod updater;
mod webview;
#[cfg(windows)]
mod win32;

pub use app::run;
