//! SIP engine abstraction.
//!
//! Everything above this module (commands, UI) talks to [`SipEngine`] and
//! receives [`SipEvent`]s. `pjsip::PjsipEngine` is the real engine; builds
//! without a PJSIP install fall back to [`mock::MockEngine`].

#[cfg(any(not(has_pjsip), test))]
pub mod mock;
#[cfg(has_pjsip)]
pub mod pjsip;

use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub type CallId = u32;
pub type SipResult<T> = Result<T, String>;

/// Callback the engine uses to push events to the UI. Called from engine threads.
pub type EventSink = Arc<dyn Fn(SipEvent) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Udp,
    Tcp,
    Tls,
}

/// SRTP policy for call audio.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaEncryption {
    #[default]
    Disabled,
    Optional,
    Mandatory,
}

/// Account settings. The password is accepted from the UI but never
/// serialized, so it cannot reach the settings file or be echoed back to the
/// webview; there is no `Debug` impl, to keep it out of logs.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountConfig {
    pub display_name: String,
    pub username: String,
    pub domain: String,
    #[serde(default, skip_serializing)]
    pub password: String,
    pub transport: Transport,
    #[serde(default)]
    pub media_encryption: MediaEncryption,
}

/// An audio codec the engine can offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Codec {
    /// For example `PCMU/8000/1`.
    pub id: String,
    pub enabled: bool,
}

/// A sound device as listed by the engine.
#[derive(Debug, Clone, Serialize)]
pub struct AudioDevice {
    pub name: String,
    pub input: bool,
    pub output: bool,
}

impl AccountConfig {
    /// Address of record, e.g. `1001@pbx.example.com`.
    pub fn aor(&self) -> String {
        format!("{}@{}", self.username.trim(), self.domain.trim())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RegState {
    Unregistered,
    Registering,
    Registered,
    #[cfg_attr(
        not(has_pjsip),
        allow(dead_code, reason = "the mock engine never fails")
    )]
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CallState {
    Calling,
    Ringing,
    Incoming,
    Active,
    Held,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    not(has_pjsip),
    allow(dead_code, reason = "the mock engine has no presence")
)]
pub enum PresenceState {
    Unknown,
    Online,
    Offline,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SipEvent {
    Registration {
        state: RegState,
        account: String,
        reason: Option<String>,
    },
    Call {
        id: CallId,
        state: CallState,
        remote: String,
        /// The account the call is on, when the engine knows.
        account: Option<String>,
    },
    /// Online status of a watched contact.
    #[cfg_attr(
        not(has_pjsip),
        allow(dead_code, reason = "the mock engine has no presence")
    )]
    Presence {
        remote: String,
        state: PresenceState,
        note: Option<String>,
    },
    /// Voicemail status from the server.
    #[cfg_attr(
        not(has_pjsip),
        allow(dead_code, reason = "the mock engine has no voicemail")
    )]
    Voicemail {
        account: String,
        waiting: bool,
        new: u32,
    },
    /// A text message from `remote`. Turned into a saved chat message
    /// before it reaches the UI.
    #[cfg_attr(
        not(has_pjsip),
        allow(dead_code, reason = "the mock engine has no messaging")
    )]
    Message { remote: String, text: String },
    /// A message to `remote` that the server or the far end refused.
    #[cfg_attr(
        not(has_pjsip),
        allow(dead_code, reason = "the mock engine has no messaging")
    )]
    MessageFailed { remote: String, reason: String },
    /// Result of a transfer started on call `id`.
    #[cfg_attr(
        not(has_pjsip),
        allow(dead_code, reason = "the mock engine cannot transfer")
    )]
    Transfer {
        id: CallId,
        ok: bool,
        reason: Option<String>,
    },
}

const UNSUPPORTED: &str = "Not available in this build";

