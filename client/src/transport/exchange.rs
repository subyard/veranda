//! The phase of one protected stream. Its reader, its writes, cancel, expiry and the end of its
//! process all pass through this one lock, so one of them always comes first.
use super::input::Input;
use super::*;
use std::sync::{MutexGuard, PoisonError};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Planning,
    /// The owner answered the plan and now says nothing until the execution.
    Reviewed,
    Executing {
        /// `inputBytes` were announced, so `input.ready` is to come.
        value: bool,
    },
    Ready,
    Sending,
    Sent,
    /// The input is closed, so nothing is sent any more. The owner can still answer.
    Ended(End),
}

/// Why the client closed the input. The first cause stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Cancelled,
    TimedOut,
    Expired,
    /// The owner left the contract.
    Broken,
    Closed,
}

/// How much of what was to be sent the owner may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Progress {
    Nothing,
    Part,
    All,
}

struct State {
    phase: Phase,
    input: Option<Arc<Input>>,
    /// The longest link the owner may return now.
    max_link: usize,
}

pub(super) struct Exchange(Mutex<State>);

impl Exchange {
    pub(super) fn new(input: Input) -> Self {
        Self(Mutex::new(State {
            phase: Phase::Planning,
            input: Some(Arc::new(input)),
            max_link: 0,
        }))
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Admits the execution of a plan that is neither ended nor expired, once.
    pub(super) fn execute(&self, expires: Instant, value: bool, max_link: usize) -> bool {
        let mut state = self.state();
        if state.phase != Phase::Reviewed {
            return false;
        }
        if Instant::now() >= expires {
            state.end(End::Expired);
            return false;
        }
        state.phase = Phase::Executing { value };
        state.max_link = max_link;
        true
    }

    /// The owner sent a response. False if none was due, which ends the exchange.
    pub(super) fn answered(&self) -> bool {
        let mut state = self.state();
        match state.phase {
            Phase::Planning => state.phase = Phase::Reviewed,
            Phase::Reviewed => return state.broken(),
            // It does not want the rest of the bytes.
            Phase::Ready | Phase::Sending => state.end(End::Closed),
            _ => {}
        }
        true
    }
    /// The owner asks for the bytes. False if it may not, which ends the exchange.
    pub(super) fn ready(&self) -> bool {
        let mut state = self.state();
        match state.phase {
            Phase::Executing { value: true } => state.phase = Phase::Ready,
            // It did not know yet, and gets nothing.
            Phase::Ended(_) => {}
            _ => return state.broken(),
        }
        true
    }
    /// The owner announces a link: one at most, and none before the execution. False if it is
    /// not allowed, which ends the exchange.
    pub(super) fn link(&self, size: u64) -> bool {
        let mut state = self.state();
        let limit = std::mem::take(&mut state.max_link);
        (1..=limit as u64).contains(&size) || state.broken()
    }

    /// Closes the input. When this returns, no further byte is handed to the owner.
    pub(super) fn end(&self, cause: End) {
        self.state().end(cause);
    }
    /// The plan expired. False if it is being executed.
    pub(super) fn expire(&self) -> bool {
        let mut state = self.state();
        match state.phase {
            Phase::Planning | Phase::Reviewed => state.end(End::Expired),
            Phase::Ended(_) => {}
            _ => return false,
        }
        true
    }
    pub(super) fn ended(&self) -> Option<End> {
        match self.state().phase {
            Phase::Ended(cause) => Some(cause),
            _ => None,
        }
    }

    /// Hands the bytes to the owner until they are taken, the exchange ends or `limit` passes,
    /// which ends it too.
    pub(super) fn send(&self, bytes: &[u8], limit: Duration) -> Progress {
        if bytes.is_empty() {
            // The request did not fit into a frame.
            self.end(End::Closed);
            return Progress::Nothing;
        }
        let deadline = Instant::now() + limit;
        let (mut sent, mut started) = (0, false);
        while sent < bytes.len() {
            if Instant::now() >= deadline {
                self.end(End::TimedOut);
                break;
            }
            let mut state = self.state();
            let Some(input) = state.input.clone() else {
                break;
            };
            if state.phase == Phase::Ready {
                state.phase = Phase::Sending;
            }
            let Ok(writing) = input.begin(&bytes[sent..]) else {
                state.end(End::Closed);
                break;
            };
            drop(state);
            match writing.finish(deadline) {
                Ok(taken) => sent += taken,
                Err(error) => {
                    // The owner may have a part of what was withdrawn.
                    started = true;
                    self.end(match error.kind() {
                        std::io::ErrorKind::TimedOut => End::TimedOut,
                        _ => End::Closed,
                    });
                }
            }
        }
        if sent == bytes.len() {
            let mut state = self.state();
            if state.phase == Phase::Sending {
                state.phase = Phase::Sent;
            }
            Progress::All
        } else if started || sent > 0 {
            Progress::Part
        } else {
            Progress::Nothing
        }
    }
}

impl State {
    /// The owner left the contract. Ends the exchange before anything else can use it.
    fn broken(&mut self) -> bool {
        self.end(End::Broken);
        false
    }
    fn end(&mut self, cause: End) {
        if let Some(input) = self.input.take() {
            input.stop();
            self.phase = Phase::Ended(cause);
        }
    }
}
