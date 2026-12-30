//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod apps;
pub mod audio;
pub mod band;
pub mod banner;
pub mod clipboard;
mod copies;
pub mod downloads;
pub mod drives;
pub mod files;
pub mod image;
pub mod keys;
pub mod media;
pub mod net;
pub mod notify;
mod osd;
pub mod phone;
pub mod power;
pub mod privacy;
pub mod quiet;
pub mod settings;
pub mod sqlite;
pub mod stats;
pub mod taskbar;
pub mod tray;
pub mod util;
pub mod wallpaper;
mod watch;
pub mod web;
pub mod wins;
pub mod wnf;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};
