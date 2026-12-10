//! Click-to-call: turning `tel:`, `callto:` and `sip:` links into something
//! to dial, and registering Talk SIP with the system as a handler for them.
//!
//! How a link reaches the app differs: Windows and Linux start it with the
//! link as an argument (a second copy hands it to the running one), macOS
//! sends the running app an "open URL" event. How the app becomes the
//! handler differs too: the registry on Windows, `mimeapps.list` on Linux,
//! Launch Services on macOS.

/// The link types Talk SIP can open.
#[cfg_attr(not(any(windows, target_os = "linux", test)), allow(dead_code))]
const SCHEMES: [&str; 4] = ["tel", "callto", "sip", "sips"];

/// Extracts what to dial from a link passed on the command line. Links come
/// from web pages, so anything but digits and plain address characters is
/// dropped or refused. Returns `None` for ordinary arguments.
pub fn parse_dial_link(arg: &str) -> Option<String> {
    let (scheme, rest) = arg.trim().split_once(':')?;
    let rest = percent_decode(rest.trim_start_matches('/'));
    match scheme.to_ascii_lowercase().as_str() {
        "tel" | "callto" => {
            // Parameters such as ";ext=12" are not part of the number.
            let number: String = rest
                .split(';')
                .next()?
                .chars()
                .filter(|c| c.is_ascii_digit() || "+*#".contains(*c))
                .collect();
            (!number.is_empty()).then_some(number)
        }
        "sip" | "sips" => {
            let address = rest.split([';', '?']).next()?;
            let plain = address
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "@.-_+:*#".contains(c));
            (plain && !address.is_empty() && address.len() <= 128).then(|| address.to_string())
        }
        _ => None,
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(windows)]
mod registry {
    use std::io;

    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    const PROG_ID: &str = "TalkSIP.Url";
    const APP_KEY: &str = r"Software\TalkSIP";
    use super::SCHEMES;

    /// The command Windows runs for a link: this executable with the link.
    fn command() -> io::Result<String> {
        Ok(format!("\"{}\" \"%1\"", std::env::current_exe()?.display()))
    }

    fn open_command(classes: &RegKey, name: &str) -> Option<String> {
        classes
            .open_subkey(format!(r"{name}\shell\open\command"))
            .and_then(|key| key.get_value::<String, _>(""))
            .ok()
    }

    fn write_handler(classes: &RegKey, name: &str, title: &str, command: &str) -> io::Result<()> {
        let (key, _) = classes.create_subkey(name)?;
        key.set_value("", &title)?;
        key.set_value("URL Protocol", &"")?;
        let (cmd, _) = key.create_subkey(r"shell\open\command")?;
        cmd.set_value("", &command)
    }

    pub fn is_registered() -> bool {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let Ok(classes) = hkcu.open_subkey(r"Software\Classes") else {
            return false;
        };
        command().is_ok_and(|ours| open_command(&classes, PROG_ID).as_deref() == Some(&ours))
    }

    /// Everything goes under the current user's own registry hive, so no
    /// administrator rights are needed and other users are unaffected.
    pub fn set_registered(enabled: bool) -> io::Result<()> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (classes, _) = hkcu.create_subkey(r"Software\Classes")?;
        let ours = command()?;

        if enabled {
            write_handler(&classes, PROG_ID, "URL:Talk SIP", &ours)?;
            // Lists Talk SIP under Windows' "Default apps" for these links.
            let (caps, _) = hkcu.create_subkey(format!(r"{APP_KEY}\Capabilities"))?;
            caps.set_value("ApplicationName", &"Talk SIP")?;
            caps.set_value("ApplicationDescription", &"SIP softphone by Talkloop")?;
            let (urls, _) = caps.create_subkey("URLAssociations")?;
            for scheme in SCHEMES {
                urls.set_value(scheme, &PROG_ID)?;
                // Take the link type directly only when no other program
                // has it; otherwise the user chooses in Windows settings.
                if open_command(&classes, scheme).is_none_or(|current| current == ours) {
                    write_handler(&classes, scheme, &format!("URL:{scheme}"), &ours)?;
                }
            }
            let (apps, _) = hkcu.create_subkey(r"Software\RegisteredApplications")?;
            apps.set_value("Talk SIP", &format!(r"{APP_KEY}\Capabilities"))
        } else {
            for scheme in SCHEMES {
                if open_command(&classes, scheme).as_deref() == Some(&ours) {
                    let _ = classes.delete_subkey_all(scheme);
                }
            }
            let _ = classes.delete_subkey_all(PROG_ID);
            let _ = hkcu.delete_subkey_all(APP_KEY);
            if let Ok(apps) = hkcu.open_subkey_with_flags(
                r"Software\RegisteredApplications",
                winreg::enums::KEY_SET_VALUE,
            ) {
                let _ = apps.delete_value("Talk SIP");
            }
            Ok(())
        }
    }
}

