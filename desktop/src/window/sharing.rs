//! "Shared settings" in the window: which hosts are read for it, and what its buttons bring about.
//! A plan of a row belongs to the host of that row, which does not have to be the open one.
use super::*;
use subyard_veranda::operation::{Asked, Refused};
use subyard_veranda::shared::page::{Moment, Press, View};
use subyard_veranda::shared::{offered, Question, Then};
use veranda_lib::shared::plan::{take_shared, Request};
use veranda_lib::shared::state::{HostKey, HostRead};

const NOT_NOW: &str = "This is not offered any more. The page shows how the host stands now.";

const OTHER_DIALOG: &str =
    "Something else was opened meanwhile, so nothing was asked. Review it again when you are ready.";

/// Whether the answers of hosts wait to be drawn together.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Drawing {
    #[default]
    No,
    Asked,
    Due,
}

impl Window {
    /// What the controls of the page depend on besides the hosts.
    pub(super) fn shared_moment(&self) -> Moment {
        Moment {
            taken: self.updates.waiting.get()
                || self.flow.borrow().is_some()
                || self.closing.get()
                || !self.state_writable.get(),
            advanced: self.advanced(),
        }
    }

    /// Before the window is drawn: the hosts of the page are those of the window, and those that
    /// can be read now are read.
    pub(super) fn follow_shared(&self) {
        let open = self.front.get() == Front::Shared;
        let planned = self.operation.borrow().as_ref().is_some_and(|operation| {
            operation.join.is_some() && operation.busy() && !operation.submitted()
        });
        let joins = planned || self.joining.dialog.is_mapped();
        self.shared.borrow_mut().joins(joins);
        if !self.settings.dialog.chosen() {
            self.shared.borrow_mut().no_dialog();
        }
        let questions = {
            let model = self.model.borrow();
            self.shared.borrow_mut().follow(&model, open)
        };
        self.ask_shared(questions);
        self.follow_kept_address();
    }
    fn ask_shared(&self, questions: Vec<Question>) {
        if !questions.is_empty() && !self.closing.get() {
            self.worker.borrow().shared(questions);
        }
    }

