//! Detects the Microsoft Store build. The Store version is the same program
//! in an MSIX package: Windows then owns updates, the startup entry and the
//! link handlers, so the app must leave those alone.

/// True when running from an MSIX package.
#[cfg(windows)]
pub fn is_packaged() -> bool {
    const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentPackageFullName(length: *mut u32, name: *mut u16) -> i32;
    }
    let mut length = 0u32;
    // With no buffer this reports the size needed when there is a package,
    // and APPMODEL_ERROR_NO_PACKAGE otherwise.
    unsafe {
        GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) == ERROR_INSUFFICIENT_BUFFER
    }
}

#[cfg(not(windows))]
pub fn is_packaged() -> bool {
    false
}

/// Whether this copy came from the Microsoft Store.
#[tauri::command]
pub fn is_store_app() -> bool {
    is_packaged()
}

#[cfg(test)]
mod tests {
    #[test]
    fn tests_do_not_run_packaged() {
        assert!(!super::is_packaged());
    }
}
