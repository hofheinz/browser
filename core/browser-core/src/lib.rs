//! Platform-neutral core of the browser.
//!
//! Nothing in this crate knows about Android. A desktop client is expected to use it unchanged.

pub mod host;
pub mod records;
pub mod rules;
pub mod store;
pub mod switches;
pub mod trusted;
