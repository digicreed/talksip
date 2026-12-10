//! Real SIP engine: pjsua behind the C shim in `shim/talksip_pj.c`.
//!
//! pjsua is a process-wide singleton, so only one [`PjsipEngine`] can exist
//! at a time.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::Mutex;

use super::{
    AccountConfig, AudioDevice, CallId, CallState, Codec, EventSink, MediaEncryption,
    PresenceState, RegState, SipEngine, SipEvent, SipResult, Transport,
};

/// Mirrors `ts_event` in `talksip_pj.h`.
#[repr(C)]
struct TsEvent {
    kind: c_int,
    state: c_int,
    call_id: c_int,
    code: c_int,
    account: c_int,
    remote: [c_char; 256],
    reason: [c_char; 128],
    text: [c_char; 1024],
}

const TS_EVENT_REGISTRATION: c_int = 0;
const TS_EVENT_TRANSFER: c_int = 2;
const TS_EVENT_VOICEMAIL: c_int = 3;
const TS_EVENT_MESSAGE: c_int = 4;
const TS_EVENT_MESSAGE_FAILED: c_int = 5;
const TS_EVENT_PRESENCE: c_int = 6;

type EventCallback = extern "C" fn(*const TsEvent, *mut c_void);

unsafe extern "C" {
    fn ts_init(null_audio: c_int, verify_tls: c_int, cb: EventCallback, user: *mut c_void)
    -> c_int;
    fn ts_shutdown();
    #[cfg(test)]
    fn ts_local_port() -> c_int;
    fn ts_set_default(slot: c_int) -> c_int;
    fn ts_register(
        slot: c_int,
        id: *const c_char,
        reg_uri: *const c_char,
        username: *const c_char,
        password: *const c_char,
        srtp: c_int,
        ice: c_int,
    ) -> c_int;
    fn ts_has_tls() -> c_int;
    fn ts_unregister(slot: c_int) -> c_int;
    fn ts_make_call(uri: *const c_char, call_id: *mut c_int) -> c_int;
    fn ts_answer(call_id: c_int) -> c_int;
    fn ts_hangup(call_id: c_int) -> c_int;
    fn ts_set_hold(call_id: c_int, hold: c_int) -> c_int;
    fn ts_dtmf(call_id: c_int, digits: *const c_char) -> c_int;
    fn ts_transfer(call_id: c_int, uri: *const c_char) -> c_int;
    fn ts_transfer_to_call(call_id: c_int, dest_call_id: c_int) -> c_int;
    fn ts_set_conference(enabled: c_int) -> c_int;
    fn ts_record_start(path: *const c_char) -> c_int;
    fn ts_record_stop();
    fn ts_set_dnd(enabled: c_int);
    fn ts_set_auto_answer(enabled: c_int);
    #[cfg(test)]
    fn ts_set_single_call(enabled: c_int);
    fn ts_send_message(uri: *const c_char, text: *const c_char) -> c_int;
    fn ts_set_ringtone(path: *const c_char) -> c_int;
    fn ts_buddies_clear();
    fn ts_buddy_add(uri: *const c_char) -> c_int;
    fn ts_set_stun(server: *const c_char) -> c_int;
    fn ts_codec_count() -> c_int;
    fn ts_codec_info(index: c_int, id: *mut c_char, len: c_int, priority: *mut c_int) -> c_int;
    fn ts_codec_set_priority(id: *const c_char, priority: c_int) -> c_int;
    fn ts_audio_device_count() -> c_int;
    fn ts_audio_device_info(
        index: c_int,
        name: *mut c_char,
        len: c_int,
        driver: *mut c_char,
        driver_len: c_int,
        inputs: *mut c_int,
        outputs: *mut c_int,
    ) -> c_int;
    fn ts_set_audio_devices(capture: c_int, playback: c_int) -> c_int;
    fn ts_set_ring_device(playback: c_int) -> c_int;
    #[cfg(test)]
    fn ts_ring_device_active() -> c_int;
    fn ts_set_levels(mic: f32, speaker: f32);
    fn ts_strerror(status: c_int, buf: *mut c_char, len: c_int);
}

/// Mirrors `TS_MAX_ACCOUNTS` in `talksip_pj.h`.
const MAX_ACCOUNTS: usize = 4;

/// Address of record of the account in each shim slot. Read by the event
/// callback, which runs on pjsip threads and must not touch the engine lock.
static SLOT_AORS: Mutex<[String; MAX_ACCOUNTS]> =
    Mutex::new([const { String::new() }; MAX_ACCOUNTS]);

fn slot_aor(slot: c_int) -> Option<String> {
    let slots = SLOT_AORS.lock().ok()?;
    slots
        .get(usize::try_from(slot).ok()?)
        .filter(|aor| !aor.is_empty())
        .cloned()
}

fn check(status: c_int) -> SipResult<()> {
    if status == 0 {
        return Ok(());
    }
    let mut buf = [0 as c_char; 160];
    // SAFETY: the buffer is valid for `len` bytes and ts_strerror NUL-terminates it.
    let message = unsafe {
        ts_strerror(status, buf.as_mut_ptr(), buf.len() as c_int);
        CStr::from_ptr(buf.as_ptr())
    };
    Err(message.to_string_lossy().into_owned())
}

