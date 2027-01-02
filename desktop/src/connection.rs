//! An environment that needs a connection on its host, such as GitHub: its form, which steps are
//! done, and what a yard offers next.
use crate::secret::{environment, GITHUB};
use crate::status::Icon;
use veranda_lib::client::Profile;
use veranda_lib::functions::Subyard;
use veranda_lib::profile_setup::{enable, Form, Git, Next, Operation, Progress, Step, USE_FOR_GIT};

/// The environments of a yard that need a connection, each with its form or why there is none.
pub fn forms(subyard: &Subyard, profiles: &[Profile]) -> Vec<(String, Result<Form, String>)> {
    let form = |profile: &Profile| {
        let form = match Form::of(subyard, profile) {
            Ok(form) => Ok(form?),
            // Without this function the host tells of no form, so only the known one is missed.
            Err(_) if !profile.has_form() && profile.name() != GITHUB => return None,
            Err(unavailable) => Err(unavailable.text),
        };
        Some((profile.name().to_owned(), form))
    };
    profiles.iter().filter_map(form).collect()
}

/// An environment of the open yard that needs a connection.
pub struct Connection {
    pub profile: String,
    /// None where Veranda does not understand it.
    pub form: Option<Form>,
    pub shown: Shown,
    /// The newest answer of the host shows none.
    pub missing: bool,
    /// Nothing changed since the answer of the host.
    pub current: bool,
}

/// The one button that leads on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lead {
    /// The form.
    Connect(String),
    Plan(&'static str, Operation),
}
/// The switch for everything after the connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    pub on: bool,
    /// The plan of the other position, or why there is none now.
    pub change: Result<Operation, String>,
}
/// What the page says about one connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub icon: Icon,
    pub title: String,
    pub text: String,
    pub button: Option<Lead>,
    /// Asks the host again.
    pub again: bool,
    pub switch: Option<Switch>,
}

/// `progress` is what the host answered last, and `None` while it is asked for the first time.
pub fn shown(profile: &str, form: &Result<Form, String>, progress: Option<&Progress>) -> Shown {
    let name = environment(profile);
    let title = format!("{name} connection");
    let plain = |icon, text: &str| Shown {
        icon,
        title: title.clone(),
        text: text.into(),
        button: None,
        again: false,
        switch: None,
    };
    if let Err(reason) = form {
        return plain(Icon::Info, reason);
    }
    let Some(progress) = progress else {
        return plain(Icon::Unknown, "being checked");
    };
    let connect = || Lead::Connect(format!("Connect {name}…"));
    let next = progress.next();
    let (icon, button) = match next {
        Next::Connect | Next::TryConnect => (Icon::Info, Some(connect())),
        Next::Enable if progress.git.as_ref().is_none_or(wanted) => (
            Icon::Attention,
            Some(Lead::Plan("Set up this yard…", enable(profile))),
        ),
        // The switch leads on, and nobody has asked for more.
        Next::Enable => (Icon::Info, None),
        Next::SaveGit => {
            let git = progress.git.as_ref().filter(|git| !git.chosen());
            let plan = git.and_then(|git| git.turn_on.clone().ok());
            (
                Icon::Info,
                plan.map(|plan| Lead::Plan("Use it for Git…", plan)),
            )
        }
        Next::ApplyGit => {
            let plan = progress.git.as_ref().and_then(|git| git.apply.clone());
            (
                Icon::Attention,
                plan.map(|plan| Lead::Plan("Update this yard…", plan)),
            )
        }
        Next::CheckAgain => (Icon::Unknown, None),
        Next::Nothing => (Icon::Ok, None),
    };
    Shown {
        button,
        again: matches!(next, Next::CheckAgain | Next::TryConnect),
        switch: progress
            .git
            .as_ref()
            .map(|git| switch(profile, progress, git)),
        ..plain(icon, progress.text())
    }
}
/// Whether the host shows no connection. It can have one that it cannot use, so this is a reason to
/// offer a look at the connection and not to send anybody to the form. An earlier answer says
/// nothing: the user can have connected since.
pub fn missing(progress: Option<&Progress>, current: bool) -> bool {
    current && progress.is_some_and(|all| matches!(all.next(), Next::Connect | Next::TryConnect))
}
/// Somebody wants Git in the yard to use it.
fn wanted(git: &Git) -> bool {
    git.saved == Step::Done
}
fn switch(profile: &str, progress: &Progress, git: &Git) -> Switch {
    let on = wanted(git);
    let blocked = |reason: &str| Err(reason.to_owned());
    let change = match (&git.saved, &progress.connected, &progress.enabled) {
        (Step::Unknown(_), ..) => match &git.turn_on {
            Err(reason) => blocked(reason),
            Ok(_) => blocked("Veranda cannot tell how this is set now. Check again."),
        },
        // The way back does not depend on the connection.
        (Step::Done, ..) => git.turn_off.clone().map_err(str::to_owned),
        (_, Step::NotDone, _) => blocked("Connect it first."),
        (_, Step::Unknown(_), _) if progress.next() == Next::TryConnect => {
            blocked("Connect it first.")
        }
        (_, Step::Unknown(_), _) if progress.next() == Next::ApplyGit => {
            blocked("Update this yard first.")
        }
        (_, Step::Unknown(_), _) | (_, _, Step::Unknown(_)) => {
            blocked("Veranda cannot tell what is done already. Check again.")
        }
        // Each step is a plan of its own, and this is the first that is open.
        (_, _, Step::NotDone) => Ok(enable(profile)),
        _ => git.turn_on.clone().map_err(str::to_owned),
    };
    Switch { on, change }
}
/// The name of the switch.
pub const SWITCH: &str = USE_FOR_GIT;

#[cfg(test)]
#[path = "connection_tests.rs"]
mod tests;
