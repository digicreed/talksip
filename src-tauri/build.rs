use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_pjsip)");
    link_pjsip();
    tauri_build::build()
}

/// Builds the C shim and links PJSIP when an install is present, and sets
/// `cfg(has_pjsip)`. Without one the app falls back to the mock engine.
fn link_pjsip() {
    println!("cargo::rerun-if-env-changed=PJSIP_DIR");
    println!("cargo::rerun-if-changed=shim/talksip_pj.c");
    println!("cargo::rerun-if-changed=shim/talksip_pj.h");

    let prefix = env::var_os("PJSIP_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new("../third_party/pjsip-install").to_path_buf());
    let pc_file = prefix.join("lib/pkgconfig/libpjproject.pc");
    println!("cargo::rerun-if-changed={}", pc_file.display());

    let Ok(pc) = fs::read_to_string(&pc_file) else {
        println!(
            "cargo::warning=PJSIP not found at {}; building with the mock SIP engine. \
             Run scripts/build-pjsip.ps1 or set PJSIP_DIR.",
            prefix.display()
        );
        return;
    };

    let libdir = prefix.join("lib");
    let expand = |value: &str| {
        value
            .replace("${libdir}", &libdir.to_string_lossy())
            .replace("${includedir}", &prefix.join("include").to_string_lossy())
    };
    let flags = |key: &str| -> Vec<String> {
        pc.lines()
            .find_map(|line| line.strip_prefix(key))
            .map(|rest| rest.split_whitespace().map(expand).collect())
            .unwrap_or_default()
    };

    let mut shim = cc::Build::new();
    shim.file("shim/talksip_pj.c").warnings(false);
    for flag in flags("Cflags:") {
        if let Some(dir) = flag.strip_prefix("-I") {
            shim.include(dir);
        } else if let Some(define) = flag.strip_prefix("-D") {
            match define.split_once('=') {
                Some((name, value)) => shim.define(name, value),
                None => shim.define(define, None),
            };
        }
    }
    shim.compile("talksip_pj");

    // Libraries found in PJSIP's own directories are linked statically; the
    // rest (ws2_32, winmm, secur32, ...) are Windows system libraries.
    let link_flags: Vec<String> = flags("Libs:")
        .into_iter()
        .chain(flags("Libs.private:"))
        .collect();
    let search_dirs: Vec<&str> = link_flags
        .iter()
        .filter_map(|flag| flag.strip_prefix("-L"))
        .collect();
    for dir in &search_dirs {
        println!("cargo::rustc-link-search=native={dir}");
    }
    for lib in link_flags.iter().filter_map(|flag| flag.strip_prefix("-l")) {
        let bundled = search_dirs
            .iter()
            .any(|dir| Path::new(dir).join(format!("{lib}.lib")).exists());
        let kind = if bundled { "static" } else { "dylib" };
        println!("cargo::rustc-link-lib={kind}={lib}");
    }

    println!("cargo::rustc-cfg=has_pjsip");
}
