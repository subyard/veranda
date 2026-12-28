//! Everything the window says about the administrator password: in the review, in the dialog and
//! after a refusal. The widgets only show it.
use std::fmt;
use veranda_lib::askpass::Problem;
use veranda_lib::client::{OperationPlan, Step};
use veranda_lib::plan_facts::Privilege;
use veranda_lib::protected;
use veranda_lib::protocol::{NoAuthorization, RootAuthorization, RootUse};

/// The step of `init` that can stop for a restart of the host. Subyard names it only as text.
const NETWORK_STEP: &str = "init.stage.network";

/// Whose administrator password it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    Here,
    /// By the name that the user knows.
    Server(&'a str),
}
impl fmt::Display for Place<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Here => "this computer",
            Self::Server(name) => name,
        })
    }
}
impl Place<'_> {
    fn first_word(self) -> String {
        match self {
            Self::Here => "This computer".into(),
            Self::Server(name) => name.into(),
        }
    }
}

/// Why this Veranda cannot ask for the password of this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Obstacle {
    pub helper: Option<Problem>,
    /// Subyard never asks then.
    pub started_over_ssh: bool,
}
impl Obstacle {
    /// `helper` is what [`veranda_lib::client::Client`] reports about its helper program.
    pub fn new(helper: Option<Problem>) -> Self {
        Self {
            helper,
            started_over_ssh: std::env::var_os("SSH_CONNECTION").is_some(),
        }
    }
    /// The cause and the way out, as far as Veranda or the owner knows them.
    fn text(self, reason: Option<&NoAuthorization>) -> &'static str {
        if self.started_over_ssh {
            "Veranda was started over SSH, where it cannot ask for the administrator password. Open Veranda on this computer's own desktop, or add this computer as a server."
        } else if matches!(self.helper, Some(Problem::Missing | Problem::Unsafe))
            || reason == Some(&NoAuthorization::UnsafeHelper)
        {
            "The part of Veranda that asks for the administrator password is missing or could be changed by others. Reinstall Veranda."
        } else {
            "Veranda cannot ask for the administrator password now. Restart Veranda and plan again."
        }
    }
}

/// What a review says about administrator rights before the confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: Option<String>,
    /// The IDs of the steps to mark.
    pub steps: Vec<String>,
    /// The operation can stop for a restart of the host.
    pub restart: Option<String>,
    /// False if the operation cannot get the rights that it needs.
    pub confirm: bool,
}

/// How the password would reach the host of a plan.
enum Way {
    Helper(Obstacle),
    /// Over a stream made for it, if its owner asks for the password.
    Stream(protected::Password),
    /// The host does not take one, for this reason.
    Closed(String),
}

impl Notice {
    /// For a plan of an ordinary session.
    pub fn of_session(plan: &OperationPlan, place: Place, obstacle: Obstacle) -> Self {
        let way = match (place, plan.no_password()) {
            (_, Some(answer)) => Way::Closed(answer.text.clone()),
            (Place::Here, None) => Way::Helper(obstacle),
            // Such a plan is made again on a stream before its review.
            (Place::Server(_), None) => Way::Stream(protected::Password::NotNeeded),
        };
        Self::new(plan.privilege(), plan.steps(), place, &way)
    }
    /// For a plan of a `RootPassword` stream.
    pub fn of_stream(plan: &protected::Plan, place: Place) -> Self {
        let review = plan.review();
        let way = Way::Stream(plan.password());
        Self::new(review.privilege(), review.steps(), place, &way)
    }

    fn new(privilege: Option<&Privilege>, steps: &[Step], place: Place, way: &Way) -> Self {
        let mut notice = Self {
            text: None,
            steps: vec![],
            restart: restart(steps, place),
            confirm: true,
        };
        if let Way::Stream(asked @ (protected::Password::Needed | protected::Password::Optional)) =
            way
        {
            let mut text = format!("After you confirm, Veranda asks for the administrator password of {place} and sends it once.");
            if *asked == protected::Password::Optional {
                text.push_str(" The operation may turn out not to need it.");
            }
            notice.text = Some(text);
        }
        let Some(privilege) = privilege.filter(|privilege| privilege.root != RootUse::None) else {
            return notice;
        };
        notice.steps = steps
            .iter()
            .map(Step::id)
            .filter(|id| privilege.steps.iter().any(|step| step == id))
            .map(str::to_owned)
            .collect();
        if notice.text.is_some() {
            return notice;
        }
        // What a newer Subyard says is no promise that the rights are needed.
        let required = privilege.root == RootUse::Required;
        let marked = if notice.steps.is_empty() {
            "some steps"
        } else {
            "the marked steps"
        };
        notice.text = Some(match (&privilege.authorization, way) {
            (Some(RootAuthorization::Ready), _) => {
                let uses = if required { "Uses" } else { "May use" };
                format!("{uses} administrator rights for {marked}. No password is asked.")
            }
            (Some(RootAuthorization::Unavailable), _)
                if privilege.reason.as_ref() == Some(&NoAuthorization::NoSudo) =>
            {
                notice.confirm = !required;
                let place = place.first_word();
                format!("{place} has no sudo, so Subyard cannot do {marked}.")
            }
            (_, Way::Closed(answer)) => {
                format!("Subyard needs administrator rights for {marked}, but Veranda cannot send a password to {place}. {answer}")
            }
            (Some(RootAuthorization::Unavailable), Way::Helper(obstacle))
                if *obstacle != Obstacle::default()
                    || matches!(
                        privilege.reason.as_ref(),
                        Some(NoAuthorization::NoHelper | NoAuthorization::UnsafeHelper)
                    ) =>
            {
                notice.confirm = !required;
                obstacle.text(privilege.reason.as_ref()).into()
            }
            (Some(RootAuthorization::Prompt), Way::Helper(_)) => {
                let asks = if required { "Asks" } else { "May ask" };
                format!("{asks} for the administrator password of {place}, for {marked}.")
            }
            _ => format!("Subyard may need administrator rights on {place} for {marked}."),
        });
        notice
    }
}

/// Taken from the plan, because the refusal that follows has no code.
fn restart(steps: &[Step], place: Place) -> Option<String> {
    let stops = steps.iter().any(|step| {
        step.id() == NETWORK_STEP && step.decision() != "skip" && step.desired().contains("reboot")
    });
    stops.then(|| {
        let first = place.first_word();
        format!("{first} may have to be restarted during this operation. The operation then stops. Restart {place} and plan again; the administrator password is asked once more.")
    })
}

#[cfg(test)]
#[path = "password_tests.rs"]
mod tests;
