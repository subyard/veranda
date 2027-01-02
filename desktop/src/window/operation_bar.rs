//! What an operation looks like: the bar at the bottom, the plan under review and the details.
use super::bottom::{self, bottom};
use super::note::Note;
use super::popup::Popup;
use super::rows::*;
use adw::prelude::*;
use gtk::glib;
use gtk::Orientation;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::checks::Missing;
use subyard_veranda::operation::{steps, Bar, Button, Causes, Closed, Review, Showing, Step};
use subyard_veranda::sections::Gate;
use subyard_veranda::status::Icon;
use veranda_lib::repair::Offer;

type Press = Rc<dyn Fn(Button)>;

/// One line of the bar. It keeps its buttons, so that a change of the text moves no focus.
struct Line {
    root: gtk::Box,
    icon: gtk::Image,
    title: gtk::Label,
    detail: gtk::Label,
    fold: bottom::Buttons,
    buttons: Vec<(Button, gtk::Button)>,
}
impl Line {
    fn new(press: &Press) -> Self {
        let label = |class: &str| {
            gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .css_classes([class])
                .build()
        };
        let (title, detail) = (label("heading"), label("caption"));
        let texts = gtk::Box::new(Orientation::Vertical, 2);
        texts.set_accessible_role(gtk::AccessibleRole::Status);
        texts.set_hexpand(true);
        texts.append(&title);
        texts.append(&detail);
        let icon = image(Icon::Busy);
        let said = gtk::Box::new(Orientation::Horizontal, 12);
        said.append(&icon);
        said.append(&texts);
        let (actions, fold) = bottom::buttons(8, false);
        actions.set_valign(gtk::Align::Center);
        let buttons = Button::ALL.map(|kind| {
            let button = gtk::Button::with_label(kind.label());
            if matches!(
                kind,
                Button::Review | Button::EnterPassword | Button::Refresh | Button::Update
            ) {
                button.add_css_class("suggested-action");
            }
            let press = press.clone();
            button.connect_clicked(move |_| press(kind));
            actions.append(&button);
            (kind, button)
        });
        let root = gtk::Box::new(Orientation::Horizontal, 12);
        root.add_css_class("operation");
        root.append(&said);
        root.append(&actions);
        root.set_visible(false);
        Self {
            root,
            icon,
            title,
            detail,
            fold,
            buttons: buttons.into(),
        }
    }
    fn set(&self, bar: Option<&Bar>, free: bool) {
        if let Some(bar) = bar {
            set_icon(&self.icon, bar.icon);
            set_text(&self.title, &bar.title);
            set_text(&self.detail, &bar.detail);
            for (kind, button) in &self.buttons {
                let shown = bar.buttons.iter().find(|(shown, _)| shown == kind);
                if let Some((_, reason)) = shown {
                    let gate = Gate {
                        open: reason.is_none(),
                        reason: reason.clone().filter(|reason| !reason.is_empty()),
                    };
                    // These lead to another object, which a server that is being added hides.
                    let leads = matches!(
                        kind,
                        Button::Review
                            | Button::ReviewAgain
                            | Button::EnterPassword
                            | Button::Refresh
                            | Button::Update
                    );
                    allow(button, &gate, free || !leads);
                }
                button.set_visible(shown.is_some());
            }
        }
        self.root.set_visible(bar.is_some());
    }
}

