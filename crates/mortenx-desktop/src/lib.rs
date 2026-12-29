#![recursion_limit = "1024"]
//! mortenx-desktop: native desktop agent app built on gpui-kit and the mortenx harness.

pub mod bridge;
pub mod i18n;
pub mod types;

pub use bridge::{Bridge, WorkerCommand, WorkerEvent};

/// Re-export of the UI entry point (implemented in app.rs).
pub mod app;