fn c_string(value: &str) -> SipResult<CString> {
    CString::new(value).map_err(|_| "Value contains an invalid character".to_string())
}

fn field(chars: &[c_char]) -> String {
    let bytes: Vec<u8> = chars
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Reduces `"Alice" <sip:100@pbx.example.com;transport=tcp>` to `100`.
fn remote_label(raw: &str) -> String {
    let after_scheme = raw
        .split_once("sips:")
        .or_else(|| raw.split_once("sip:"))
        .map_or(raw, |(_, rest)| rest);
    let end = after_scheme
        .find(['@', '>', ';'])
        .unwrap_or(after_scheme.len());
    let label = after_scheme[..end].trim();
    if label.is_empty() {
        raw.to_string()
    } else {
        label.to_string()
    }
}

extern "C" fn on_event(event: *const TsEvent, user: *mut c_void) {
    // SAFETY: the shim passes a valid event for the duration of the call, and
    // `user` is the `EventSink` leaked in `PjsipEngine::start`.
    let (event, sink) = unsafe { (&*event, &*(user as *const EventSink)) };
    let reason = Some(field(&event.reason)).filter(|r| !r.is_empty());

    if event.kind == TS_EVENT_REGISTRATION {
        let state = match event.state {
            1 => RegState::Registered,
            2 => RegState::Failed,
            _ => RegState::Unregistered,
        };
        sink(SipEvent::Registration {
            state,
            account: slot_aor(event.account).unwrap_or_default(),
            reason: reason.map(|r| format!("{r} ({})", event.code)),
        });
        return;
    }

    if event.kind == TS_EVENT_TRANSFER {
        sink(SipEvent::Transfer {
            id: event.call_id as CallId,
            ok: event.state == 1,
            reason: reason.map(|r| format!("{r} ({})", event.code)),
        });
        return;
    }

    match event.kind {
        TS_EVENT_VOICEMAIL => {
            return sink(SipEvent::Voicemail {
                account: slot_aor(event.account).unwrap_or_default(),
                waiting: event.state == 1,
                new: event.code.max(0) as u32,
            });
        }
        TS_EVENT_PRESENCE => {
            return sink(SipEvent::Presence {
                remote: remote_label(&field(&event.remote)),
                state: match event.state {
                    1 => PresenceState::Online,
                    2 => PresenceState::Offline,
                    _ => PresenceState::Unknown,
                },
                note: reason,
            });
        }
        TS_EVENT_MESSAGE => {
            return sink(SipEvent::Message {
                remote: remote_label(&field(&event.remote)),
                text: field(&event.text),
            });
        }
        TS_EVENT_MESSAGE_FAILED => {
            return sink(SipEvent::MessageFailed {
                remote: remote_label(&field(&event.remote)),
                reason: reason.map_or_else(
                    || format!("error {}", event.code),
                    |r| format!("{r} ({})", event.code),
                ),
            });
        }
        _ => {}
    }

    let state = match event.state {
        0 => CallState::Calling,
        1 => CallState::Ringing,
        2 => CallState::Incoming,
        3 => CallState::Active,
        4 => CallState::Held,
        _ => CallState::Ended,
    };
    sink(SipEvent::Call {
        id: event.call_id as CallId,
        state,
        remote: remote_label(&field(&event.remote)),
        account: slot_aor(event.account),
    });
}

struct Account {
    aor: String,
    domain: String,
    /// `;transport=tcp` or `;transport=tls`, empty for UDP.
    uri_param: &'static str,
}

pub struct PjsipEngine {
    sink: EventSink,
    /// Registered accounts, by shim slot.
    accounts: [Option<Account>; MAX_ACCOUNTS],
    /// Slot whose account places outgoing calls.
    default: Option<usize>,
    /// Set when running on the silent test device, which must stay selected.
    null_audio: bool,
    ice: bool,
}

impl PjsipEngine {
    /// Starts pjsua. `null_audio` replaces the sound card with a silent
    /// device, for tests and machines without audio hardware. `verify_tls`
    /// makes TLS registrations fail unless the server's certificate is
    /// trusted and matches its name.
    pub fn start(sink: EventSink, null_audio: bool, verify_tls: bool) -> SipResult<Self> {
        // pjsua keeps calling back until shutdown, so the sink it holds is
        // leaked rather than tied to this value's lifetime.
        let user = Box::into_raw(Box::new(sink.clone())) as *mut c_void;
        // SAFETY: `on_event` matches the shim's callback type and `user`
        // stays valid for the rest of the process.
        check(unsafe {
            ts_init(
                c_int::from(null_audio),
                c_int::from(verify_tls),
                on_event,
                user,
            )
        })
        .map_err(|e| format!("Could not start the SIP engine: {e}"))?;
        let mut engine = Self {
            sink,
            accounts: [const { None }; MAX_ACCOUNTS],
            default: None,
            null_audio,
            ice: false,
        };
        // pjsua's own order starts with Speex; prefer what PBXs expect.
        let preferred = ["opus", "G722", "PCMU", "PCMA"];
        let mut order: Vec<String> = engine
            .codecs()
            .into_iter()
            .filter(|c| c.enabled)
            .map(|c| c.id)
            .collect();
        order.sort_by_key(|id| {
            let name = id.split('/').next().unwrap_or_default();
            preferred
                .iter()
                .position(|p| *p == name)
                .unwrap_or(preferred.len())
        });
        engine.set_codecs(&order)?;
        Ok(engine)
    }

    /// UDP port the SIP transport is bound to.
    #[cfg(test)]
    fn local_port(&self) -> u16 {
        // SAFETY: no arguments; returns 0 when pjsua is not running.
        unsafe { ts_local_port() as u16 }
    }

    fn slot_of(&self, aor: &str) -> Option<usize> {
        self.accounts
            .iter()
            .position(|a| a.as_ref().is_some_and(|a| a.aor == aor))
    }

    /// Drops a slot's account; the first one left becomes the default,
    /// matching what the shim does.
    fn forget(&mut self, slot: usize) {
        self.accounts[slot] = None;
        if let Ok(mut slots) = SLOT_AORS.lock() {
            slots[slot].clear();
        }
        if self.default == Some(slot) {
            self.default = self.accounts.iter().position(Option::is_some);
        }
    }

    fn call_uri(&self, target: &str) -> SipResult<String> {
        let target: String = target.split_whitespace().collect();
        if target.is_empty() {
            return Err("Enter a number to call".into());
        }
        if target.starts_with("sip:") || target.starts_with("sips:") {
            return Ok(target);
        }
        if target.contains('@') {
            return Ok(format!("sip:{target}"));
        }
        let account = self
            .default
            .and_then(|slot| self.accounts[slot].as_ref())
            .ok_or("No account registered")?;
        Ok(format!(
            "sip:{target}@{}{}",
            account.domain, account.uri_param
        ))
    }
}

impl SipEngine for PjsipEngine {
    fn register(&mut self, account: AccountConfig) -> SipResult<()> {
        let username = account.username.trim();
        let domain = account.domain.trim();
        if username.is_empty() || domain.is_empty() {
            return Err("Username and domain are required".into());
        }
        let uri_param = match account.transport {
            Transport::Udp => "",
            Transport::Tcp => ";transport=tcp",
            // SAFETY: no arguments.
            Transport::Tls if unsafe { ts_has_tls() } == 0 => {
                return Err("This build of PJSIP has no TLS support".into());
            }
            Transport::Tls => ";transport=tls",
        };
        let srtp: c_int = match account.media_encryption {
            MediaEncryption::Disabled => 0,
            MediaEncryption::Optional => 1,
            MediaEncryption::Mandatory => 2,
        };

        let aor = account.aor();
        let display_name = account.display_name.trim().replace(['"', '<', '>'], "");
        let id = if display_name.is_empty() {
            format!("sip:{aor}")
        } else {
            format!("\"{display_name}\" <sip:{aor}>")
        };
        let (id, reg_uri, user, password) = (
            c_string(&id)?,
            c_string(&format!("sip:{domain}{uri_param}"))?,
            c_string(username)?,
            c_string(&account.password)?,
        );

        // Reuse the slot of the same address, so saving an account again
        // re-registers it instead of adding a second copy.
        let slot = self
            .slot_of(&aor)
            .or_else(|| self.accounts.iter().position(Option::is_none))
            .ok_or(format!("Talk SIP supports up to {MAX_ACCOUNTS} accounts"))?;
        if let Ok(mut slots) = SLOT_AORS.lock() {
            slots[slot].clone_from(&aor);
        }
        (self.sink)(SipEvent::Registration {
            state: RegState::Registering,
            account: aor.clone(),
            reason: None,
        });

        // SAFETY: all four pointers are valid NUL-terminated strings for the
        // duration of the call; the shim copies them.
        let result = check(unsafe {
            ts_register(
                slot as c_int,
                id.as_ptr(),
                reg_uri.as_ptr(),
                user.as_ptr(),
                password.as_ptr(),
                srtp,
                c_int::from(self.ice),
            )
        });
        match &result {
            Ok(()) => {
                self.accounts[slot] = Some(Account {
                    aor: aor.clone(),
                    domain: domain.to_string(),
                    uri_param,
                });
                if self.default.is_none() {
                    self.default = Some(slot);
                }
            }
            Err(reason) => {
                self.forget(slot);
                (self.sink)(SipEvent::Registration {
                    state: RegState::Failed,
                    account: account.aor(),
                    reason: Some(reason.clone()),
                });
            }
        }
        result
    }

    fn unregister(&mut self, account: &str) -> SipResult<()> {
        let Some(slot) = self.slot_of(account) else {
            return Ok(());
        };
        self.forget(slot);
        // SAFETY: the slot index is within the shim's range.
        let result = check(unsafe { ts_unregister(slot as c_int) });
        // pjsua does not report the unregistration of a deleted account.
        (self.sink)(SipEvent::Registration {
            state: RegState::Unregistered,
            account: account.to_string(),
            reason: None,
        });
        result
    }

    fn set_default_account(&mut self, account: &str) -> SipResult<()> {
        let slot = self
            .slot_of(account)
            .ok_or("That account is not registered")?;
        // SAFETY: the slot index is within the shim's range.
        check(unsafe { ts_set_default(slot as c_int) })?;
        self.default = Some(slot);
        Ok(())
    }

    fn make_call(&mut self, target: &str) -> SipResult<CallId> {
        let uri = c_string(&self.call_uri(target)?)?;
        let mut call_id: c_int = -1;
        // SAFETY: `uri` is a valid C string and `call_id` a valid out pointer.
        check(unsafe { ts_make_call(uri.as_ptr(), &mut call_id) })?;
        Ok(call_id as CallId)
    }

    fn answer(&mut self, id: CallId) -> SipResult<()> {
        // SAFETY: pjsua validates the call id.
        check(unsafe { ts_answer(id as c_int) })
    }

    fn hangup(&mut self, id: CallId) -> SipResult<()> {
        // SAFETY: pjsua validates the call id.
        check(unsafe { ts_hangup(id as c_int) })
    }

    fn set_hold(&mut self, id: CallId, hold: bool) -> SipResult<()> {
        // SAFETY: pjsua validates the call id.
        check(unsafe { ts_set_hold(id as c_int, c_int::from(hold)) })
    }

    fn send_dtmf(&mut self, id: CallId, digits: &str) -> SipResult<()> {
        let digits = c_string(digits)?;
        // SAFETY: `digits` is a valid C string; pjsua validates the call id.
        check(unsafe { ts_dtmf(id as c_int, digits.as_ptr()) })
    }

    fn transfer(&mut self, id: CallId, target: &str) -> SipResult<()> {
        let uri = c_string(&self.call_uri(target)?)?;
        // SAFETY: `uri` is a valid C string; pjsua validates the call id.
        check(unsafe { ts_transfer(id as c_int, uri.as_ptr()) })
    }

    fn transfer_to_call(&mut self, id: CallId, to: CallId) -> SipResult<()> {
        // SAFETY: pjsua validates both call ids.
        check(unsafe { ts_transfer_to_call(id as c_int, to as c_int) })
    }

    fn set_conference(&mut self, enabled: bool) -> SipResult<()> {
        // SAFETY: plain integer.
        check(unsafe { ts_set_conference(c_int::from(enabled)) })
    }

    fn start_recording(&mut self, path: &std::path::Path) -> SipResult<()> {
        let path = c_string(path.to_str().ok_or("Invalid recording path")?)?;
        // SAFETY: `path` is a valid C string; the shim copies it.
        check(unsafe { ts_record_start(path.as_ptr()) })
            .map_err(|e| format!("Could not start recording: {e}"))
    }

    fn stop_recording(&mut self) {
        // SAFETY: no arguments; a no-op when nothing is being recorded.
        unsafe { ts_record_stop() }
    }

    fn set_dnd(&mut self, enabled: bool) {
        // SAFETY: sets a flag in the shim.
        unsafe { ts_set_dnd(c_int::from(enabled)) }
    }

    fn set_auto_answer(&mut self, enabled: bool) {
        // SAFETY: sets a flag in the shim.
        unsafe { ts_set_auto_answer(c_int::from(enabled)) }
    }

    fn set_buddies(&mut self, targets: &[String]) {
        // SAFETY: no arguments; a no-op when pjsua is not running.
        unsafe { ts_buddies_clear() };
        for target in targets {
            // Contacts that cannot be turned into an address are skipped.
            if let Ok(uri) = self.call_uri(target).and_then(|uri| c_string(&uri)) {
                // SAFETY: `uri` is a valid C string; pjsua copies it.
                unsafe { ts_buddy_add(uri.as_ptr()) };
            }
        }
    }

    fn send_message(&mut self, target: &str, text: &str) -> SipResult<()> {
        let uri = c_string(&self.call_uri(target)?)?;
        let text = c_string(text)?;
        // SAFETY: both are valid C strings; pjsua copies them.
        check(unsafe { ts_send_message(uri.as_ptr(), text.as_ptr()) })
    }

    fn set_ringtone(&mut self, path: Option<&std::path::Path>) -> SipResult<()> {
        let path = match path {
            Some(path) => path.to_str().ok_or("Invalid ringtone path")?,
            None => "",
        };
        let path = c_string(path)?;
        // SAFETY: `path` is a valid C string; pjsua copies it.
        check(unsafe { ts_set_ringtone(path.as_ptr()) }).map_err(|e| {
            format!("Could not use that ringtone (it must be a 16-bit PCM WAV file): {e}")
        })
    }

    fn set_ice(&mut self, enabled: bool) {
        self.ice = enabled;
    }

    fn set_stun(&mut self, server: &str) -> SipResult<()> {
        let server = c_string(server.trim())?;
        // SAFETY: `server` is a valid C string; pjsua copies it.
        check(unsafe { ts_set_stun(server.as_ptr()) })
            .map_err(|e| format!("Could not set the STUN server: {e}"))
    }

    fn codecs(&self) -> Vec<Codec> {
        // SAFETY: no arguments; returns 0 when pjsua is not running.
        let count = unsafe { ts_codec_count() };
        (0..count)
            .filter_map(|index| {
                let mut id = [0 as c_char; 64];
                let mut priority = 0;
                // SAFETY: the buffer and the out pointer are valid for the call.
                let status = unsafe {
                    ts_codec_info(index, id.as_mut_ptr(), id.len() as c_int, &mut priority)
                };
                (status == 0).then(|| Codec {
                    id: field(&id),
                    enabled: priority > 0,
                })
            })
            .collect()
    }

    fn set_codecs(&mut self, enabled: &[String]) -> SipResult<()> {
        if enabled.is_empty() {
            return Ok(());
        }
        let known = self.codecs();
        if !known.iter().any(|c| enabled.contains(&c.id)) {
            return Err("Enable at least one codec".into());
        }
        for codec in &known {
            // Earlier in the list means preferred; 0 disables.
            let priority = enabled
                .iter()
                .position(|id| *id == codec.id)
                .map_or(0, |rank| 250 - rank.min(200) as c_int);
            let id = c_string(&codec.id)?;
            // SAFETY: `id` is a valid C string.
            check(unsafe { ts_codec_set_priority(id.as_ptr(), priority) })?;
        }
        Ok(())
    }

    fn audio_devices(&self) -> Vec<AudioDevice> {
        // SAFETY: no arguments; returns 0 when pjsua is not running.
        let count = unsafe { ts_audio_device_count() };
        (0..count)
            .filter_map(|index| {
                let mut name = [0 as c_char; 128];
                let mut driver = [0 as c_char; 32];
                let (mut inputs, mut outputs) = (0, 0);
                // SAFETY: both buffers and both out pointers are valid for the call.
                let status = unsafe {
                    ts_audio_device_info(
                        index,
                        name.as_mut_ptr(),
                        name.len() as c_int,
                        driver.as_mut_ptr(),
                        driver.len() as c_int,
                        &mut inputs,
                        &mut outputs,
                    )
                };
                // The same device shows up once per audio backend. Each
                // system's main one (WMME on Windows) keeps its plain name,
                // so saved choices still match; the others say which
                // backend they are.
                let (name, driver) = (field(&name), field(&driver));
                let name = if ["WMME", "ALSA", "core audio"].contains(&driver.as_str()) {
                    name
                } else {
                    format!("{name} [{driver}]")
                };
                (status == 0).then_some(AudioDevice {
                    name,
                    input: inputs > 0,
                    output: outputs > 0,
                })
            })
            .collect()
    }

    fn set_audio_devices(&mut self, input: Option<&str>, output: Option<&str>) -> SipResult<()> {
        if self.null_audio {
            return Ok(());
        }
        let devices = self.audio_devices();
        let index_of = |name: Option<&str>, is_input: bool| -> c_int {
            name.and_then(|name| {
                devices
                    .iter()
                    .position(|d| d.name == name && if is_input { d.input } else { d.output })
            })
            .map_or(-1, |index| index as c_int)
        };
        // SAFETY: plain integers; -1 selects the system default.
        check(unsafe { ts_set_audio_devices(index_of(input, true), index_of(output, false)) })
    }

    fn set_ring_device(&mut self, output: Option<&str>) -> SipResult<()> {
        if self.null_audio {
            return Ok(());
        }
        let index = output
            .and_then(|name| {
                self.audio_devices()
                    .iter()
                    .position(|d| d.output && d.name == name)
            })
            .map_or(-1, |index| index as c_int);
        // SAFETY: a plain integer; -1 means "no separate device".
        check(unsafe { ts_set_ring_device(index) })
    }

    fn set_levels(&mut self, mic: f32, speaker: f32) {
        // SAFETY: plain floats.
        unsafe { ts_set_levels(mic.clamp(0.0, 4.0), speaker.clamp(0.0, 4.0)) }
    }

    fn shutdown(&mut self) {
        for slot in 0..MAX_ACCOUNTS {
            self.forget(slot);
        }
        // SAFETY: safe to call more than once; a no-op when not running.
        unsafe { ts_shutdown() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::UdpSocket;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn remote_label_extracts_the_user_part() {
        assert_eq!(remote_label("\"Alice\" <sip:100@pbx.example.com>"), "100");
        assert_eq!(remote_label("sip:200@10.0.0.1;transport=tcp"), "200");
        assert_eq!(remote_label("<sip:127.0.0.1:5060>"), "127.0.0.1:5060");
        assert_eq!(remote_label("unknown"), "unknown");
    }

    /// Minimal UDP registrar: challenges the first REGISTER with 401, then
    /// accepts any request that carries credentials for `1001`. Returns its
    /// port and a flag set once such credentials were seen.
    fn spawn_registrar() -> (u16, Arc<AtomicBool>) {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("bind registrar");
        let port = socket.local_addr().unwrap().port();
        let authenticated = Arc::new(AtomicBool::new(false));
        let seen = authenticated.clone();
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok((len, from)) = socket.recv_from(&mut buf) {
                let request = String::from_utf8_lossy(&buf[..len]).into_owned();
                if !request.starts_with("REGISTER ") {
                    continue;
                }
                let header = |name: &str| {
                    request
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with(&format!("{name}:")))
                        .map(str::to_string)
                };
                let authorized =
                    header("authorization").is_some_and(|h| h.contains("username=\"100"));
                let mut response = String::from(if authorized {
                    "SIP/2.0 200 OK\r\n"
                } else {
                    "SIP/2.0 401 Unauthorized\r\n"
                });
                for name in ["via", "from", "call-id", "cseq"] {
                    response += &format!("{}\r\n", header(name).unwrap());
                }
                response += &format!("{};tag=registrar\r\n", header("to").unwrap());
                if authorized {
                    seen.store(true, Ordering::SeqCst);
                    for name in ["contact", "expires"] {
                        if let Some(line) = header(name) {
                            response += &format!("{line}\r\n");
                        }
                    }
                } else {
                    response += "WWW-Authenticate: Digest realm=\"test\", nonce=\"abc123\"\r\n";
                }
                response += "Content-Length: 0\r\n\r\n";
                let _ = socket.send_to(response.as_bytes(), from);
            }
        });
        (port, authenticated)
    }

    /// One test drives the whole engine, because pjsua is a process-wide
    /// singleton. It registers against a local fake registrar, then calls our
    /// own UDP port over loopback, so one pjsua instance holds both the
    /// outgoing and the incoming leg. Real SIP signalling and media
    /// negotiation, with a null sound device.
    #[test]
    fn registers_then_loopback_call_connects_holds_and_ends() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let sink: EventSink = Arc::new(move |event| {
            let _ = tx.lock().unwrap().send(event);
        });
        // TALKSIP_TEST_TLS_VERIFY=1 turns certificate checks on, to confirm
        // the self-signed test registrar is then refused.
        let verify_tls = std::env::var("TALKSIP_TEST_TLS_VERIFY").is_ok();
        let mut engine = PjsipEngine::start(sink, true, verify_tls).expect("pjsua starts");

        // Codecs: G.711 is always built in; keep only two, A-law first.
        let all = engine.codecs();
        println!("codecs: {all:?}");
        println!("audio devices: {:?}", engine.audio_devices());
        assert!(all.iter().any(|c| c.id == "PCMU/8000/1"), "got {all:?}");
        assert!(engine.set_codecs(&["nope/1/1".into()]).is_err());
        engine
            .set_codecs(&["PCMA/8000/1".into(), "PCMU/8000/1".into()])
            .expect("codecs set");
        let enabled: Vec<String> = engine
            .codecs()
            .into_iter()
            .filter(|c| c.enabled)
            .map(|c| c.id)
            .collect();
        assert_eq!(enabled, ["PCMA/8000/1", "PCMU/8000/1"]);
        engine.set_stun("").expect("stun off");
        engine.set_ice(true);
        // A loopback call is two calls in one instance.
        // SAFETY: sets a flag in the shim.
        unsafe { ts_set_single_call(0) };
        let port = engine.local_port();
        assert_ne!(port, 0);

        // Waits for `state` on call `id` (any call if None) and returns its id.
        let wait = |id: Option<CallId>, state: CallState| -> CallId {
            loop {
                let event = rx
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap_or_else(|_| panic!("timed out waiting for {state:?}"));
                if let SipEvent::Call {
                    id: got, state: s, ..
                } = event
                    && s == state
                    && id.is_none_or(|want| want == got)
                {
                    return got;
                }
            }
        };

        assert!(
            engine.make_call("100").is_err(),
            "a bare number needs an account"
        );

        let (registrar_port, authenticated) = spawn_registrar();
        let wait_reg = |state: RegState| loop {
            let event = rx
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("timed out waiting for {state:?}"));
            if let SipEvent::Registration {
                state: s,
                account,
                reason,
            } = event
            {
                assert_ne!(s, RegState::Failed, "registration failed: {reason:?}");
                if s == state {
                    return account;
                }
            }
        };
        engine
            .register(AccountConfig {
                display_name: "Test User".into(),
                username: "1001".into(),
                domain: format!("127.0.0.1:{registrar_port}"),
                password: "secret".into(),
                transport: Transport::Udp,
                media_encryption: MediaEncryption::Optional,
            })
            .expect("register");
        wait_reg(RegState::Registering);
        let account = wait_reg(RegState::Registered);
        assert_eq!(account, format!("1001@127.0.0.1:{registrar_port}"));
        assert!(
            authenticated.load(Ordering::SeqCst),
            "digest credentials were sent"
        );

        // A text message to our own port comes straight back.
        engine
            .send_message(&format!("sip:127.0.0.1:{port}"), "hello there")
            .expect("message sent");
        loop {
            let event = rx
                .recv_timeout(Duration::from_secs(10))
                .expect("timed out waiting for the message");
            if let SipEvent::Message { text, .. } = event {
                assert_eq!(text, "hello there");
                break;
            }
        }

        // Presence: watching our own port gets an answer from ourselves.
        engine.set_buddies(&[format!("sip:127.0.0.1:{port}")]);
        loop {
            let event = rx
                .recv_timeout(Duration::from_secs(10))
                .expect("timed out waiting for presence");
            if let SipEvent::Presence { remote, state, .. } = event
                && state != PresenceState::Unknown
            {
                assert_eq!(remote, format!("127.0.0.1:{port}"));
                break;
            }
        }
        engine.set_buddies(&[]);

        // Ringtone: a missing file is refused, a valid WAV is accepted.
        assert!(
            engine
                .set_ringtone(Some(std::path::Path::new("no-such-file.wav")))
                .is_err()
        );
        let ringtone = std::env::temp_dir().join(format!("talksip-ring-{port}.wav"));
        let samples = vec![0u8; 8000];
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        // PCM, mono, 8 kHz, 16-bit.
        for field in [16u32, 0x0001_0001, 8000, 16000, 0x0010_0002] {
            wav.extend_from_slice(&field.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(&samples);
        std::fs::write(&ringtone, wav).expect("write ringtone");
        engine.set_ringtone(Some(&ringtone)).expect("ringtone set");

        // A call from outside, which rings; looped-back calls below only
        // beep, because their other leg counts as a call in progress.
        // Optionally (it makes a sound) the ring goes to a real device.
        let ring_device = std::env::var("TALKSIP_TEST_RING_DEVICE")
            .ok()
            .and_then(|_| engine.audio_devices().iter().position(|d| d.output));
        if let Some(index) = ring_device {
            // SAFETY: a plain integer.
            check(unsafe { ts_set_ring_device(index as c_int) }).expect("ring device set");
        }
        let caller = UdpSocket::bind("127.0.0.1:0").expect("bind caller");
        let caller_port = caller.local_addr().unwrap().port();
        let request = |method: &str| {
            let body = if method == "INVITE" {
                "v=0\r\no=- 1 1 IN IP4 127.0.0.1\r\ns=-\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\n\
                 m=audio 40000 RTP/AVP 0\r\na=rtpmap:0 PCMU/8000\r\n"
            } else {
                ""
            };
            format!(
                "{method} sip:test@127.0.0.1:{port} SIP/2.0\r\n\
                 Via: SIP/2.0/UDP 127.0.0.1:{caller_port};branch=z9hG4bKouter{caller_port}\r\n\
                 Max-Forwards: 70\r\n\
                 From: <sip:7777@127.0.0.1:{caller_port}>;tag=outer\r\n\
                 To: <sip:test@127.0.0.1:{port}>\r\n\
                 Call-ID: outer-{caller_port}\r\n\
                 CSeq: 1 {method}\r\n\
                 Contact: <sip:7777@127.0.0.1:{caller_port}>\r\n\
                 Content-Type: application/sdp\r\n\
                 Content-Length: {}\r\n\r\n{body}",
                body.len()
            )
        };
        caller
            .send_to(request("INVITE").as_bytes(), ("127.0.0.1", port))
            .expect("send INVITE");
        let outside = wait(None, CallState::Incoming);
        if ring_device.is_some() {
            thread::sleep(Duration::from_millis(800));
            // SAFETY: no arguments.
            assert_eq!(
                unsafe { ts_ring_device_active() },
                1,
                "ring device did not open"
            );
        }
        caller
            .send_to(request("CANCEL").as_bytes(), ("127.0.0.1", port))
            .expect("send CANCEL");
        wait(Some(outside), CallState::Ended);
        // SAFETY: no arguments; a plain integer.
        unsafe {
            assert_eq!(ts_ring_device_active(), 0, "ring device still open");
            check(ts_set_ring_device(-1)).expect("ring device cleared");
        }
        if ring_device.is_some() {
            println!("rang on output device {ring_device:?}");
        }

        let outgoing = engine
            .make_call(&format!("sip:127.0.0.1:{port}"))
            .expect("call starts");
        let incoming = wait(None, CallState::Incoming);
        assert_ne!(incoming, outgoing);
        engine.answer(incoming).expect("answer");
        wait(Some(outgoing), CallState::Active);

        engine.send_dtmf(outgoing, "12#").expect("dtmf");
        engine.set_levels(0.0, 1.5);
        assert!(
            engine.audio_devices().iter().all(|d| !d.name.is_empty()),
            "listed devices have names"
        );

        engine.set_hold(outgoing, true).expect("hold");
        wait(Some(outgoing), CallState::Held);
        // The hold is reported as soon as the other side agrees to it, a
        // moment before that exchange is finished; a resume sent in between
        // is refused. A person is never that quick, a test is.
        let mut resumed = engine.set_hold(outgoing, false);
        for _ in 0..20 {
            if resumed.is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
            resumed = engine.set_hold(outgoing, false);
        }
        resumed.expect("resume");
        wait(Some(outgoing), CallState::Active);

        // Record while both legs are bridged as a conference.
        let wav = std::env::temp_dir().join(format!("talksip-test-{port}.wav"));
        engine.start_recording(&wav).expect("recording starts");
        assert!(
            engine.start_recording(&wav).is_err(),
            "one recording at a time"
        );
        engine.set_conference(true).expect("conference on");
        thread::sleep(Duration::from_millis(400));
        engine.set_conference(false).expect("conference off");
        engine.stop_recording();
        let recorded = std::fs::metadata(&wav).expect("recording exists").len();
        assert!(
            recorded > 44,
            "recording has audio frames, got {recorded} bytes"
        );
        let _ = std::fs::remove_file(&wav);

        engine.hangup(outgoing).expect("hangup");
        wait(Some(incoming), CallState::Ended);

        // Blind transfer: the far end (our own incoming leg) is told to call
        // us again; once that new call is answered, the original call ends.
        engine.set_auto_answer(true);
        let original = engine
            .make_call(&format!("sip:127.0.0.1:{port}"))
            .expect("call starts");
        wait(Some(original), CallState::Active);
        engine
            .transfer(original, &format!("sip:127.0.0.1:{port}"))
            .expect("transfer starts");
        let transferred = wait(None, CallState::Incoming);
        loop {
            let event = rx
                .recv_timeout(Duration::from_secs(10))
                .expect("timed out waiting for the transfer result");
            if let SipEvent::Transfer { id, ok, reason } = event {
                assert_eq!(id, original);
                assert!(ok, "transfer failed: {reason:?}");
                break;
            }
        }
        wait(Some(original), CallState::Ended);
        engine.hangup(transferred).expect("hangup");
        wait(Some(transferred), CallState::Ended);
        engine.set_auto_answer(false);
        thread::sleep(Duration::from_millis(300));

        // With DND on, the incoming leg is rejected and the caller sees it end.
        engine.set_dnd(true);
        let rejected = engine
            .make_call(&format!("sip:127.0.0.1:{port}"))
            .expect("call starts");
        wait(Some(rejected), CallState::Ended);

        // A second account registers next to the first and can take over
        // outgoing calls. DND is still on, so the call it places is refused.
        let first = format!("1001@127.0.0.1:{registrar_port}");
        let second = format!("1002@127.0.0.1:{registrar_port}");
        engine
            .register(AccountConfig {
                display_name: String::new(),
                username: "1002".into(),
                domain: format!("127.0.0.1:{registrar_port}"),
                password: "secret".into(),
                transport: Transport::Udp,
                media_encryption: MediaEncryption::Disabled,
            })
            .expect("register a second account");
        loop {
            let event = rx
                .recv_timeout(Duration::from_secs(10))
                .expect("timed out waiting for the second registration");
            if let SipEvent::Registration { state, account, .. } = event
                && state != RegState::Registering
            {
                assert_eq!(
                    (state, account.as_str()),
                    (RegState::Registered, second.as_str())
                );
                break;
            }
        }
        engine
            .set_default_account(&second)
            .expect("second account becomes the default");
        let from_second = engine
            .make_call(&format!("sip:127.0.0.1:{port}"))
            .expect("call from the second account");
        loop {
            let event = rx
                .recv_timeout(Duration::from_secs(10))
                .expect("timed out waiting for the call");
            if let SipEvent::Call { id, account, .. } = event
                && id == from_second
            {
                assert_eq!(account.as_deref(), Some(second.as_str()));
                break;
            }
        }
        wait(Some(from_second), CallState::Ended);
        engine.unregister(&second).expect("unregister the second");
        wait_reg(RegState::Unregistered);
        assert!(engine.set_default_account(&second).is_err());
        engine
            .set_default_account(&first)
            .expect("first account is still registered");

        engine.set_ringtone(None).expect("ringtone cleared");
        let _ = std::fs::remove_file(&ringtone);

        engine.unregister(&first).expect("unregister");
        wait_reg(RegState::Unregistered);

        // Optional: register over TLS against scripts/fake-tls-registrar.py.
        if let Ok(tls_port) = std::env::var("TALKSIP_TEST_TLS_PORT") {
            engine
                .register(AccountConfig {
                    display_name: String::new(),
                    username: "1001".into(),
                    domain: format!("127.0.0.1:{tls_port}"),
                    password: "secret".into(),
                    transport: Transport::Tls,
                    media_encryption: MediaEncryption::Mandatory,
                })
                .expect("register over TLS");
            if verify_tls {
                // wait_reg would panic on Failed, which is what we want here.
                loop {
                    let event = rx
                        .recv_timeout(Duration::from_secs(15))
                        .expect("timed out waiting for the TLS registration to fail");
                    if let SipEvent::Registration { state, reason, .. } = event
                        && state != RegState::Registering
                    {
                        assert_eq!(state, RegState::Failed, "untrusted certificate accepted");
                        println!("TLS registration refused as expected: {reason:?}");
                        break;
                    }
                }
            } else {
                wait_reg(RegState::Registered);
                engine
                    .unregister(&format!("1001@127.0.0.1:{tls_port}"))
                    .expect("unregister");
                wait_reg(RegState::Unregistered);
            }
        }

        engine.shutdown();
    }
}
