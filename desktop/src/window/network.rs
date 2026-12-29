//! The network of a host: how its yards are kept apart, and the exceptions.
use super::rows::*;
use super::settings::Object;
use adw::prelude::*;
use gtk::Orientation;
use subyard_veranda::checks::{CheckState, Known};
use subyard_veranda::network::{fault, separation, ways, LISTS};
use veranda_lib::network::Network;

pub struct NetworkPage {
    pub root: gtk::ScrolledWindow,
    about: gtk::Label,
    placeholder: crate::placeholder::Placeholder,
    checking: gtk::Label,
    content: gtk::Box,
    state: Group<&'static str, Line>,
    applied: gtk::Label,
    ways: [Group<usize, Line>; 2],
    nothing: gtk::Label,
}
impl NetworkPage {
    pub fn new() -> Self {
        let page = gtk::Box::new(Orientation::Vertical, 18);
        let about = page_head(&page, "Network");
        let placeholder = crate::placeholder::Placeholder::new();
        let checking = quiet_text("being checked");
        let content = gtk::Box::new(Orientation::Vertical, 24);
        let state = Group::new("Separation");
        content.append(&state.root);
        let ways = LISTS.map(Group::new);
        for group in &ways {
            content.append(&group.root);
        }
        let nothing = quiet_text("There are no exceptions.");
        content.append(&nothing);
        page.append(&placeholder.root);
        page.append(&checking);
        page.append(&content);
        Self {
            root: super::clamped(&page),
            about,
            placeholder,
            checking,
            content,
            state,
            applied: gtk::Label::new(None),
            ways,
            nothing,
        }
    }

    pub fn render(&self, object: &Object<'_>, known: Known<'_, Network>) {
        let about = format!(
            "What the yards of {} may reach.",
            subyard_veranda::wording::within(object.host)
        );
        set_text(&self.about, &about);
        let (network, missing) = known.split(object.state.advanced);
        self.placeholder.show(missing.as_ref());
        // Old facts keep their place, and the line above says that they are old.
        self.checking
            .set_visible(missing.is_none() && known.asked && !known.current);
        self.content.set_visible(network.is_some());
        let Some(network) = network else {
            return;
        };
        let (word, meaning) = separation(network);
        let fault = fault(network).map(|(state, text, detail)| {
            let state = if known.current {
                state
            } else {
                CheckState::Checking
            };
            let title = format!("The network {text}");
            (
                "fault",
                Some(state.icon()),
                title,
                detail.unwrap_or_default(),
            )
        });
        let title = "Keep yards apart from each other".to_owned();
        let kept = ("separation", None, title, meaning.to_owned());
        self.state.say(fault.into_iter().chain([kept]).collect());
        if let Some(line) = self.state.rows.borrow().get(&"separation") {
            if self.applied.parent().is_none() {
                line.row.add_suffix(&self.applied);
            }
        }
        set_text(&self.applied, word);
        let mut any = false;
        for (group, ways) in self.ways.iter().zip(ways(network)) {
            any |= !ways.is_empty();
            group.root.set_visible(!ways.is_empty());
            group.set_count(ways.len());
            let ways = ways.into_iter().enumerate();
            group.say(
                ways.map(|(index, way)| (index, None, way.title, way.detail))
                    .collect(),
            );
        }
        self.nothing.set_visible(!any);
    }
}
