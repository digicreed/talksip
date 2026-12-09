use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use crate::sip::SipEngine;
use crate::storage::Settings;

pub struct AppState {
    pub engine: Mutex<Box<dyn SipEngine>>,
    pub settings: Mutex<Settings>,
    pub muted: AtomicBool,
    /// Number from a `tel:` or `sip:` link the app was started with, until
    /// the UI collects it.
    pub pending_dial: Mutex<Option<String>>,
}

impl AppState {
    pub fn new(engine: Box<dyn SipEngine>, settings: Settings) -> Self {
        Self {
            engine: Mutex::new(engine),
            settings: Mutex::new(settings),
            muted: AtomicBool::new(false),
            pending_dial: Mutex::new(None),
        }
    }
}