/// The part of Linux link handling that is plain text editing, kept apart
/// so it is tested on every system.
#[cfg(any(target_os = "linux", test))]
mod mimeapps {
    use super::SCHEMES;

    const SECTION: &str = "[Default Applications]";

    fn key(scheme: &str) -> String {
        format!("x-scheme-handler/{scheme}")
    }

    /// The default application for each key in `[Default Applications]`.
    fn defaults(list: &str) -> impl Iterator<Item = (&str, &str)> {
        let mut inside = false;
        list.lines().filter_map(move |line| {
            let line = line.trim();
            if line.starts_with('[') {
                inside = line == SECTION;
                return None;
            }
            let (name, value) = line.split_once('=')?;
            // The value is a list; the first entry is the one used.
            let first = value.split(';').next().unwrap_or("").trim();
            inside.then_some((name.trim(), first))
        })
    }

    /// True when `desktop` is the default for every link type.
    pub fn is_default(list: &str, desktop: &str) -> bool {
        SCHEMES.iter().all(|scheme| {
            let key = key(scheme);
            defaults(list).any(|(name, value)| name == key && value == desktop)
        })
    }

    /// `list` with `desktop` made the default for the link types, or with
    /// its entries for them removed. Everything else is kept as it was.
    pub fn with_default(list: &str, desktop: &str, enabled: bool) -> String {
        let keys: Vec<String> = SCHEMES.iter().map(|scheme| key(scheme)).collect();
        let mut out: Vec<String> = Vec::new();
        let mut inside = false;
        let mut found_section = false;
        for line in list.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                inside = trimmed == SECTION;
                out.push(line.to_string());
                if inside && !found_section {
                    found_section = true;
                    if enabled {
                        out.extend(keys.iter().map(|key| format!("{key}={desktop}")));
                    }
                }
                continue;
            }
            let ours = inside
                && trimmed.split_once('=').is_some_and(|(name, value)| {
                    keys.iter().any(|key| key == name.trim())
                        && (enabled || value.split(';').next().unwrap_or("").trim() == desktop)
                });
            if !ours {
                out.push(line.to_string());
            }
        }
        if enabled && !found_section {
            if out.last().is_some_and(|line| !line.trim().is_empty()) {
                out.push(String::new());
            }
            out.push(SECTION.to_string());
            out.extend(keys.iter().map(|key| format!("{key}={desktop}")));
        }
        let mut text = out.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        text
    }
}

/// Linux: the default handler for a link type is a line in the user's
/// `mimeapps.list` naming a `.desktop` file. The .deb installs one; a bare
/// AppImage has none, so one is written for it in the user's own folder.
#[cfg(target_os = "linux")]
mod desktop {
    use std::path::PathBuf;
    use std::{env, fs, io};

    use super::{SCHEMES, mimeapps};

    /// Used when no installed entry is found.
    const OWN_ENTRY: &str = "talksip.desktop";

    fn home() -> Option<PathBuf> {
        env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    }

    fn xdg_dir(var: &str, fallback: &str) -> Option<PathBuf> {
        env::var_os(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| home().map(|home| home.join(fallback)))
    }

    fn mimeapps_file() -> Option<PathBuf> {
        Some(xdg_dir("XDG_CONFIG_HOME", ".config")?.join("mimeapps.list"))
    }

    fn user_applications() -> Option<PathBuf> {
        Some(xdg_dir("XDG_DATA_HOME", ".local/share")?.join("applications"))
    }

    /// An installed entry that starts Talk SIP and declares the link types.
    fn installed_entry() -> Option<String> {
        let system = env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|dirs| !dirs.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let dirs = user_applications().into_iter().chain(
            system
                .split(':')
                .map(|dir| PathBuf::from(dir).join("applications")),
        );
        for dir in dirs {
            for name in ["Talk SIP.desktop", OWN_ENTRY] {
                let handles_links = fs::read_to_string(dir.join(name))
                    .is_ok_and(|text| text.contains("x-scheme-handler/tel"));
                if handles_links {
                    return Some(name.to_string());
                }
            }
        }
        None
    }