/// The operation of this window, and above it the outcomes that nobody knows.
pub struct OperationBar {
    pub root: gtk::Box,
    unknown: Line,
    current: Line,
}
impl OperationBar {
    pub fn new(unknown: impl Fn(Button) + 'static, current: impl Fn(Button) + 'static) -> Self {
        let unknown = Line::new(&(Rc::new(unknown) as Press));
        let current = Line::new(&(Rc::new(current) as Press));
        for (kind, button) in &unknown.buttons {
            if *kind == Button::Details {
                set_name(button, "Details of unknown outcomes");
            }
        }
        let root = gtk::Box::new(Orientation::Vertical, 0);
        root.set_visible(false);
        root.append(&unknown.root);
        root.append(&current.root);
        Self {
            root,
            unknown,
            current,
        }
    }
    /// Without room for three buttons beside the text they are below it.
    pub fn fold(&self, point: &adw::Breakpoint) {
        for line in [&self.unknown, &self.current] {
            let vertical = Orientation::Vertical.to_value();
            point.add_setter(&line.root, "orientation", Some(&vertical));
            point.add_setter(&line.fold, "folds", Some(&true.to_value()));
        }
    }
    pub fn set(&self, unknown: Option<&Bar>, current: Option<&Bar>, free: bool) {
        self.root
            .set_visible(unknown.is_some() || current.is_some());
        self.unknown.set(unknown, free);
        self.current.set(current, free);
    }
    /// Gives the keyboard to the first button of the operation.
    pub fn focus(&self) {
        let mut buttons = self.current.buttons.iter();
        buttons.any(|(_, button)| button.is_visible() && button.grab_focus());
    }
}

/// A dialog with a header, content that scrolls, and room for buttons.
pub fn dialog(title: &str, content: &gtk::Box) -> (Popup, gtk::Box) {
    let page = adw::ToolbarView::new();
    page.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
    content.set_margin_start(18);
    content.set_margin_end(18);
    content.set_margin_bottom(18);
    let scroll = gtk::ScrolledWindow::builder()
        .child(content)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    page.set_content(Some(&scroll));
    let buttons = gtk::Box::new(Orientation::Horizontal, 12);
    buttons.set_halign(gtk::Align::End);
    buttons.add_css_class("operation");
    page.add_bottom_bar(&bottom(&buttons));
    page.set_bottom_bar_style(adw::ToolbarStyle::RaisedBorder);
    let dialog = adw::Dialog::builder()
        .title(title)
        .content_width(560)
        .child(&page)
        .build();
    // The dialog keeps the height of its first, wide measure: lines that wrap in a narrow window,
    // and a note that comes later, would take their room from the content.
    let (sheet, view, part) = (dialog.downgrade(), page.downgrade(), scroll.downgrade());
    let fit = move || {
        let (sheet, view, part) = (sheet.clone(), view.clone(), part.clone());
        glib::idle_add_local_once(move || {
            let (Some(sheet), Some(view), Some(part)) =
                (sheet.upgrade(), view.upgrade(), part.upgrade())
            else {
                return;
            };
            if part.is_mapped() && part.width() > 0 {
                let (_, needed, ..) = part.measure(Orientation::Vertical, part.width());
                // The bars have what they need already.
                sheet.set_content_height(view.height() - part.height() + needed);
            }
        });
    };
    for size in [scroll.hadjustment(), scroll.vadjustment()] {
        let fit = fit.clone();
        size.connect_changed(move |_| fit());
    }
    scroll.connect_map(move |_| fit());
    (Popup::new(dialog), buttons)
}
/// The same with a note above the buttons, which keep their line whatever is in the way.
pub fn noted(title: &str, content: &gtk::Box, class: &str) -> (Popup, Note, gtk::Box) {
    let (dialog, below) = dialog(title, content);
    below.set_halign(gtk::Align::Fill);
    below.set_orientation(Orientation::Vertical);
    let note = Note::new(class);
    let (buttons, _) = bottom::buttons(12, true);
    below.append(&note.root);
    below.append(&buttons);
    (dialog, note, buttons)
}
pub fn fill(list: &gtk::ListBox, rows: impl Iterator<Item = (String, String)>) {
    while let Some(old) = list.first_child() {
        list.remove(&old);
    }
    for (title, text) in rows {
        let row = row();
        row.set_subtitle_selectable(true);
        set_row(&row, &title, &text);
        list.append(&row);
    }
}

