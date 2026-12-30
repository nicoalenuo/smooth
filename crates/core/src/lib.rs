//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod activity;
pub mod arrivals;
pub mod calc;
pub mod catalog;
pub mod config;
pub mod date;
pub mod downloads;
pub mod edit;
pub mod feeds;
pub mod i18n;
pub mod layout;
pub mod phone;
pub mod quickadd;
pub mod removal;
pub mod search;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;
pub mod usage;

pub use smooth_shapes::{color, geom, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "Smooth";
