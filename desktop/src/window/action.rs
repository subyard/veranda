//! What the pages of the window ask for. The window decides whether it is done.
use std::cell::RefCell;
use std::rc::Rc;
use subyard_veranda::follow_ups::Left;
use subyard_veranda::sections::Section;
use subyard_veranda::state::Scope;
use veranda_lib::actions::{Action as Planned, Request};
use veranda_lib::local_fleet::YardKey;

#[derive(Clone)]
pub enum Action {
    /// Save a draft of the open object.
    Draft(String, String),
    /// Drop drafts of the open object.
    Forget(Vec<String>),
    App(Box<subyard_veranda::apps::Action>),
    CheckApps,
    CreateWith(Scope, String, Vec<String>),
    Plan(Scope, String, Vec<String>),
    Session(Option<String>, String, bool),
    /// Start or stop a yard of the selected host.
    Power(YardKey, &'static str),
    /// Open a project of the selected yard.
    Project(String, &'static str),
    Open(Section),
    /// Show one setting of the open object.
    Setting(String),
    Select(YardKey),
    /// Name a new yard for the selected host.
    Create,
    /// Name a Git repository to copy into the open yard.
    AddProject,
    /// Name a secret to add to the selected host.
    AddSecret,
    /// Fill in the form of an environment that needs a connection on its host.
    Connect(String),
    /// Take a project out of the open yard.
    RemoveProject(String),
    /// The user did what an operation left to do.
    Done(Left),
    /// Name the repository for the settings of the selected host.
    Repository,
    /// Set the changes of the selected host aside and take the shared settings.
    TakeShared,
    /// Another place to save was chosen in the dialog of a setting.
    Place,
    /// Save the value of a setting for all hosts that share the settings of the selected one.
    SaveForAll(String),
    /// The settings of all hosts, or one of them there.
    Shared(Option<String>),
    /// Ask the Git server for the history of the settings.
    Look,
    /// Read the open host again.
    Read,
}
impl Action {
    /// Asks a host for the plan of a request that the client made or checked.
    pub fn request(connection: Option<String>, request: &Request) -> Self {
        let (yard, command, arguments) = request.clone().into_parts();
        Self::Plan(Scope { connection, yard }, command, arguments)
    }
    /// The same for something that belongs to this yard, or to the whole host.
    pub fn of(connection: Option<String>, action: &Planned, yard: Option<String>) -> Self {
        Self::request(
            connection,
            &action.request(yard.as_deref().unwrap_or_default()),
        )
    }
}
pub type Callback = Rc<dyn Fn(Action)>;

/// The callback of the last render. The widgets are made once and send through it.
#[derive(Clone, Default)]
pub struct Sender(Rc<RefCell<Option<Callback>>>);
impl Sender {
    pub fn set(&self, callback: Callback) {
        *self.0.borrow_mut() = Some(callback);
    }
    pub fn send(&self, action: Action) {
        let callback = self.0.borrow().clone();
        if let Some(callback) = callback {
            callback(action);
        }
    }
}
