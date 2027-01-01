//! The name of the browser is in the file NAME, which the Android app uses as well. The environment
//! variable `BROWSER_NAME` replaces it.

use std::{env, fs};

fn main() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../NAME");
    println!("cargo::rerun-if-changed={file}");
    println!("cargo::rerun-if-env-changed=BROWSER_NAME");
    let name = env::var("BROWSER_NAME").ok().filter(|n| !n.is_empty());
    let name = name.unwrap_or_else(|| fs::read_to_string(file).unwrap_or_else(|e| panic!("{file}: {e}")));
    let name = name.trim();
    let valid = name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ');
    assert!(valid, "the name must consist of letters, digits and spaces: \"{name}\"");
    println!("cargo::rustc-env=TITLE={name}");
    println!("cargo::rustc-env=PROGRAM={}", name.to_ascii_lowercase().replace(' ', "-"));
}