/// The plan under review.
pub struct PlanDialog {
    pub dialog: Popup,
    title: gtk::Label,
    origin: gtk::Label,
    facts: [adw::ActionRow; 4],
    warning: gtk::Label,
    first: gtk::Label,
    /// What Veranda found out about the values.
    join: gtk::Label,
    values: Group<usize, super::rows::Line>,
    consequences: gtk::ListBox,
    happens: gtk::Label,
    details: adw::ExpanderRow,
    inside: RefCell<Vec<adw::ActionRow>>,
    pub obstacle: Note,
    pub discard: gtk::Button,
    pub confirm: gtk::Button,
    pub again: gtk::Button,
    /// The request whose plan the lists were made for, and whether with advanced details.
    request: Cell<(u64, bool)>,
    showing: RefCell<Showing>,
}
impl PlanDialog {
    pub fn new() -> Self {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-2");
        let origin = text("dim-label");
        let head = gtk::Box::new(Orientation::Vertical, 6);
        head.append(&title);
        head.append(&origin);
        let fact_list = boxed();
        let facts = std::array::from_fn(|_| {
            let fact = row();
            fact.add_css_class("property");
            fact_list.append(&fact);
            fact
        });
        let warning = text("warning");
        let (first, join) = (text("body"), text("body"));
        let values = Group::new("Values that change");
        let happens = heading("heading");
        happens.set_text("What will happen");
        let consequences = boxed();
        let detail_list = boxed();
        let details = expander("Details");
        detail_list.append(&details);
        let once = text("dim-label");
        once.set_text("This confirmation works once.");
        for part in [
            head.upcast_ref::<gtk::Widget>(),
            fact_list.upcast_ref(),
            warning.upcast_ref(),
            first.upcast_ref(),
            join.upcast_ref(),
            values.root.upcast_ref(),
            happens.upcast_ref(),
            consequences.upcast_ref(),
            detail_list.upcast_ref(),
            once.upcast_ref(),
        ] {
            content.append(part);
        }
        let (dialog, obstacle, buttons) = noted("Review the plan", &content, "warning");
        let discard = gtk::Button::with_mnemonic("_Discard");
        let again = gtk::Button::with_mnemonic("Review _again");
        let confirm = gtk::Button::new();
        for button in [&discard, &again, &confirm] {
            button.set_valign(gtk::Align::Center);
            buttons.append(button);
        }
        Self {
            dialog,
            title,
            origin,
            facts,
            warning,
            first,
            join,
            values,
            consequences,
            happens,
            details,
            inside: RefCell::default(),
            obstacle,
            discard,
            confirm,
            again,
            request: Cell::new((0, false)),
            showing: RefCell::default(),
        }
    }
    /// It shows a plan. While it leaves the screen it does not any more.
    pub fn open(&self) -> bool {
        self.showing.borrow().open()
    }
    /// Closes it for the program: the plan is not discarded by that.
    pub fn close(&self) {
        let leave = self.showing.borrow_mut().leave();
        if leave {
            self.dialog.close();
        }
    }
    /// It was closed; the answer says by whom.
    pub fn closed(&self) -> Closed {
        self.showing.borrow_mut().closed()
    }
    /// `old` tells that the host has to be read again, and that nothing does it by itself.
    pub fn set(&self, request: (u64, bool), review: &Review, plan: &[Step], old: bool) {
        if self.request.replace(request) != request {
            set_text(&self.title, &review.heading);
            for (row, (name, value)) in self.facts.iter().zip(&review.facts) {
                row.set_visible(value.is_some());
                set_row(row, name, value.as_deref().unwrap_or_default());
            }
            let line = |(text, mark): &(String, &str)| (text.clone(), (*mark).to_owned());
            fill(&self.consequences, review.consequences.iter().map(line));
            set_text(&self.first, review.first.unwrap_or_default());
            self.first.set_visible(review.first.is_some());
            let join = review.join.as_ref();
            set_text(&self.join, join.map_or("", |join| &join.text));
            self.join.set_visible(join.is_some());
            super::joining::fill_values(&self.values, join);
            for old in self.inside.take() {
                self.details.remove(&old);
            }
            let rows = steps(plan, request.1)
                .into_iter()
                .chain(review.said.iter().cloned())
                .map(|(title, text)| {
                    let row = row();
                    row.set_subtitle_selectable(true);
                    set_row(&row, &title, &text);
                    self.details.add_row(&row);
                    row
                });
            *self.inside.borrow_mut() = rows.collect();
            self.details.set_expanded(false);
            name_button(&self.confirm, &review.confirm);
            self.confirm.set_css_classes(&[if review.guarded {
                "destructive-action"
            } else {
                "suggested-action"
            }]);
        }
        set_text(&self.origin, &review.origin);
        // It names the projects of the yard, which can change while the plan is read.
        set_text(&self.warning, &review.warnings.join("\n"));
        self.warning.set_visible(!review.warnings.is_empty());
        let known = !review.consequences.is_empty();
        self.happens.set_visible(known);
        self.consequences.set_visible(known);
        let obstacle = review.obstacle.as_deref().unwrap_or_default();
        self.obstacle
            .set(obstacle, old && !review.again && !obstacle.is_empty());
        self.confirm.set_sensitive(review.executable);
        self.confirm.set_visible(!review.again);
        self.again.set_visible(review.again);
    }
    /// No key press confirms by accident: the first focus is on a text, or on the safe button.
    pub fn present(&self, parent: &impl IsA<gtk::Widget>, request: u64, guarded: bool) {
        if !self.showing.borrow_mut().show(request) {
            return;
        }
        let first = self.first(guarded);
        self.dialog.present_on(parent, &first);
    }
    fn first(&self, guarded: bool) -> gtk::Widget {
        if guarded {
            self.discard.clone().upcast()
        } else {
            self.fact().clone().upcast()
        }
    }
    /// The focus was on a button that cannot be used now.
    pub fn keep_focus(&self) {
        self.fact().grab_focus();
    }
    /// The first one that this plan has.
    fn fact(&self) -> &adw::ActionRow {
        let mut facts = self.facts.iter();
        facts.find(|fact| fact.get_visible()).expect("what changes")
    }
}