    pub(super) fn render_shared(&self) {
        let shown = self.front.get() == Front::Shared;
        if shown {
            let (shared, now) = (self.shared.borrow(), self.shared_moment());
            let due = self.shared_drawing.get() == Drawing::Due;
            if due || !self.shared_page.can_wait(&shared, now) {
                self.shared_page.render(&shared, now);
            } else if self.shared_drawing.replace(Drawing::Asked) == Drawing::No {
                let weak = self.weak.borrow().clone();
                glib::idle_add_local_once(move || {
                    if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                        view.shared_drawing.set(Drawing::Due);
                        view.render();
                        view.shared_drawing.set(Drawing::No);
                    }
                });
            }
        }
        self.shared_page.root.set_visible(shown);
    }

    /// Opens "Shared settings". The last object stays selected behind it.
    pub(super) fn show_shared(&self, view: View) {
        let done = |flow: &Flow| flow.phase == Phase::Done;
        if self.flow.borrow().as_ref().is_some_and(done) {
            self.finish_remote();
        }
        let before = self.shared_page.view();
        let rendering = self.rendering.replace(true);
        let other = self.shared_page.show(view);
        self.rendering.set(rendering);
        if self.front.get() == Front::Shared {
            if other {
                self.render();
                self.shared_page.focus(&before);
            }
            return;
        }
        self.leave_object(Front::Shared);
        {
            let model = self.model.borrow();
            let mut shared = self.shared.borrow_mut();
            // A host that was connected right now is one of them too.
            shared.follow(&model, true);
            shared.open();
        }
        self.render();
    }

    pub(super) fn press_shared(&self, press: Press) {
        if self.rendering.get() || self.closing.get() {
            return;
        }
        match press {
            Press::Show(view) => self.show_shared(view),
            Press::Removal => {
                let now = self.shared_moment();
                let shared = self.shared.borrow();
                self.shared_page.ask_removal(&self.window, &shared, now);
            }
            Press::Repository(host) => self.open_repository(host.0),
            Press::Connect(host) => self.open_joining(Some(host)),
            Press::Start => self.open_joining(None),
            Press::Setting(host, name) => {
                self.choose(host.0, None);
                self.stack.set_visible_child_name(Section::Settings.title());
                self.focus_navigator();
                *self.wanted_setting.borrow_mut() = Some((self.model.borrow().generation, name));
                self.open_wanted_setting();
            }
            Press::Ask {
                host,
                request,
                take,
            } => {
                if let Err(reason) = self.plan_shared(&host, request, take, false) {
                    self.notice(&reason);
                }
            }
        }
    }
    fn focus_navigator(&self) {
        self.split.set_show_content(true);
        self.navigator.focus_selected();
    }
    pub(super) fn open_repository(&self, connection: Option<String>) {
        self.choose(connection, None);
        self.stack
            .set_visible_child_name(Section::Repository.title());
        self.focus_navigator();
    }

    /// The dialog of a setting that another page asked for, as soon as its host was read.
    pub(super) fn open_wanted_setting(&self) {
        let generation = self.model.borrow().generation;
        let wanted = self.wanted_setting.borrow().clone();
        let Some((asked, name)) = wanted else {
            return;
        };
        let ready = {
            let model = self.model.borrow();
            let details = self.details.borrow();
            known(&model, &details).is_some_and(|(current, _)| current)
        };
        let again = self.shared.borrow().returns();
        let left = asked != generation
            || self.window.visible_dialog().is_some()
            || again && !(self.reviewed_again().is_some() && !self.interrupted.get());
        if left || ready {
            self.wanted_setting.take();
        }
        if again && left {
            self.end_again();
            self.render_operation();
        }
        if ready && !left {
            self.act(Action::Setting(name));
        }
    }

    /// Asks a host for a plan from the page, if the page still offers that.
    fn plan_shared(
        &self,
        host: &HostKey,
        request: Request,
        take: bool,
        enter: bool,
    ) -> Result<(), String> {
        let press = Press::Ask {
            host: host.clone(),
            request: request.clone(),
            take,
        };
        let now = self.shared_moment();
        if self.flow.borrow().is_some() {
            return Err(operations::CONNECTING.into());
        }
        if !self.state_writable.get() {
            return Err(operations::NOT_SAVED.into());
        }
        let view = self.shared_page.view();
        if !self.shared.borrow().offers(&view, now, &press) {
            return Err(NOT_NOW.into());
        }
        let scope = Scope {
            connection: host.0.clone(),
            yard: request.yard,
        };
        self.send_plan(
            scope,
            (request.command, request.arguments, None),
            (Asked::Shared, take),
            enter,
        )
    }
    /// The plan of an operation once more, from the page as it is now.
    pub(super) fn replan_shared(
        &self,
        host: Option<String>,
        request: Request,
        take: bool,
        enter: bool,
    ) {
        self.show_shared(self.shared_page.view());
        let host = HostKey(host);
        let asked = match request.connects() {
            Some(connection) => self.join_again(&host, connection, enter),
            None => self.plan_shared(&host, request, take, enter),
        };
        if let Err(reason) = asked {
            self.say(&reason);
        }
    }

    /// The host of a plan from the page: why it cannot be confirmed now, and whether reading it
    /// again helps.
    pub(super) fn shared_obstacle(
        &self,
        connection: &Option<String>,
    ) -> Option<(&'static str, bool)> {
        let shared = self.shared.borrow();
        let key = HostKey(connection.clone());
        if shared.read(&key).is_some() {
            return None;
        }
        let model = self.model.borrow();
        let mut hosts = model.hosts.iter();
        let host = hosts.find(|host| host.connection == *connection);
        let read = host.is_some_and(|host| host.phase != subyard_veranda::model::Phase::Idle);
        Some(match read || shared.checks(&key) {
            true => ("The host is being read again. One moment.", false),
            false => ("The host does not answer now.", true),
        })
    }

    /// "Try again" in a review reads the host of that plan, whichever object is behind the page.
    pub(super) fn read_reviewed(&self) {
        let shared = self.operation.borrow().as_ref().and_then(|operation| {
            (operation.place == Asked::Shared).then(|| operation.key.connection.clone())
        });
        let Some(connection) = shared else {
            self.read(true);
            return;
        };
        self.shared.borrow_mut().want(&HostKey(connection.clone()));
        if self.model.borrow().selection.connection_id == connection {
            self.read(true);
        } else {
            let mut model = self.model.borrow_mut();
            let loads = model.load_others(|host| host.connection == connection);
            drop(model);
            self.worker.borrow().load(loads);
        }
        self.render();
    }

    /// The dialog of a setting was opened: its host is read for a save for all.
    pub(super) fn draft_shared(&self, name: &str) {
        let scope = self.scope();
        if scope.yard.is_some() {
            return;
        }
        let questions = {
            let model = self.model.borrow();
            let offers = offered(&model);
            let mut shared = self.shared.borrow_mut();
            if !offers {
                shared.drop_draft();
                return;
            }
            if shared.returns() {
                // The dialog stands for the save from now on.
                self.operation.borrow_mut().take();
            } else if shared.again() {
                self.unsay();
            }
            shared.draft(&model, &HostKey(scope.connection), name)
        };
        self.ask_shared(questions);
        self.render_operation();
    }
    /// The host is read once more, and the plan is asked for if nothing changed there.
    pub(super) fn save_for_all(&self, made_from: Option<&Basis>, value: &str) {
        if let Some(reason) = self.refusal(made_from, Function::ReceiveAndSave) {
            self.notice(&reason);
            return;
        }
        let key = HostKey(self.scope().connection);
        let question = self.shared.borrow_mut().save(&key, value);
        self.ask_shared(question.into_iter().collect());
        self.render_details();
    }
    /// "Review again" of a save for all: the same comparison as the first time, with what the dialog
    /// showed then. If it is not the same any more, the dialog opens with the text of the user.
    pub(super) fn save_again(
        &self,
        made_from: Option<&Basis>,
        save: (&str, &str),
        enter: bool,
    ) -> Result<(), String> {
        if let Some(reason) = self.refusal(made_from, Function::ReceiveAndSave) {
            return Err(reason);
        }
        let mut operation = self.operation.borrow_mut();
        let basis = operation.as_mut().and_then(|operation| {
            // The plan after the comparison is asked for in the same way.
            operation.enter = enter;
            let key = HostKey(operation.key.connection.clone());
            Some((key, operation.basis.clone()?))
        });
        drop(operation);
        let Some((key, basis)) = basis else {
            return Err(NOT_NOW.into());
        };
        self.interrupted.set(false);
        self.wanted_setting.take();
        let question = self.shared.borrow_mut().save_again(&key, save, basis);
        self.ask_shared(question.into_iter().collect());
        self.say("Checking that nothing changed on the host since. One moment.");
        Ok(())
    }
    /// The setting of the save that waits for another review, if its host is still open.
    fn reviewed_again(&self) -> Option<String> {
        let operation = self.operation.borrow();
        let operation = operation.as_ref().filter(|operation| {
            let host = Scope {
                connection: operation.key.connection.clone(),
                yard: None,
            };
            !operation.busy()
                && operation.basis.is_some()
                && self.scope() == host
                && self.front.get() == Front::Object
        })?;
        let request = Request::of(None, &operation.command, &operation.arguments);
        request.saves_for_all().map(|(name, _)| name.to_owned())
    }
    /// It does not go on by itself, and stays in the bar. The caller renders it.
    pub(super) fn end_again(&self) {
        self.shared.borrow_mut().drop_draft();
        self.wanted_setting.take();
        let mut operation = self.operation.borrow_mut();
        let operation = operation.as_mut();
        if let Some(operation) = operation.filter(|it| !it.busy() && it.basis.is_some()) {
            operation.note = Some(Refused::said(OTHER_DIALOG));
        }
    }
    /// The host of a save that is reviewed again was read.
    fn compared_again(&self, then: Then) {
        // The user may have dismissed it, or opened something else.
        let name = self.reviewed_again().filter(|_| !self.interrupted.get());
        let Some(name) = name else {
            self.end_again();
            return;
        };
        match then {
            Then::Save(_, request) => self.plan_for_all(request),
            Then::ReadAgain => {
                self.plan.close();
                let generation = self.model.borrow().generation;
                *self.wanted_setting.borrow_mut() = Some((generation, name));
                self.read(true);
            }
            _ => {
                let said = self.shared.borrow().said().map(str::to_owned);
                self.shared.borrow_mut().drop_draft();
                self.say(said.as_deref().unwrap_or(NOT_NOW));
            }
        }
    }
    /// Nothing changed since the dialog showed it.
    fn plan_for_all(&self, request: Request) {
        let basis = self.shared.borrow().basis();
        let now = self.model.borrow().basis();
        let again = self.shared.borrow().again();
        let enter = again && self.operation.borrow().as_ref().is_some_and(|it| it.enter);
        let asked = self.request_plan(
            now.as_ref(),
            self.scope(),
            (request.command, request.arguments, None),
            enter,
        );
        match asked {
            Ok(()) => {
                if let Some(operation) = self.operation.borrow_mut().as_mut() {
                    operation.basis = basis;
                }
            }
            Err(reason) => self.notice(&reason),
        }
        if again {
            self.shared.borrow_mut().drop_draft();
        }
    }
    /// What the dialog of a setting offers for all hosts.
    pub(super) fn for_all(&self, scope: &Scope, setting: &Setting) -> super::settings::Everywhere {
        let shared = self.shared.borrow();
        let key = HostKey(scope.connection.clone());
        super::settings::Everywhere {
            choice: match scope.yard {
                Some(_) => subyard_veranda::shared::ForAll::No,
                None => shared.for_all(&key, setting),
            },
            saving: shared.saving(),
            said: shared.said().map(str::to_owned),
        }
    }

    /// A host was read for the shared settings.
    pub(super) fn shared_answered(
        &self,
        host: HostKey,
        number: u64,
        result: Result<Box<HostRead>, NativeError>,
    ) {
        let label = self.model.borrow().label(&host.0).to_owned();
        let answer = match result {
            Ok(read) => Ok(*read),
            Err(error) => Err(format!("{}.", failures::reason(&error, &label).0)),
        };
        let again = {
            let shared = self.shared.borrow();
            shared.again() && shared.saving()
        };
        let before = self.shared.borrow().changes();
        let then = self.shared.borrow_mut().answered(&host, number, answer);
        // A late answer says nothing.
        if self.shared.borrow().changes() != before {
            let at = rows::clock(Duration::ZERO);
            self.shared.borrow_mut().looked(&host, at);
            self.tell_unsent(&host);
            self.joined_by_reading(&host);
        }
        let ended = matches!(then, Then::Save(..) | Then::ReadAgain)
            || again && !self.shared.borrow().saving();
        if again && ended {
            self.compared_again(then);
            self.render();
            return;
        }
        match then {
            Then::Look(question) => self.ask_shared(vec![question]),
            Then::Save(host, request) => {
                let scope = Scope {
                    connection: host.0,
                    yard: None,
                };
                // The user may have opened another host, or closed the dialog.
                if scope == self.scope() && self.settings.dialog.dialog.is_mapped() {
                    self.plan_for_all(request);
                }
            }
            Then::ReadAgain => self.read(true),
            Then::Nothing | Then::Shown => {}
        }
        self.render();
    }
    /// A change of the shared settings ended on this host. Whether the host shows its result, and what
    /// waits there now, is told with it and follows each later answer.
    fn tell_unsent(&self, host: &HostKey) {
        let mut operation = self.operation.borrow_mut();
        let ended = operation
            .as_mut()
            .filter(|operation| operation.ran() && operation.key.connection == host.0);
        if let Some(operation) = ended {
            let asked = Request::of(None, &operation.command, &operation.arguments);
            if !asked.publishes() {
                return;
            }
            let shared = self.shared.borrow();
            let Some(unsent) = shared.not_sent(host, &asked, operation.unsent.as_ref()) else {
                return;
            };
            if unsent.as_ref().is_some_and(|unsent| unsent.saved) {
                self.saved_for_all(host, &asked);
            }
            operation.unsent = unsent;
            if shared.shows(&operation.key, &asked) {
                operation.confirmed_by_reading();
            }
        }
    }
    /// What this request saved is on the host now. Another text that the user wrote meanwhile stays.
    fn saved_for_all(&self, host: &HostKey, request: &Request) {
        let Some((name, saved)) = request.saves_for_all() else {
            return;
        };
        let field = format!("{}{name}", subyard_veranda::settings::DRAFT);
        let done = |draft: &str, value: &str| draft == field && value == saved;
        let key = self.model.borrow().state_key_for(&host.0, None);
        if key.is_some_and(|key| self.state.borrow_mut().settle(&key, done)) {
            self.save_state();
        }
    }

    /// An operation was handed to its host.
    pub(super) fn shared_changing(&self, key: &StateKey) {
        let host = HostKey(key.connection.clone());
        self.shared.borrow_mut().changing(&host);
    }
    /// It ended, or it never started.
    pub(super) fn shared_ended(&self, end: End) {
        let ended = self.operation.borrow().as_ref().map(|operation| {
            let yard = operation.scope.yard.clone();
            let request = Request::of(yard, &operation.command, &operation.arguments);
            (HostKey(operation.key.connection.clone()), request)
        });
        let Some((host, request)) = ended else {
            return;
        };
        if end == End::Done {
            self.saved_for_all(&host, &request);
            if let Some((address, _)) = request.connects() {
                self.joined(&host, address);
            }
        }
        let page = self.front.get() == Front::Shared;
        let questions = {
            let model = self.model.borrow();
            let mut shared = self.shared.borrow_mut();
            shared.ended(&model, &host, &request, end, page)
        };
        self.ask_shared(questions);
    }

    /// "Take the shared version" on the page of a host.
    pub(super) fn take_shared(&self, made_from: Option<&Basis>, enter: bool) -> Result<(), String> {
        if let Some(reason) = self.refusal(made_from, Function::TakeShared) {
            return Err(reason);
        }
        let request = take_shared();
        self.send_plan(
            self.scope(),
            (request.command, request.arguments, None),
            (Asked::Object, true),
            enter,
        )
    }
}
