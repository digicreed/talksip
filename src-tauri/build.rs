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
    // The linker is handed these paths as they are, wherever it runs from.
    // (Left alone on Windows, where the full form is a `\\?\` path.)
    let prefix = match fs::canonicalize(&prefix) {
        Ok(full) if env::var("CARGO_CFG_WINDOWS").is_err() => full,
        _ => prefix,
    };
    let pc_file = prefix.join("lib/pkgconfig/libpjproject.pc");
    println!("cargo::rerun-if-changed={}", pc_file.display());

    let Ok(pc) = fs::read_to_string(&pc_file) else {
        println!(
            "cargo::warning=PJSIP not found at {}; building with the mock SIP engine. \
             Run scripts/build-pjsip.ps1 (Windows) or scripts/build-pjsip.sh \
             (Linux, macOS), or set PJSIP_DIR.",
            prefix.display()
        );
        return;
    };

    let libdir = prefix.join("lib");
    let expand = |value: &str| {
        value
            .replace("${libdir}", &libdir.to_string_lossy())
            .replace("${includedir}", &prefix.join("include").to_string_lossy())
            .replace("${exec_prefix}", &prefix.to_string_lossy())
            .replace("${prefix}", &prefix.to_string_lossy())
    };
    let flags = |key: &str| -> Vec<String> {
        pc.lines()
            .find_map(|line| line.strip_prefix(key))
            .map(|rest| split_flags(&expand(rest)))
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

    let link_flags: Vec<String> = flags("Libs:")
        .into_iter()
        .chain(flags("Libs.private:"))
        .collect();
    if env::var("CARGO_CFG_WINDOWS").is_ok() {
        link_windows(&link_flags);
    } else {
        link_unix(&link_flags);
    }

    println!("cargo::rustc-cfg=has_pjsip");
}

/// Splits a pkg-config line into flags. A path with spaces is quoted there.
fn split_flags(line: &str) -> Vec<String> {
    let mut flags = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    flags.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        flags.push(current);
    }
    flags
}

/// Libraries found in PJSIP's own directories are linked statically; the
/// rest (ws2_32, winmm, secur32, ...) are Windows system libraries.
fn link_windows(link_flags: &[String]) {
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
}

/// On Linux and macOS the flags go to the linker as PJSIP wrote them, after
/// the shim that needs them: `-l` picks the static PJSIP and Opus archives
/// (nothing else is installed beside them) and the shared system libraries
/// (ALSA and GnuTLS on Linux), and `-framework` the macOS ones. GNU ld
/// reads archives once and in order, and PJSIP's libraries refer to each
/// other, so there they are grouped.
fn link_unix(link_flags: &[String]) {
    let group = env::var("CARGO_CFG_TARGET_VENDOR").is_ok_and(|vendor| vendor != "apple");
    if group {
        println!("cargo::rustc-link-arg=-Wl,--start-group");
    }
    for flag in link_flags {
        println!("cargo::rustc-link-arg={flag}");
    }
    if group {
        println!("cargo::rustc-link-arg=-Wl,--end-group");
    } else {
        link_clang_runtime();
    }
}

/// PJSIP's Objective-C code asks which macOS it is running on (`@available`),
/// through a helper in the compiler's own runtime library. Rust links
/// without the compiler's default libraries, so it is named here.
fn link_clang_runtime() {
    let resource_dir = std::process::Command::new("clang")
        .arg("-print-resource-dir")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string());
    let runtime = resource_dir.map(|dir| Path::new(&dir).join("lib/darwin/libclang_rt.osx.a"));
    match runtime {
        Some(runtime) if runtime.exists() => {
            println!("cargo::rustc-link-arg={}", runtime.display());
        }
        _ => println!("cargo::warning=clang's runtime library was not found; linking may fail"),
    }
}
