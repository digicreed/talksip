//! Click-to-call: turning `tel:`, `callto:` and `sip:` links into something
//! to dial, and registering Talk SIP with Windows as a handler for them.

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
    const SCHEMES: [&str; 4] = ["tel", "callto", "sip", "sips"];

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

/// Whether Talk SIP is registered as a handler for phone links.
pub fn is_registered() -> bool {
    #[cfg(windows)]
    return registry::is_registered();
    #[cfg(not(windows))]
    false
}

pub fn set_registered(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    return registry::set_registered(enabled)
        .map_err(|e| format!("Could not change the link handler setting: {e}"));
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("Link handling is only available on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::parse_dial_link;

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
