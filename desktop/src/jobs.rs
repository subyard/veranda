//! What the window does on this computer for its yards, and what waits for it. It is one record, so
//! nothing that belongs to one job or one yard counts for another.
use crate::linking::{App, Job};
use crate::state::StateKey;

struct Running<T> {
    serial: u64,
    key: StateKey,
    job: Job,
    /// Where only the success of this job leads.
    then: Option<T>,
}
/// A look at this computer.
struct Looking {
    serial: u64,
    of: Wish,
    /// Something was done since it began.
    outdated: bool,
}
/// The next look.
struct Wish {
    key: StateKey,
    /// It may ask Herdr, which starts it.
    ask: bool,
    pressed: bool,
    /// The page was read, so the look can begin.
    read: bool,
    /// What the row says until it ends.
    says: Option<(App, String)>,
}
pub struct Jobs<T> {
    serial: u64,
    job: Option<Running<T>>,
    /// At most one for each yard.
    looks: Vec<Looking>,
    wish: Option<Wish>,
    next: Option<(StateKey, T)>,
}
impl<T> Default for Jobs<T> {
    fn default() -> Self {
        Self {
            serial: 0,
            job: None,
            looks: vec![],
            wish: None,
            next: None,
        }
    }
}
impl<T> Jobs<T> {
    fn number(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
    /// The user wants to know how things are. It counts for this yard and its next read.
    pub fn press(&mut self, key: &StateKey) {
        self.wish = Some(Wish {
            key: key.clone(),
            ask: true,
            pressed: true,
            read: false,
            says: Job::Look { ask: true }.working(),
        });
    }
    /// The page of this yard was read.
    pub fn read(&mut self, key: &StateKey) {
        match self.wish.as_mut().filter(|wish| wish.key == *key) {
            Some(wish) => wish.read = true,
            None => {
                self.wish = Some(Wish {
                    key: key.clone(),
                    ask: false,
                    pressed: false,
                    read: true,
                    says: None,
                });
            }
        }
    }
    /// The read failed, and a later one is not what the user waits for.
    pub fn unread(&mut self) {
        self.wish.take_if(|wish| !wish.read);
    }
    /// Another page is open. What waited for the one before is not wanted any more.
    pub fn left(&mut self, open: Option<&StateKey>) {
        self.wish.take_if(|wish| Some(&wish.key) != open);
        self.next.take_if(|(key, _)| Some(&*key) != open);
    }

    /// The user waits for something.
    pub fn busy(&self) -> bool {
        let asks = |look: &Looking| look.of.ask && !look.outdated;
        self.job.is_some() || self.looks.iter().any(asks)
    }
    /// What the row of an app says meanwhile.
    pub fn working(&self, key: &StateKey) -> Option<(App, String)> {
        let job = self.job.as_ref().filter(|running| running.key == *key);
        let mut looks = self.looks.iter().filter(|look| !look.outdated);
        let look = looks.find(|look| look.of.key == *key);
        let wish = self.wish.as_ref().filter(|wish| wish.read);
        let wish = wish.filter(|wish| wish.key == *key);
        job.and_then(|running| running.job.working())
            .or_else(|| look?.of.says.clone())
            .or_else(|| wish?.says.clone())
    }

    /// Begins a job, or not while the user waits for another one: then nothing follows either.
    pub fn start(&mut self, key: StateKey, job: Job, then: Option<T>) -> Option<u64> {
        if self.busy() {
            return None;
        }
        for look in &mut self.looks {
            look.outdated |= look.of.key == key;
        }
        let serial = self.number();
        self.job = Some(Running {
            serial,
            key,
            job,
            then,
        });
        Some(serial)
    }
    /// The end of a job. A look at what it did comes next.
    /// `reported` is whether its row now says what is wrong.
    pub fn ended(&mut self, serial: u64, done: bool, reported: bool) -> Option<(StateKey, Job)> {
        let running = self.job.take_if(|running| running.serial == serial)?;
        let Running { key, job, then, .. } = running;
        if let Some(then) = then.filter(|_| done) {
            self.next = Some((key.clone(), then));
        }
        // What was done needs the last word of Herdr. After another job it would start it again.
        let ask = matches!(job, Job::Connect { .. } | Job::RemoveMachine { .. });
        let ends = matches!(job, Job::EndService);
        // One service of Herdr serves all yards, so an older press in any of them would start it again.
        if let Some(wish) = self.wish.as_mut().filter(|_| ends) {
            (wish.ask, wish.pressed, wish.says) = (false, false, None);
        }
        match &mut self.wish {
            // A press from before this end knows nothing of what the job reported, so that stays.
            Some(wish) if wish.key == key => {
                wish.ask |= ask;
                wish.pressed &= !reported;
                wish.read = true;
            }
            // The user has gone to another yard.
            Some(_) => {}
            None => {
                self.wish = Some(Wish {
                    key: key.clone(),
                    ask,
                    pressed: false,
                    read: true,
                    says: job.working(),
                });
            }
        }
        Some((key, job))
    }

    /// The look to begin now, and whether it asks Herdr. It waits for a job and for the look before.
    pub fn look(&mut self) -> Option<(u64, StateKey, bool)> {
        if self.job.is_some() {
            return None;
        }
        let looks = &self.looks;
        let of = self
            .wish
            .take_if(|wish| wish.read && !looks.iter().any(|look| look.of.key == wish.key))?;
        let serial = self.number();
        let begun = (serial, of.key.clone(), of.ask);
        self.looks.push(Looking {
            serial,
            of,
            outdated: false,
        });
        Some(begun)
    }
    /// The end of a look: its yard and whether the user had asked. None if its answer is too old.
    pub fn looked(&mut self, serial: u64) -> Option<(StateKey, bool)> {
        let place = self.looks.iter().position(|look| look.serial == serial)?;
        let look = self.looks.remove(place);
        (!look.outdated).then_some((look.of.key, look.of.pressed))
    }

    /// What follows an operation that ended, in place of what waited before. Without it that stays.
    pub fn follow(&mut self, next: Option<(StateKey, T)>) {
        self.next = next.or(self.next.take());
    }
    pub fn next(&self) -> Option<&T> {
        self.next.as_ref().map(|(_, next)| next)
    }
    pub fn take_next(&mut self) -> Option<(StateKey, T)> {
        self.next.take()
    }
}

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
