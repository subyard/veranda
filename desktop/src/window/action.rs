//! What the pages of the window ask for. The window decides whether it is done.
use std::cell::RefCell;
use std::rc::Rc;
use subyard_veranda::sections::Section;
use subyard_veranda::state::Scope;
use veranda_lib::local_fleet::YardKey;

#[derive(Clone)]
pub enum Action {
    /// Save a draft of the open object.
    Draft(String, String),
    /// Drop drafts of the open object.
    Forget(Vec<String>),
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
