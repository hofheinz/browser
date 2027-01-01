//! Compiles the C++ layer for Qt and finds Qt with pkg-config.

use std::env;
use std::process::Command;

const QT: &str = "Qt6WebEngineWidgets";
const QT_PACKAGE: &str = "qt6-qtwebengine-dev";

fn pkg_config(what: &str, library: &str, package: &str) -> Vec<String> {
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    let program = env::var("PKG_CONFIG").unwrap_or("pkg-config".into());
    let output = Command::new(&program).args([what, library]).output();
    let output = output.unwrap_or_else(|e| panic!("cannot run {program}: {e}"));
    if !output.status.success() {
        panic!("{library} for developers is missing (Alpine: {package}):\n{}", String::from_utf8_lossy(&output.stderr));
    }
    String::from_utf8_lossy(&output.stdout).split_whitespace().map(str::to_string).collect()
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Without it, the crate `curl` would compile a copy of its own, which nobody would update.
    pkg_config("--libs", "libcurl", "curl-dev");
    if env::var_os("CARGO_FEATURE_QT").is_none() {
        return;
    }
    println!("cargo:rerun-if-changed=src/backend/qt/shim.cpp");
    println!("cargo:rerun-if-changed=src/backend/qt/shim.h");
    let mut build = cc::Build::new();
    build.cpp(true).std("c++20").pic(true).warnings(true).file("src/backend/qt/shim.cpp");
    for flag in pkg_config("--cflags", QT, QT_PACKAGE) {
        // The headers of Qt are not ours to warn about.
        match flag.strip_prefix("-I") {
            Some(path) => build.flag("-isystem").flag(path),
            None => build.flag(&flag),
        };
    }
    build.compile("shim");
    for flag in pkg_config("--libs", QT, QT_PACKAGE) {
        if let Some(path) = flag.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={path}");
        } else if let Some(name) = flag.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={name}");
        }
    }
}
