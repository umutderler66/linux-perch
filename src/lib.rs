//! linux-perch: Pure-Rust Dynamic Island and optional glass dock for Linux.

pub mod animation;
pub mod app;
pub mod config;
pub mod dock;
pub mod events;
pub mod geometry;
pub mod i18n;
pub mod panels;
pub mod platform;
pub mod popups;
pub mod shots;
pub mod storage;
pub mod ui;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
