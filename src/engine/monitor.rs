//! Record only the terminal selected by the owner of the suspension.
use super::*;
use crate::inputs::history::{Detail, Location, Output};

type Status = (&'static str, &'static str, Option<u32>);
const UNKNOWN: Status = ("unknown", "unknown", None);
const PROTECTED: Status = ("protected", "unsent", None);
const API_OK: Status = ("api_ok", "api_returned", None);
const BUSY: Status = ("busy", "unsent", None);
const CANCELLED: Status = ("cancel_unsent", "unsent", None);
const UNCERTAIN: Status = ("cancel_unknown", "unknown", None);
#[cfg(test)]
#[test]
fn monitor_failure_and_cancel_stages() {
    use http::Failure::*;
    for (error, started, expected) in [
        (Busy, false, BUSY),
        (Cancelled, false, CANCELLED),
        (Cancelled, true, UNCERTAIN),
        (Timeout, true, ("timeout", "started", None)),
        (Permission, false, ("denied", "unsent", None)),
        (
            Status(503),
            true,
            ("response_error", "responded", Some(503)),
        ),
    ] {
        assert_eq!(
            http_status(http::Outcome {
                result: Err(error),
                started,
                elapsed: Duration::ZERO
            }),
            expected
        )
    }
    use obs::Outcome::*;
    assert_eq!(
        obs_status(Rejected(600)),
        ("response_error", "responded", Some(600))
    );
    assert_eq!(obs_status(Unsent(obs::Failure::Cancelled)), CANCELLED);
    assert_eq!(obs_status(Unknown(obs::Failure::Cancelled)), UNCERTAIN);
    assert_eq!(
        obs_status(ReadFailed(obs::Failure::Timeout)),
        ("timeout", "started", None)
    );
}

pub(super) fn http_status(done: http::Outcome) -> Status {
    use http::Failure::*;
    let stage = if done.started { "started" } else { "unsent" };
    match done.result {
        Ok(n @ 200..=299) if done.started => ("response_ok", "responded", Some(n.into())),
        Ok(_) => UNKNOWN,
        Err(Status(n)) => ("response_error", "responded", Some(n.into())),
        Err(Busy) => BUSY,
        Err(Permission) => ("denied", "unsent", None),
        Err(Invalid | Size) if !done.started => PROTECTED,
        Err(Timeout) => ("timeout", stage, None),
        Err(Cancelled) => {
            if done.started {
                UNCERTAIN
            } else {
                CANCELLED
            }
        }
        Err(_) => ("transport", stage, None),
    }
}
pub(super) fn obs_status(done: obs::Outcome) -> Status {
    use obs::{Failure::*, Outcome::*};
    let stage = if matches!(done, Unsent(_)) {
        "unsent"
    } else {
        "started"
    };
    match done {
        Success => ("response_ok", "responded", None),
        Rejected(n) => ("response_error", "responded", Some(n)),
        Unsent(e) | Unknown(e) | ReadFailed(e) => match e {
            Timeout => ("timeout", stage, None),
            Full => BUSY,
            Cancelled => {
                if stage == "unsent" {
                    CANCELLED
                } else {
                    UNCERTAIN
                }
            }
            PasswordRequired | InvalidBlob | Protect | Unprotect => ("denied", stage, None),
            InvalidEndpoint | Unsupported => PROTECTED,
            Malformed | Lost => ("unknown", stage, None),
            _ => ("transport", stage, None),
        },
    }
}
impl Engine<'_> {
    pub(super) fn observe(&self, run: &Run<'_>, (result, stage, value): Status, bytes: &[u8]) {
        let Some(start) = run.observation.take() else {
            return;
        };
        let detail = match &run.current.actions[run.current.pc] {
            Action::HttpRequest(req) => Detail::Http(req.method, req.profile_id),
            Action::Obs { action, .. } => Detail::Obs(action.label()),
            Action::Midi(action) => Detail::Midi {
                port: action.target(&self.config.config().midi),
                source: None,
                connection: match &run.phase {
                    Phase::Midi(r) => Some(r.connection()),
                    _ => None,
                },
                word: run.word,
            },
            Action::Keyboard(action) => Detail::Keyboard(match action {
                KeyAction::Down(..) => "down",
                KeyAction::Up(_) => "up",
                KeyAction::Tap(..) => "tap",
                KeyAction::Consumer(_) => "consumer",
                KeyAction::ReleaseAll => "release_all",
            }),
            Action::Osc {
                destination_override,
                ..
            } => {
                let t = destination_override
                    .as_ref()
                    .unwrap_or(&self.config.config().osc.default_destination);
                Detail::Osc(Some((t.ip, t.port.get()).into()), bytes.len())
            }
            _ => return,
        };
        let h = self.admission.history();
        let path = run
            .parents
            .iter()
            .chain([&run.current])
            .map(|f| Location {
                chain: f.chain.uuid(),
                pc: f.pc + 1,
                iteration: match f.index() {
                    Some(Value::Int32(n)) => Some(*n),
                    _ => None,
                },
            })
            .collect();
        h.finish(
            Output {
                detail,
                result,
                stage,
                value,
                run: Some(run.key.serial),
                generation: self.settings,
                input: start.link(run.source),
                start,
            },
            bytes,
            Some(path),
        )
    }
    pub(super) fn observe_midi(&self, run: &Run<'_>, out: Outcome) {
        let status = match out {
            Outcome::Success => API_OK,
            Outcome::Failed(n) => ("transport", "api_returned", Some(n)),
            Outcome::Disconnected => ("transport", "unsent", None),
            Outcome::Expired => ("timeout", "unsent", None),
            Outcome::Unknown => UNKNOWN,
            Outcome::Cancelled => {
                if matches!(&run.phase,Phase::Midi(r) if r.started()) {
                    UNCERTAIN
                } else {
                    CANCELLED
                }
            }
        };
        self.observe(run, status, &[])
    }
    pub(super) fn observe_key(
        &self,
        run: &Run<'_>,
        out: Result<KeyOutcome, crate::keyboard::output::Error>,
    ) {
        use crate::keyboard::output::Error::*;
        self.observe(
            run,
            match out {
                Ok(KeyOutcome::Done) => API_OK,
                Ok(KeyOutcome::Busy) | Err(QueueFull | Capacity) => BUSY,
                Ok(KeyOutcome::Released) => Self::key_cancel(run),
                Err(Closed) if !matches!(run.phase, Phase::Keyboard(..)) => {
                    ("protected", "unsent", None)
                }
                Err(Unconfirmed | Closed) => UNKNOWN,
                Err(Rejected) => ("transport", "api_returned", None),
                Err(_) => PROTECTED,
            },
            &[],
        )
    }
    fn key_cancel(run: &Run<'_>) -> Status {
        if run
            .key_picked
            .as_ref()
            .is_some_and(|v| !v.load(std::sync::atomic::Ordering::Acquire))
        {
            CANCELLED
        } else {
            UNCERTAIN
        }
    }
    pub(super) fn abandoned(&self, run: &Run<'_>) {
        match &run.phase {
            Phase::Keyboard(r, false) if run.observation.get().is_some() => match r.try_recv() {
                Ok(done) => self.observe_key(run, done),
                Err(_) => self.observe(run, Self::key_cancel(run), &[]),
            },
            Phase::Sending(bytes, ..) => self.observe(run, CANCELLED, bytes),
            _ => {}
        }
    }
}
