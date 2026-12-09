//! In-memory engine that simulates registration and call progress.
//!
//! It sends no network traffic and plays no audio. It exists so the UI and
//! command layer can be developed and tested before PJSIP is wired in.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use super::{
    AccountConfig, CallId, CallState, EventSink, RegState, SipEngine, SipEvent, SipResult,
};

struct Call {
    remote: String,
    state: CallState,
}

type Calls = Arc<Mutex<HashMap<CallId, Call>>>;

pub struct MockEngine {
    sink: EventSink,
    accounts: Vec<String>,
    next_id: CallId,
    calls: Calls,
}

impl MockEngine {
    pub fn new(sink: EventSink) -> Self {
        Self {
            sink,
            accounts: Vec::new(),
            next_id: 1,
            calls: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn emit_registration(&self, state: RegState, account: String) {
        (self.sink)(SipEvent::Registration {
            state,
            account,
            reason: None,
        });
    }
}

/// Moves a call from `from` to `to` and emits the change. Returns false if the
/// call is gone or no longer in `from` (for example, it was hung up meanwhile).
fn advance(calls: &Calls, sink: &EventSink, id: CallId, from: CallState, to: CallState) -> bool {
    let remote = {
        let mut calls = calls.lock().unwrap();
        match calls.get_mut(&id) {
            Some(call) if call.state == from => {
                call.state = to;
                call.remote.clone()
            }
            _ => return false,
        }
    };
    (sink)(SipEvent::Call {
        id,
        state: to,
        remote,
        account: None,
    });
    true
}

impl SipEngine for MockEngine {
    fn register(&mut self, account: AccountConfig) -> SipResult<()> {
        if account.username.trim().is_empty() || account.domain.trim().is_empty() {
            return Err("Username and domain are required".into());
        }
        let aor = account.aor();
        if !self.accounts.contains(&aor) {
            self.accounts.push(aor.clone());
        }
        self.emit_registration(RegState::Registering, aor.clone());

        let sink = self.sink.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(600));
            (sink)(SipEvent::Registration {
                state: RegState::Registered,
                account: aor,
                reason: None,
            });
        });
        Ok(())
    }

    fn unregister(&mut self, account: &str) -> SipResult<()> {
        if let Some(index) = self.accounts.iter().position(|a| a == account) {
            let aor = self.accounts.remove(index);
            self.emit_registration(RegState::Unregistered, aor);
        }
        Ok(())
    }

    fn make_call(&mut self, target: &str) -> SipResult<CallId> {
        if self.accounts.is_empty() {
            return Err("No account registered".into());
        }
        if target.is_empty() {
            return Err("Enter a number to call".into());
        }

        let id = self.next_id;
        self.next_id += 1;
        self.calls.lock().unwrap().insert(
            id,
            Call {
                remote: target.to_string(),
                state: CallState::Calling,
            },
        );
        (self.sink)(SipEvent::Call {
            id,
            state: CallState::Calling,
            remote: target.to_string(),
            account: None,
        });

        let calls = self.calls.clone();
        let sink = self.sink.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(800));
            if !advance(&calls, &sink, id, CallState::Calling, CallState::Ringing) {
                return;
            }
            thread::sleep(Duration::from_millis(1500));
            advance(&calls, &sink, id, CallState::Ringing, CallState::Active);
        });
        Ok(id)
    }

    fn answer(&mut self, id: CallId) -> SipResult<()> {
        if advance(
            &self.calls,
            &self.sink,
            id,
            CallState::Incoming,
            CallState::Active,
        ) {
            Ok(())
        } else {
            Err("No incoming call to answer".into())
        }
    }

    fn hangup(&mut self, id: CallId) -> SipResult<()> {
        let call = self.calls.lock().unwrap().remove(&id);
        match call {
            Some(call) => {
                (self.sink)(SipEvent::Call {
                    id,
                    state: CallState::Ended,
                    remote: call.remote,
                    account: None,
                });
                Ok(())
            }
            None => Err("Call not found".into()),
        }
    }

    fn set_hold(&mut self, id: CallId, hold: bool) -> SipResult<()> {
        let (from, to) = if hold {
            (CallState::Active, CallState::Held)
        } else {
            (CallState::Held, CallState::Active)
        };
        if advance(&self.calls, &self.sink, id, from, to) {
            Ok(())
        } else {
            Err("Call cannot change hold state right now".into())
        }
    }

    fn send_dtmf(&mut self, id: CallId, digits: &str) -> SipResult<()> {
        if !self.calls.lock().unwrap().contains_key(&id) {
            return Err("Call not found".into());
        }
        if !digits
            .chars()
            .all(|c| c.is_ascii_digit() || "*#ABCD".contains(c))
        {
            return Err("Invalid DTMF digits".into());
        }
        Ok(())
    }

    // The mock never produces incoming calls, so these have nothing to act on.
    fn set_dnd(&mut self, _enabled: bool) {}

    fn set_auto_answer(&mut self, _enabled: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sip::Transport;
    use std::sync::mpsc;

    fn next_call_state(rx: &mpsc::Receiver<SipEvent>) -> CallState {
        loop {
            match rx.recv_timeout(Duration::from_secs(5)).expect("event") {
                SipEvent::Call { state, .. } => return state,
                _ => continue,
            }
        }
    }

    #[test]
    fn outgoing_call_progresses_holds_and_ends() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let mut engine = MockEngine::new(Arc::new(move |event| {
            let _ = tx.lock().unwrap().send(event);
        }));

        assert!(
            engine.make_call("100").is_err(),
            "calling requires an account"
        );

        engine
            .register(AccountConfig {
                display_name: "Test".into(),
                username: "1001".into(),
                domain: "pbx.example.com".into(),
                password: String::new(),
                transport: Transport::Udp,
                media_encryption: Default::default(),
            })
            .unwrap();

        let id = engine.make_call("100").unwrap();
        assert_eq!(next_call_state(&rx), CallState::Calling);
        assert_eq!(next_call_state(&rx), CallState::Ringing);
        assert_eq!(next_call_state(&rx), CallState::Active);

        engine.send_dtmf(id, "12#").unwrap();
        assert!(engine.send_dtmf(id, "x").is_err());

        engine.set_hold(id, true).unwrap();
        assert_eq!(next_call_state(&rx), CallState::Held);
        engine.set_hold(id, false).unwrap();
        assert_eq!(next_call_state(&rx), CallState::Active);

        engine.hangup(id).unwrap();
        assert_eq!(next_call_state(&rx), CallState::Ended);
        assert!(engine.hangup(id).is_err());
    }
}