    /// Writes an entry for this copy: the AppImage file when running from
    /// one, since the program inside it moves at every start.
    fn write_own_entry() -> io::Result<String> {
        let exe = match env::var_os("APPIMAGE") {
            Some(appimage) => PathBuf::from(appimage),
            None => env::current_exe()?,
        };
        let dir = user_applications().ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(&dir)?;
        let types: String = SCHEMES
            .iter()
            .map(|scheme| format!("x-scheme-handler/{scheme};"))
            .collect();
        let exe = exe
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Talk SIP\n\
             Comment=SIP softphone by Talkloop\nExec=\"{exe}\" %u\nIcon=talksip\n\
             Terminal=false\nCategories=Network;Telephony;\nMimeType={types}\n"
        );
        fs::write(dir.join(OWN_ENTRY), entry)?;
        // Refreshes the menu's cache where the tool exists; not needed for
        // the links themselves.
        let _ = std::process::Command::new("update-desktop-database")
            .arg(&dir)
            .status();
        Ok(OWN_ENTRY.to_string())
    }

    pub fn is_registered() -> bool {
        let (Some(entry), Some(file)) = (installed_entry(), mimeapps_file()) else {
            return false;
        };
        fs::read_to_string(file).is_ok_and(|list| mimeapps::is_default(&list, &entry))
    }

    pub fn set_registered(enabled: bool) -> io::Result<()> {
        let file = mimeapps_file().ok_or(io::ErrorKind::NotFound)?;
        let list = match fs::read_to_string(&file) {
            Ok(list) => list,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let entry = match installed_entry() {
            Some(entry) => entry,
            None if enabled => write_own_entry()?,
            None => return Ok(()),
        };
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&file, mimeapps::with_default(&list, &entry, enabled))
    }
}

/// macOS: the app bundle's Info.plist declares the link types, and Launch
/// Services records which app is the default for each.
#[cfg(target_os = "macos")]
mod launch_services {
    use std::ffi::{CString, c_char, c_void};

    /// Must match `identifier` in tauri.conf.json.
    const BUNDLE_ID: &str = "us.talkloop.talksip";
    /// The two that matter; `callto` and `sips` follow when they are set.
    const CHECKED: [&str; 2] = ["tel", "sip"];
    const UTF8: u32 = 0x0800_0100;
    const CASE_INSENSITIVE: usize = 1;

    type CfString = *const c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(
            allocator: *const c_void,
            text: *const c_char,
            encoding: u32,
        ) -> CfString;
        fn CFStringCompare(a: CfString, b: CfString, options: usize) -> isize;
        fn CFRelease(object: *const c_void);
    }

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn LSCopyDefaultHandlerForURLScheme(scheme: CfString) -> CfString;
        fn LSSetDefaultHandlerForURLScheme(scheme: CfString, bundle_id: CfString) -> i32;
    }

    /// An owned CFString, released when dropped.
    struct Text(CfString);

    impl Text {
        fn new(text: &str) -> Option<Self> {
            let text = CString::new(text).ok()?;
            // SAFETY: `text` is a valid NUL-terminated UTF-8 string, and a
            // null allocator means the default one.
            let string =
                unsafe { CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), UTF8) };
            (!string.is_null()).then_some(Self(string))
        }
    }

    impl Drop for Text {
        fn drop(&mut self) {
            // SAFETY: the pointer is non-null and owned by this value.
            unsafe { CFRelease(self.0) }
        }
    }

    fn is_default(scheme: &str) -> bool {
        let (Some(scheme), Some(ours)) = (Text::new(scheme), Text::new(BUNDLE_ID)) else {
            return false;
        };
        // SAFETY: `scheme` is a valid CFString. The result follows the
        // "Copy" rule: it is ours to release, and may be null.
        let current = unsafe { LSCopyDefaultHandlerForURLScheme(scheme.0) };
        if current.is_null() {
            return false;
        }
        let current = Text(current);
        // SAFETY: both are valid CFStrings.
        unsafe { CFStringCompare(current.0, ours.0, CASE_INSENSITIVE) == 0 }
    }

    pub fn is_registered() -> bool {
        CHECKED.iter().all(|scheme| is_default(scheme))
    }

    pub fn set_registered(enabled: bool) -> Result<(), String> {
        if !enabled {
            // macOS has no "none": another app has to be chosen instead.
            return Err(
                "To stop opening phone links with Talk SIP, choose another app in \
                 FaceTime → Settings → Default for calls"
                    .into(),
            );
        }
        for scheme in super::SCHEMES {
            let (Some(scheme_text), Some(ours)) = (Text::new(scheme), Text::new(BUNDLE_ID)) else {
                continue;
            };
            // SAFETY: both are valid CFStrings.
            let status = unsafe { LSSetDefaultHandlerForURLScheme(scheme_text.0, ours.0) };
            if status != 0 && CHECKED.contains(&scheme) {
                return Err(format!(
                    "macOS did not accept Talk SIP as the app for {scheme}: links \
                     (error {status}). Move Talk SIP to the Applications folder and try again."
                ));
            }
        }
        Ok(())
    }
}

