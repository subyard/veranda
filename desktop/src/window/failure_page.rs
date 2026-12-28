//! The page in place of the sections: a host that cannot be used, or a yard that is gone.
use super::rows::*;
use super::*;
use subyard_veranda::failure::{Page, Press};
use subyard_veranda::model::Host;
use subyard_veranda::status::Icon;
use subyard_veranda::wording::{kind, plural};

struct Seen {
    root: gtk::Widget,
    line: Line,
}
impl Row for Seen {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}

type Pressed = Rc<RefCell<Option<Rc<dyn Fn(Press)>>>>;
type Opened = Rc<RefCell<Option<Rc<dyn Fn(YardKey)>>>>;

pub struct FailurePage {
    pub root: adw::StatusPage,
    buttons: gtk::Box,
    presses: Vec<(Press, gtk::Button)>,
    trying: gtk::Label,
    reasons: Group<String, Line>,
    seen: Group<YardKey, Seen>,
    support: Facts,
    pressed: Pressed,
    opened: Opened,
}
impl FailurePage {
    pub fn new() -> Self {
        let pressed = Pressed::default();
        let buttons = gtk::Box::builder()
            .spacing(12)
            .halign(gtk::Align::Center)
            .build();
        let presses: Vec<_> = Press::ALL
            .into_iter()
            .map(|press| {
                let button = gtk::Button::builder()
                    .label(press.label())
                    .css_classes(["pill"])
                    .build();
                let pressed = pressed.clone();
                button.connect_clicked(move |_| {
                    let act = pressed.borrow().clone();
                    if let Some(act) = act {
                        act(press);
                    }
                });
                buttons.append(&button);
                (press, button)
            })
            .collect();
        let trying = quiet_text("Trying again…");
        trying.set_xalign(0.5);
        trying.set_accessible_role(gtk::AccessibleRole::Status);
        let reasons = Group::new("What has to be corrected");
        let seen = Group::new("Yards as last seen");
        let note = quiet_text("Nothing can be done with them until the server answers. The list is kept until Veranda closes.");
        seen.root
            .insert_child_after(&note, seen.root.first_child().as_ref());
        let support = Facts::new("Details for support");
        let child = gtk::Box::new(Orientation::Vertical, 24);
        child.append(&buttons);
        child.append(&trying);
        child.append(&reasons.root);
        child.append(&seen.root);
        child.append(&support.root);
        // Every button would show until the first host is there.
        let root = status_page(&child);
        root.set_visible(false);
        Self {
            root,
            buttons,
            presses,
            trying,
            reasons,
            seen,
            support,
            pressed,
            opened: Opened::default(),
        }
    }

    /// A window without room for them has the buttons below each other.
    pub fn fold(&self, point: &adw::Breakpoint) {
        let vertical = Orientation::Vertical.to_value();
        point.add_setter(&self.buttons, "orientation", Some(&vertical));
    }

    pub fn connect(&self, press: impl Fn(Press) + 'static, open: impl Fn(YardKey) + 'static) {
        *self.pressed.borrow_mut() = Some(Rc::new(press));
        *self.opened.borrow_mut() = Some(Rc::new(open));
    }

    /// `fresh` tells that the host was just read, `trusts` that connections can be changed now.
    pub fn render(
        &self,
        page: &Page,
        host: &Host,
        support: &[(String, String)],
        (fresh, trusts): (bool, bool),
    ) {
        set_status(&self.root, page.icon, &page.title, &page.text);
        let trying = host.phase != subyard_veranda::model::Phase::Idle;
        for (press, button) in &self.presses {
            button.set_visible(page.presses.contains(press));
            button.set_sensitive(match press {
                Press::Again => !trying,
                Press::ReviewKey | Press::Remove | Press::Connect => trusts,
                Press::ShowYards => true,
                Press::Create => fresh,
            });
            let main = page.presses.first() == Some(press);
            // A changed key has no recommended answer.
            if main && *press != Press::ReviewKey && *press != Press::Remove {
                button.add_css_class("suggested-action");
            } else {
                button.remove_css_class("suggested-action");
            }
        }
        self.trying
            .set_visible(trying && page.presses.contains(&Press::Again));
        let reasons = page.reasons.iter().map(|(yard, reason)| {
            let title = format!("Yard {yard}");
            (yard.clone(), Some(Icon::Error), title, reason.clone())
        });
        self.reasons.say(reasons.collect());
        self.reasons.root.set_visible(!page.reasons.is_empty());
        let yards = host.snapshot.as_ref().filter(|_| page.seen);
        let yards = yards.map_or(&[][..], |read| &read.owner.yards);
        self.seen
            .update(yards.iter().map(LocalYard::key).collect(), |key| {
                let line = Line::new();
                line.row.set_activatable(true);
                line.row.add_suffix(&next());
                let (opened, key) = (self.opened.clone(), key.clone());
                line.row.connect_activated(move |_| {
                    let open = opened.borrow().clone();
                    if let Some(open) = open {
                        open(key.clone());
                    }
                });
                Seen {
                    root: line.root().clone(),
                    line,
                }
            });
        for ((_, row), yard) in self.seen.rows.borrow().iter().zip(yards) {
            let projects = plural(yard.projects.len(), "project");
            let facts = format!("{} · {projects}", kind(yard));
            row.line.set(Some(Icon::Unknown), &yard.name, &facts);
        }
        self.seen.root.set_visible(!yards.is_empty());
        self.support.set(support);
    }
}