pub trait SipEngine: Send {
    /// Registers an account, replacing one with the same address. Several
    /// accounts can be registered at once.
    fn register(&mut self, account: AccountConfig) -> SipResult<()>;
    /// Unregisters the account with this address (`user@domain`).
    fn unregister(&mut self, account: &str) -> SipResult<()>;
    /// Chooses the account outgoing calls and messages are sent from.
    fn set_default_account(&mut self, _account: &str) -> SipResult<()> {
        Ok(())
    }
    fn make_call(&mut self, target: &str) -> SipResult<CallId>;
    fn answer(&mut self, id: CallId) -> SipResult<()>;
    fn hangup(&mut self, id: CallId) -> SipResult<()>;
    fn set_hold(&mut self, id: CallId, hold: bool) -> SipResult<()>;
    fn send_dtmf(&mut self, id: CallId, digits: &str) -> SipResult<()>;
    /// Do Not Disturb: incoming calls are rejected with 486 Busy Here.
    fn set_dnd(&mut self, enabled: bool);
    /// Auto Answer: incoming calls are answered without user action.
    fn set_auto_answer(&mut self, enabled: bool);
    /// Hangs up calls and unregisters. Called once when the app exits.
    fn shutdown(&mut self) {}
    /// Blind transfer: the far end of `id` is told to call `target`.
    fn transfer(&mut self, _id: CallId, _target: &str) -> SipResult<()> {
        Err(UNSUPPORTED.into())
    }
    /// Attended transfer: connects the far ends of `id` and `to`.
    fn transfer_to_call(&mut self, _id: CallId, _to: CallId) -> SipResult<()> {
        Err(UNSUPPORTED.into())
    }
    /// Joins all calls into one conversation, resuming held ones.
    fn set_conference(&mut self, _enabled: bool) -> SipResult<()> {
        Err(UNSUPPORTED.into())
    }
    /// Records both sides of every call to a WAV file. Stops by itself when
    /// the last call ends.
    fn start_recording(&mut self, _path: &std::path::Path) -> SipResult<()> {
        Err(UNSUPPORTED.into())
    }
    fn stop_recording(&mut self) {}
    /// Replaces the contacts whose online status is watched.
    fn set_buddies(&mut self, _targets: &[String]) {}
    /// Sends a text message to a number or SIP address.
    fn send_message(&mut self, _target: &str, _text: &str) -> SipResult<()> {
        Err(UNSUPPORTED.into())
    }
    /// Rings with this WAV file instead of the built-in tone; `None`
    /// restores the tone.
    fn set_ringtone(&mut self, _path: Option<&std::path::Path>) -> SipResult<()> {
        Ok(())
    }
    /// Whether accounts registered from now on use ICE for media.
    fn set_ice(&mut self, _enabled: bool) {}
    /// STUN server for media (`host` or `host:port`); empty turns it off.
    fn set_stun(&mut self, _server: &str) -> SipResult<()> {
        Ok(())
    }
    /// Every codec, in the order it is offered; disabled ones last.
    fn codecs(&self) -> Vec<Codec> {
        Vec::new()
    }
    /// Enables exactly these codecs, preferred first. An empty list keeps
    /// the engine's own choice.
    fn set_codecs(&mut self, _enabled: &[String]) -> SipResult<()> {
        Ok(())
    }
    fn audio_devices(&self) -> Vec<AudioDevice> {
        Vec::new()
    }
    /// Selects devices by name; `None` or an unknown name means the default.
    fn set_audio_devices(&mut self, _input: Option<&str>, _output: Option<&str>) -> SipResult<()> {
        Ok(())
    }
    /// Output device that incoming calls ring on; `None` rings on the call
    /// audio device.
    fn set_ring_device(&mut self, _output: Option<&str>) -> SipResult<()> {
        Ok(())
    }
    /// 1.0 is unchanged; a mic level of 0.0 mutes.
    fn set_levels(&mut self, _mic: f32, _speaker: f32) {}
}