/// Whether Talk SIP is registered as a handler for phone links.
pub fn is_registered() -> bool {
    #[cfg(windows)]
    return registry::is_registered();
    #[cfg(target_os = "linux")]
    return desktop::is_registered();
    #[cfg(target_os = "macos")]
    return launch_services::is_registered();
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    false
}

pub fn set_registered(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    return registry::set_registered(enabled)
        .map_err(|e| format!("Could not change the link handler setting: {e}"));
    #[cfg(target_os = "linux")]
    return desktop::set_registered(enabled)
        .map_err(|e| format!("Could not change the link handler setting: {e}"));
    #[cfg(target_os = "macos")]
    return launch_services::set_registered(enabled);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = enabled;
        Err("Link handling is not available on this system".into())
    }
}

#[cfg(test)]
mod tests {
    use super::mimeapps::{is_default, with_default};
    use super::parse_dial_link;

    const ENTRY: &str = "Talk SIP.desktop";

    #[test]
    fn becoming_the_default_keeps_other_entries() {
        let before = "[Added Associations]\ntext/html=firefox.desktop;\n\n\
                      [Default Applications]\ntext/html=firefox.desktop\n\
                      x-scheme-handler/tel=other.desktop\n";
        assert!(!is_default(before, ENTRY));
        let after = with_default(before, ENTRY, true);
        assert!(is_default(&after, ENTRY));
        assert!(after.contains("[Added Associations]\ntext/html=firefox.desktop;"));
        assert!(after.contains("[Default Applications]\nx-scheme-handler/tel=Talk SIP.desktop"));
        assert!(after.contains("\ntext/html=firefox.desktop\n"));
        assert!(!after.contains("other.desktop"));
        // Doing it twice changes nothing.
        assert_eq!(with_default(&after, ENTRY, true), after);
    }

    #[test]
    fn an_empty_list_gets_the_section() {
        let after = with_default("", ENTRY, true);
        assert!(after.starts_with("[Default Applications]\nx-scheme-handler/tel="));
        assert!(is_default(&after, ENTRY));
        assert_eq!(with_default("", ENTRY, false), "");
    }

    #[test]
    fn giving_up_the_default_removes_only_our_entries() {
        let before = "[Default Applications]\nx-scheme-handler/tel=Talk SIP.desktop\n\
                      x-scheme-handler/sip=other.desktop;Talk SIP.desktop\n\
                      text/html=firefox.desktop\n";
        let after = with_default(before, ENTRY, false);
        assert_eq!(
            after,
            "[Default Applications]\nx-scheme-handler/sip=other.desktop;Talk SIP.desktop\n\
             text/html=firefox.desktop\n"
        );
        assert!(!is_default(&after, ENTRY));
    }

    #[test]
    fn a_default_in_another_section_does_not_count() {
        let list = "[Added Associations]\nx-scheme-handler/tel=Talk SIP.desktop\n\
                    x-scheme-handler/callto=Talk SIP.desktop\nx-scheme-handler/sip=Talk SIP.desktop\n\
                    x-scheme-handler/sips=Talk SIP.desktop\n";
        assert!(!is_default(list, ENTRY));
    }

    #[test]
    fn phone_links_keep_only_the_number() {
        assert_eq!(
            parse_dial_link("tel:+1-202-555-0100").as_deref(),
            Some("+12025550100")
        );
        assert_eq!(parse_dial_link("tel://1001;ext=5").as_deref(), Some("1001"));
        assert_eq!(
            parse_dial_link("TEL:%2B44%2020%207946").as_deref(),
            Some("+44207946")
        );
        assert_eq!(parse_dial_link("callto:*98").as_deref(), Some("*98"));
        assert_eq!(parse_dial_link("tel:"), None);
    }

    #[test]
    fn sip_links_keep_the_address_only() {
        assert_eq!(
            parse_dial_link("sip:alice@example.com;transport=tcp?subject=hi").as_deref(),
            Some("alice@example.com")
        );
        assert_eq!(
            parse_dial_link("sips:1001@pbx.example.com").as_deref(),
            Some("1001@pbx.example.com")
        );
        assert_eq!(parse_dial_link("sip:bad address@example.com"), None);
        assert_eq!(parse_dial_link("sip:a\"b@example.com"), None);
    }

    #[test]
    fn ordinary_arguments_are_not_links() {
        assert_eq!(parse_dial_link("--minimized"), None);
        assert_eq!(
            parse_dial_link(r"C:\Program Files\Talk SIP\talksip.exe"),
            None
        );
        assert_eq!(parse_dial_link("https://example.com"), None);
    }
}
