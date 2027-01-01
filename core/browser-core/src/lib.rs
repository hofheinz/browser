//! Platform-neutral core of the browser.
//!
//! Nothing in this crate knows about Android. A desktop client is expected to use it unchanged.

pub mod api;
pub mod bookmark_text;
pub mod bookmarks;
pub mod calendar;
pub mod engine;
pub mod files;
pub mod filters;
pub mod host;
pub mod lists;
pub mod policy;
pub mod records;
pub mod rules;
pub mod sharing;
pub mod storage;
pub mod store;
pub mod switches;
pub mod sync;
pub mod trusted;
pub mod vault;
pub mod webdav;
