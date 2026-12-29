//! When a read began. An answer shows a state that is at least as new as this, while its arrival
//! says nothing: a change can have happened in between.
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReadStart(Instant);

impl ReadStart {
    /// Makes a read and says when it began. There is no other way to get this value.
    pub fn before<T>(read: impl FnOnce() -> T) -> (Self, T) {
        let started = Self(Instant::now());
        (started, read())
    }
    /// Whether the read began at this time or later.
    pub fn since(self, time: Instant) -> bool {
        self.0 >= time
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ends_during_a_read_is_not_in_its_answer() {
        let before = Instant::now();
        let (started, ended) = ReadStart::before(|| {
            std::thread::sleep(std::time::Duration::from_millis(2));
            Instant::now()
        });
        assert!(started.since(before) && !started.since(ended));
    }
}