/// One unknown outcome, kept until the user dismisses it.
pub struct OutcomeRow {
    root: gtk::Widget,
    pub row: adw::ActionRow,
    pub dismiss: gtk::Button,
}
impl Row for OutcomeRow {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl OutcomeRow {
    pub fn new() -> Self {
        let row = row();
        let dismiss = gtk::Button::with_label(Button::Dismiss.label());
        dismiss.set_valign(gtk::Align::Center);
        row.add_suffix(&dismiss);
        Self {
            root: row.clone().upcast(),
            row,
            dismiss,
        }
    }
}

/// The details of a running operation, of a failure and of the unknown outcomes.
pub struct DetailsDialog {
    pub dialog: Popup,
    title: gtk::Label,
    text: gtk::Label,
    rows: gtk::ListBox,
    pub outcomes: Group<String, OutcomeRow>,
    support: adw::ExpanderRow,
    support_list: gtk::ListBox,
    facts: RefCell<Vec<adw::ActionRow>>,
    placeholder: crate::placeholder::Placeholder,
    pub refresh: gtk::Button,
    pub close: gtk::Button,
}
impl DetailsDialog {
    pub fn new() -> Self {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-2");
        let body = text("body");
        let rows = boxed();
        let placeholder = crate::placeholder::Placeholder::new();
        let outcomes = Group::new("Outcomes");
        let support_list = boxed();
        let support = expander("Details for support");
        support_list.append(&support);
        for part in [
            title.upcast_ref::<gtk::Widget>(),
            body.upcast_ref(),
            rows.upcast_ref(),
            placeholder.root.upcast_ref(),
            outcomes.root.upcast_ref(),
            support_list.upcast_ref(),
        ] {
            content.append(part);
        }
        let (dialog, buttons) = dialog("Details", &content);
        let close = gtk::Button::with_mnemonic("C_lose");
        let refresh = gtk::Button::with_label(Button::Refresh.label());
        refresh.add_css_class("suggested-action");
        buttons.append(&close);
        buttons.append(&refresh);
        let shown = dialog.clone();
        close.connect_clicked(move |_| {
            shown.close();
        });
        Self {
            dialog,
            title,
            text: body,
            rows,
            outcomes,
            support,
            support_list,
            facts: RefCell::default(),
            placeholder,
            refresh,
            close,
        }
    }
    pub fn open(&self) -> bool {
        self.dialog.parent().is_some()
    }
    /// Why an operation failed. A cause has at most one button, which asks for another plan.
    pub fn show_failure(
        &self,
        parent: &impl IsA<gtk::Widget>,
        texts: (&str, &str),
        causes: Causes,
        support: Vec<(String, String)>,
        repair: impl Fn(&Offer) + Clone + 'static,
    ) {
        self.fill(texts, vec![], causes.missing, support);
        self.rows.set_visible(!causes.rows.is_empty());
        for cause in causes.rows {
            let row = row();
            set_row(&row, &cause.text, cause.next.as_deref().unwrap_or_default());
            if let Some(offer) = cause.offer {
                let button = gtk::Button::new();
                name_button(&button, &format!("{}…", offer.action().button()));
                button.set_valign(gtk::Align::Center);
                let repair = repair.clone();
                button.connect_clicked(move |_| repair(&offer));
                row.add_suffix(&button);
            }
            self.rows.append(&row);
        }
        self.present(parent);
    }
    pub fn show(
        &self,
        parent: &impl IsA<gtk::Widget>,
        texts: (&str, &str),
        rows: Vec<(String, String)>,
    ) {
        self.fill(texts, rows, None, vec![]);
        self.present(parent);
    }
    /// Rows have a title and a text of their own. `missing` is what Veranda cannot do yet, and
    /// `support` has the advanced details.
    fn fill(
        &self,
        (title, text): (&str, &str),
        rows: Vec<(String, String)>,
        missing: Option<&str>,
        support: Vec<(String, String)>,
    ) {
        set_text(&self.title, title);
        set_text(&self.text, text);
        self.rows.set_visible(!rows.is_empty());
        fill(&self.rows, rows.into_iter());
        self.outcomes.root.set_visible(false);
        self.refresh.set_visible(false);
        let missing = missing.map(|text| Missing::NotYet(text.into()));
        self.placeholder.show(missing.as_ref());
        self.support_list.set_visible(!support.is_empty());
        self.support.set_expanded(false);
        for old in self.facts.take() {
            self.support.remove(&old);
        }
        let facts = support.into_iter().map(|(title, text)| {
            let row = row();
            row.set_subtitle_selectable(true);
            set_row(&row, &title, &text);
            self.support.add_row(&row);
            row
        });
        *self.facts.borrow_mut() = facts.collect();
    }
    pub fn show_unknown(&self, parent: &impl IsA<gtk::Widget>) {
        set_text(&self.title, "Outcome unknown");
        set_text(
            &self.text,
            "The connection was lost before the host reported an outcome. Veranda does not know whether the host accepted the plan or carried it out, and it does not send it again. Refresh to read the current state. If something is left to do, review a new plan.",
        );
        self.rows.set_visible(false);
        self.support_list.set_visible(false);
        self.placeholder.show(None);
        self.outcomes.root.set_visible(true);
        self.refresh.set_visible(true);
        self.present(parent);
    }
    fn present(&self, parent: &impl IsA<gtk::Widget>) {
        self.dialog.present_on(parent, &self.close);
    }
}
