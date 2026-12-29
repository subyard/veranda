//! Apps are read only for the open yard. Local detection is shared by all yards.
use super::rows::{boxed, heading, page_head, quiet_text, row};
use super::*;
use std::time::Instant;
use subyard_veranda::apps::{self, Again, Answer, Asked, Connections, Facts, Running};
use subyard_veranda::result::Finding;
use veranda_lib::client::{Verified, YardApps};
use veranda_lib::installed::Installed;

type Reply = Result<YardApps, NativeError>;
struct Chain {
    request: u64,
    key: StateKey,
    profiles: Vec<String>,
    opened: subyard_veranda::operation::Opened,
}
pub(super) struct Apps {
    pub root: gtk::ScrolledWindow,
    content: gtk::Box,
    drawn: RefCell<Option<(Basis, bool, apps::Page)>>,
    pub installed: Cell<Option<Installed>>,
    pub detecting: Cell<bool>,
    pub ended: RefCell<Option<(StateKey, Instant)>>,
    asked: Cell<Asked>,
    request: RefCell<Option<Basis>>,
    answer: RefCell<Option<(Basis, Reply)>>,
    timer: RefCell<Option<(Again, glib::SourceId)>>,
    chain: RefCell<Option<Chain>>,
}
impl Apps {
    pub fn new() -> Self {
        let page = gtk::Box::new(Orientation::Vertical, 18);
        page_head(&page, "Apps")
            .set_text("Apps that open this yard: agent workspaces and editors on your computer.");
        let content = gtk::Box::new(Orientation::Vertical, 16);
        page.append(&content);
        Self {
            root: clamped(&page),
            content,
            drawn: RefCell::default(),
            installed: Cell::default(),
            detecting: Cell::default(),
            ended: RefCell::default(),
            asked: Cell::default(),
            request: RefCell::default(),
            answer: RefCell::default(),
            timer: RefCell::default(),
            chain: RefCell::default(),
        }
    }
    pub fn reset(&self) {
        self.asked.set(Asked::default());
        self.request.take();
        self.answer.take();
        self.cancel_timer();
    }
    fn cancel_timer(&self) {
        if let Some((_, timer)) = self.timer.take() {
            timer.remove();
        }
    }
    fn clear(&self) {
        self.drawn.take();
        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }
    }
    fn say(&self, message: &str) {
        self.content.append(&quiet_text(&visible(message)));
    }
    fn draw(&self, page: &apps::Page, callback: Callback, enabled: bool) {
        let mut report = String::new();
        if let Some(message) = &page.unread {
            self.say(message);
            report.push_str(message);
        }
        for app in &page.apps {
            let list = boxed();
            let line = row();
            set_row(&line, &app.name, &app.sentence);
            line.add_prefix(&rows::image(app.state.icon()));
            rows::describe(&line, app.state.label());
            report.push_str(&format!("\n{} — {}\n", app.name, app.sentence));
            if let Some(change) = &app.switch {
                switch(&line, &app.name, change, &callback, enabled);
            }
            list.append(&line);
            if let Some(note) = &app.detail {
                detail(&list, note);
                report.push_str(&format!("{note}\n"));
            }
            if let Some(button) = app.button.as_ref().filter(|b| b.shown()) {
                let send = callback.clone();
                let action = button.action.clone();
                let b = gtk::Button::new();
                rows::name_button(&b, &button.label);
                b.set_sensitive(enabled || !matches!(action, apps::Action::Plan(_)));
                b.connect_clicked(move |_| send(Action::App(Box::new(action.clone()))));
                let (buttons, _) = bottom::buttons(6, true);
                buttons.append(&b);
                buttons.set_margin_end(12);
                buttons.set_margin_top(6);
                buttons.set_margin_bottom(6);
                list.append(&buttons);
            }
            let checks = rows::expander(app.summary.as_deref().unwrap_or("Checks"));
            rows::describe(&checks, &format!("Checks for {}", app.name));
            let mut group = None;
            for check in app.checks.iter().filter(|c| c.listed()) {
                if group != Some(check.group) {
                    group = Some(check.group);
                    let head = row();
                    set_row(&head, check.group.title(), "");
                    checks.add_row(&head);
                    report.push_str(&format!("{}\n", check.group.title()));
                }
                let status = match check.answer {
                    Answer::Passed => "Passed",
                    Answer::Failed => "Problem",
                    Answer::Unknown => "Could not check",
                    Answer::Waiting => "Waiting",
                };
                let cause = check
                    .cause
                    .as_ref()
                    .map_or_else(|| status.into(), |why| format!("{status} · {why}"));
                let item = row();
                set_row(&item, &check.title, &cause);
                checks.add_row(&item);
                report.push_str(&format!("{} — {cause}\n", check.title));
            }
            if group.is_some() {
                list.append(&checks);
            }
            self.content.append(&list);
        }
        let title = heading("title-3");
        title.set_text("Coding tools");
        self.content.append(&title);
        match &page.tools {
            Err(reason) => {
                self.say(reason);
                report.push_str(reason);
            }
            Ok(tools) if tools.is_empty() => self.say("No coding tools are listed for this yard."),
            Ok(tools) => {
                let list = boxed();
                for tool in tools {
                    let name = veranda_lib::actions::ToolId::parse(&tool.name)
                        .map_or_else(|_| tool.name.clone(), |id| id.name());
                    let line = row();
                    set_row(&line, &name, tool.sentence);
                    switch(&line, &name, &tool.switch, &callback, enabled);
                    list.append(&line);
                    report.push_str(&format!("\n{name} — {}", tool.sentence));
                }
                self.content.append(&list);
                self.say("Sign in to a tool in its app.");
            }
        }
        let (buttons, _) = bottom::buttons(8, true);
        let again = gtk::Button::with_label("Check again");
        again.connect_clicked(move |_| callback(Action::CheckApps));
        buttons.append(&again);
        let save = gtk::Button::with_label("Save report");
        save.connect_clicked(move |button| {
            let parent = button.root().and_downcast::<gtk::Window>();
            let chooser = gtk::FileDialog::builder().initial_name("apps.txt").build();
            let bytes = visible(&report).into_owned().into_bytes();
            let weak = button.downgrade();
            chooser.save(parent.as_ref(), gio::Cancellable::NONE, move |answer| {
                if let Ok(file) = answer {
                    file.replace_contents_async(
                        bytes,
                        None,
                        false,
                        gio::FileCreateFlags::PRIVATE,
                        gio::Cancellable::NONE,
                        move |saved| {
                            if saved.is_err() {
                                if let Some(button) = weak.upgrade() {
                                    button.set_label("Save failed · Try again");
                                }
                            }
                        },
                    );
                }
            });
        });
        buttons.append(&save);
        self.content.append(&buttons);
    }
}
fn detail(list: &gtk::ListBox, note: &str) {
    let line = row();
    set_row(&line, note, "");
    list.append(&line);
}
fn switch(
    line: &adw::ActionRow,
    name: &str,
    change: &apps::Switch,
    callback: &Callback,
    enabled: bool,
) {
    let send = callback.clone();
    let Some(on) = change.on else {
        if let Ok(plan) = &change.change {
            let b = gtk::Button::with_label("Turn off");
            b.set_sensitive(enabled);
            let plan = plan.clone();
            b.connect_clicked(move |_| {
                send(Action::App(Box::new(apps::Action::Plan(plan.clone()))))
            });
            line.add_suffix(&b);
        }
        return;
    };
    let toggle = gtk::Switch::builder()
        .active(on)
        .valign(gtk::Align::Center)
        .sensitive(enabled && change.change.is_ok())
        .build();
    set_name(&toggle, name);
    match &change.change {
        Ok(plan) => {
            let plan = plan.clone();
            toggle.connect_state_set(move |toggle, value| {
                if value != on {
                    toggle.set_active(on);
                    send(Action::App(Box::new(apps::Action::Plan(plan.clone()))));
                }
                glib::Propagation::Stop
            });
        }
        Err(why) => {
            set_tooltip(&toggle, Some(why));
            rows::describe(&toggle, why);
        }
    }
    line.add_suffix(&toggle);
}
impl Window {
    pub(super) fn apps_open(&self) -> bool {
        self.front.get() == Front::Object
            && self.stack.visible_child_name().as_deref() == Some("Apps")
    }
    pub(super) fn detect_apps(&self) {
        if !self.apps.detecting.replace(true) {
            self.worker.borrow().detect_apps();
        }
    }
    pub(super) fn render_apps(&self, model: &Model, settings: Option<&Part<Vec<Setting>>>) {
        let view = &self.apps;
        if !self.apps_open() {
            view.cancel_timer();
            return;
        }
        let (Some(yard), Some(snapshot)) = (model.yard(), model.host().snapshot.as_ref()) else {
            return;
        };
        if view.installed.get().is_none() {
            self.detect_apps();
        }
        let basis = model.basis();
        if let Some(b) = &basis {
            if view.request.borrow().as_ref() != Some(b) {
                view.request.replace(Some(b.clone()));
                self.worker.borrow().apps(b.clone());
            }
        }
        let answer = view.answer.borrow();
        let Some((b, result)) = answer
            .as_ref()
            .filter(|(b, _)| model.standing(b) != Standing::Other)
        else {
            view.clear();
            view.say("Checking apps…");
            return;
        };
        let apps = match result {
            Ok(a) => a,
            Err(e) => {
                view.clear();
                view.say(&e.message);
                let again = gtk::Button::with_label("Check again");
                let send = self.callback(basis);
                again.connect_clicked(move |_| send(Action::CheckApps));
                view.content.append(&again);
                return;
            }
        };
        let slow = self.slow.borrow();
        let parts = known(model, &slow)
            .filter(|(current, _)| *current)
            .map(|(_, parts)| parts);
        let operation = self.operation.borrow();
        let key = model.state_key();
        let running = operation
            .as_ref()
            .filter(|op| op.submitted() && Some(&op.key) == key.as_ref());
        let ended = view
            .ended
            .borrow()
            .as_ref()
            .filter(|(k, _)| Some(k) == key.as_ref())
            .map(|(_, time)| *time);
        let facts = Facts {
            connection: model.selection.connection_id.as_deref(),
            yard,
            seen: snapshot.read,
            operation: running.map(|op| Running {
                command: &op.command,
                arguments: &op.arguments,
            }),
            ended,
            apps,
            readiness: parts.and_then(|slow| slow.readiness.as_ref()),
            checked: parts.map_or(apps.read, |slow| slow.read),
            asked: &view.asked.get(),
            settings,
            installed: &view.installed.get().unwrap_or_default(),
            connections: &Connections::default(),
        };
        let Some(mut page) = apps::page(&facts) else {
            view.clear();
            view.say("The yard changed. Refresh to check its apps.");
            return;
        };
        let current = basis.as_ref() == Some(b);
        if !current {
            page.unread = Some("These are earlier results. Checking again…".into());
        }
        let enabled = current && self.gates(model).changes.open;
        let again = page.outdated.or(page.unchecked);
        let list = page.outdated.is_some();
        let same = view
            .drawn
            .borrow()
            .as_ref()
            .is_some_and(|(old, open, shown)| old == b && *open == enabled && shown == &page);
        if !same {
            view.clear();
            view.draw(&page, self.callback(Some(b.clone())), enabled);
            view.drawn.replace(Some((b.clone(), enabled, page)));
        }
        if !current {
            view.cancel_timer();
            return;
        }
        if let Some(again) = again {
            self.again(b, again, list);
        } else {
            view.cancel_timer();
        }
    }
    fn again(&self, basis: &Basis, again: Again, list: bool) {
        if self
            .apps
            .timer
            .borrow()
            .as_ref()
            .is_some_and(|(waiting, _)| *waiting == again)
        {
            return;
        }
        self.apps.cancel_timer();
        let weak = self.weak.borrow().clone();
        let basis = basis.clone();
        let timer = glib::timeout_add_local_once(again.pause, move || {
            let Some(view) = weak.upgrade() else { return };
            view.apps.timer.take();
            if !view.apps_open()
                || view.closing.get()
                || view.model.borrow().standing(&basis) != Standing::Current
            {
                return;
            }
            let mut asked = view.apps.asked.get();
            if list {
                asked.apps.begin(&again);
                view.worker.borrow().apps(basis);
            } else {
                asked.yard.begin(&again);
                view.worker.borrow().slow_parts(basis);
            }
            view.apps.asked.set(asked);
        });
        self.apps.timer.replace(Some((again, timer)));
    }
    pub(super) fn apps_answer(&self, basis: Basis, answer: Reply) {
        if self.model.borrow().standing(&basis) != Standing::Current {
            return;
        }
        self.apps.answer.replace(Some((basis, answer)));
        self.render();
    }
    pub(super) fn app_action(&self, basis: Option<&Basis>, action: apps::Action) {
        match action {
            apps::Action::Plan(plan) => {
                if let Err(reason) = self.app_plan(basis, &plan) {
                    self.notice(&reason);
                }
            }
            apps::Action::ShowOperation => self.show_operation(),
            apps::Action::ShowProjects => self.stack.set_visible_child_name("Overview"),
            apps::Action::Get(url) => gtk::UriLauncher::new(url).launch(
                Some(&self.window),
                gio::Cancellable::NONE,
                |_| {},
            ),
            apps::Action::NotYet => {}
        }
    }
    fn app_plan(&self, basis: Option<&Basis>, plan: &apps::Plan) -> Result<(), String> {
        let scope = self.scope();
        if &(
            scope.connection.clone(),
            self.model.borrow().yard().map(LocalYard::key),
        ) != plan.yard()
        {
            return Err(operations::GONE.into());
        }
        self.request_plan(
            basis,
            scope,
            (plan.command().into(), plan.arguments().to_vec(), None),
            false,
        )?;
        if let Some(op) = self.operation.borrow_mut().as_mut() {
            op.ends = plan.ends().map(Into::into);
        }
        Ok(())
    }
    pub(super) fn leave_chain(&self) {
        self.apps.chain.take();
        if let Some(op) = self.operation.borrow_mut().as_mut() {
            op.next_apps.clear();
        }
    }
    // Carry choices forward only from a completed operation verified on the same host.
    pub(super) fn verified_apps(&self, op: &mut Operation, verified: Option<&Verified>) {
        let profiles = std::mem::take(&mut op.next_apps);
        let Some(now) = verified else {
            return;
        };
        let Some(yard) = op
            .scope
            .yard
            .as_deref()
            .and_then(|name| now.fleet.owner.yard(name))
        else {
            return;
        };
        if yard.id.is_none()
            || op.key.host != now.fleet.owner.id
            || op.from != self.model.borrow().opened()
        {
            return;
        }
        let mut key = op.key.clone();
        if op.command == "init" {
            if op.finding != Some(Finding::Confirmed) {
                return;
            }
            key.yard = Some(yard.key());
        } else if key.yard != Some(yard.key()) {
            return;
        }
        self.apps.chain.replace(Some(Chain {
            request: op.request,
            key,
            profiles,
            opened: op.from.clone(),
        }));
    }
    // Verification and the navigator refresh are independent. Wait for both, then use
    // the same plan path and focus rule as a press on a switch.
    pub(super) fn continue_apps(&self) {
        let Some(mut chain) = self.apps.chain.take() else {
            return;
        };
        if self.closing.get()
            || self.front.get() != Front::Object
            || self.flow.borrow().is_some()
            || self.model.borrow().opened() != chain.opened
            || !self
                .operation
                .borrow()
                .as_ref()
                .is_some_and(|op| op.request == chain.request)
        {
            return;
        }
        if let Some(dialog) = self.window.visible_dialog() {
            // A fast operation can finish during the previous review's closing animation.
            // Only that review can defer the next one. Any other dialog ends the sequence.
            if dialog == *self.plan.dialog && !self.plan.open() {
                self.apps.chain.replace(Some(chain));
            }
            return;
        }
        if chain.opened.1.as_ref() != Some(&chain.key) {
            let found = self.model.borrow().find(&chain.key).is_some();
            if !found {
                let model = self.model.borrow();
                let waiting = self.apps.ended.borrow().as_ref().is_some_and(|(_, time)| {
                    model
                        .host()
                        .snapshot
                        .as_ref()
                        .is_none_or(|snapshot| !snapshot.read.since(*time))
                });
                if waiting && model.host().error().is_none() {
                    self.apps.chain.replace(Some(chain));
                }
                return;
            }
            self.choose(chain.key.connection.clone(), chain.key.yard.clone());
            self.stack.set_visible_child_name("Apps");
            chain.opened = self.model.borrow().opened();
            self.apps.chain.replace(Some(chain));
            return;
        }
        if !self.apps_open() {
            return;
        }
        let Some(basis) = self.model.borrow().basis() else {
            if failure(self.model.borrow().host()).is_none() {
                self.apps.chain.replace(Some(chain));
            }
            return;
        };
        let answer = self.apps.answer.borrow();
        let Some((_, result)) = answer.as_ref().filter(|(b, _)| b == &basis) else {
            self.apps.chain.replace(Some(chain));
            return;
        };
        let Ok(apps) = result else { return };
        if apps.yard != chain.key.yard || apps.connection != chain.key.connection {
            return;
        }
        if self
            .apps
            .ended
            .borrow()
            .as_ref()
            .is_some_and(|(key, time)| key == &chain.key && !apps.read.since(*time))
        {
            self.apps.chain.replace(Some(chain));
            return;
        }
        let Ok(list) = apps.resources.value() else {
            return;
        };
        if !list.running {
            return;
        }
        let mut profiles = chain.profiles.into_iter();
        let plan = profiles.find_map(|profile| apps::start(apps, &profile));
        drop(answer);
        if let Some(plan) = plan {
            if self.app_plan(Some(&basis), &plan).is_ok() {
                self.operation.borrow_mut().as_mut().unwrap().next_apps = profiles.collect();
            }
        }
    }
}
