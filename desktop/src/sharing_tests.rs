//! "Shared settings" in the real window. The hosts are synthetic: a file says how each of them
//! stands to the shared settings, and a test writes what an operation leaves behind.
use super::*;
use serde_json::{json, Value};
use subyard_veranda::status::Icon;

const NAME: &str = "CODING_TOOL_GIT_APPROVAL";
const TITLE: &str = "Whether coding tools ask before they commit or push";
const FAR: &str = "user@owner.test";

/// A host with these values of the setting, the weakest first.
fn has(layers: Value) -> Value {
    json!({"settings": {NAME: {"layers": layers}}})
}
fn follows(value: &str) -> Value {
    has(json!({"default": "off", "shared": value}))
}
fn hides(value: &str, own: &str) -> Value {
    has(json!({"default": "off", "shared": value, "host": own}))
}
fn with(mut host: Value, more: Value) -> Value {
    let more = more.as_object().unwrap().clone();
    host.as_object_mut().unwrap().extend(more);
    host
}
/// It has something that did not reach the Git server: this value, or something else.
fn unsent(host: Value, value: Option<&str>) -> Value {
    let name = value.map_or("SSH_PORT", |_| NAME);
    with(
        host,
        json!({"git": {"ahead": 1, "relation": "ahead"}, "history": {"ahead": 1},
               "outgoing": {name: value.unwrap_or("2022")}}),
    )
}
/// It has, and the Git server has something else by now.
fn diverged(host: Value) -> Value {
    with(
        host,
        json!({"git": {"ahead": 1, "behind": 1, "relation": "diverged"}, "history": {"ahead": 1, "behind": 1}}),
    )
}

/// It is not connected to the shared settings.
fn apart(layers: Value) -> Value {
    let sync = json!({"registration": "not-configured", "git": null});
    with(has(layers), json!({"sync": sync}))
}
const SET_UP: &str = "Set up shared settings…";
const ADDRESS: &str = "ssh://git@git.example/config.git";

fn inside(widget: &gtk::Widget) -> Vec<gtk::Widget> {
    let mut parts = vec![];
    let mut next = widget.first_child();
    while let Some(part) = next {
        next = part.next_sibling();
        parts.extend(inside(&part));
        parts.push(part);
    }
    parts
}
impl Fixture {
    /// This computer and servers of these names, and the page about them.
    fn sharing(hosts: Value, servers: &[&str]) -> Self {
        let fixture = Self::open(&["default"]);
        fixture.set("shares", &hosts.to_string());
        for server in servers {
            fixture.connect_to(server);
        }
        fixture.select(0);
        fixture.wait("this computer", || fixture.page() == "This computer");
        fixture.refresh();
        fixture.compare();
        fixture
    }
    fn says(&self, text: &str) {
        assert!(self.shows(text), "no {text:?}; shown: {}", self.text());
    }
    fn shares(&self, hosts: Value) {
        self.set("shares", &hosts.to_string());
    }
    /// Opens the page and waits for every host.
    fn compare(&self) {
        let navigation = self.navigation();
        let mut row = navigation.first_child();
        while let Some(next) = row.clone().filter(|row| row.widget_name() != names::SHARED) {
            row = next.next_sibling();
        }
        let row = row.unwrap().downcast::<gtk::ListBoxRow>().unwrap();
        row.grab_focus();
        navigation.select_row(Some(&row));
        self.wait("the page", || self.page() == names::SHARED);
        self.checked();
    }
    fn checked(&self) {
        self.wait("every host", || {
            !self.shows("Checking") && !self.shows("Being changed") && !self.shows("being read")
        });
    }
    /// The navigator says that a setting needs attention.
    fn marked(&self) -> bool {
        let rows = self.widgets().into_iter();
        let mut rows = rows.filter(|part| part.widget_name() == names::SHARED);
        rows.any(|row| {
            inside(&row).iter().any(|part| {
                let icon = part
                    .downcast_ref::<gtk::Image>()
                    .and_then(|image| image.icon_name());
                part.is_visible() && icon.as_deref() == Some(Icon::Attention.name())
            })
        })
    }
    fn line(&self, title: &str) -> gtk::ListBoxRow {
        let rows = self.widgets().into_iter();
        let mut rows = rows.filter_map(|widget| widget.downcast::<gtk::ListBoxRow>().ok());
        rows.find(|row| row.widget_name() == title).unwrap()
    }
    /// Opens one setting from the table.
    fn one(&self, title: &str) {
        self.line(title).activate();
        self.wait("the setting", || {
            self.button("Back to all shared settings").is_some()
        });
        self.checked();
    }
    /// What the last plan was asked for.
    fn planned(&self) -> String {
        let asked = fs::read_to_string(self.root.join("asked")).unwrap_or("[]".into());
        let asked: Vec<String> = serde_json::from_str(&asked).unwrap();
        asked.join(" ")
    }
    fn confirm(&self, name: &str) {
        self.wait("the plan", || {
            self.button("Discard").is_some() && self.is_open(name)
        });
        // The dialog is on its way to the screen for some frames.
        self.pump(Duration::from_millis(300));
        self.click(name);
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn hosts_stand_side_by_side_and_a_row_asks_its_own_host() {
    let before = json!({"here": follows("prompt"), "far": hides("prompt", "no")});
    let fixture = Fixture::sharing(before, &[FAR]);
    fixture.says("Differs: no on 1, prompt on 1 · own value in the way on 1");
    fixture.says("Need attention 1");
    let row = fixture.line(TITLE);
    assert!(gtk::test_accessible_has_property(
        &row,
        gtk::AccessibleProperty::Description
    ));
    assert!(fixture.marked());
    fixture.fits_folded("the table");
    fixture.one(TITLE);
    fixture.says("Shared value: prompt");
    assert_eq!(
        fixture.focus(),
        fixture
            .button("Back to all shared settings")
            .map(|back| back.upcast())
    );
    fixture.fits_folded("one setting");
    let remove = format!("Use shared value… ({FAR})");
    assert!(fixture
        .button(&remove)
        .unwrap()
        .has_css_class("suggested-action"));

    // The plan is one of that host, and the page stays.
    fixture.set("requests", "");
    fixture.click(&remove);
    fixture.confirm("Reset setting");
    assert_eq!(
        fixture.planned(),
        format!("unset {NAME} --scope host --local")
    );
    assert_eq!(fixture.page(), names::SHARED);
    fixture.wait("the running operation", || fixture.shows("Being changed"));
    assert!(
        fixture.button(&remove).is_none(),
        "nothing is offered meanwhile"
    );
    fixture.shares(json!({"here": follows("prompt"), "far": follows("prompt")}));
    fixture.set("finish", "");
    fixture.wait("the same value", || fixture.shows("prompt on 2 hosts"));
    fixture.checked();
    let suggested = fixture
        .widgets()
        .into_iter()
        .filter(|part| part.has_css_class("suggested-action"));
    assert_eq!(suggested.filter(|part| part.is_sensitive()).count(), 0);

    assert!(!fixture.marked());

    // At rest no host is read.
    fixture.pump(Duration::from_millis(500));
    fixture.set("requests", "");
    fixture.pump(Duration::from_secs(3));
    assert_eq!(
        fs::read_to_string(fixture.root.join("requests")).unwrap(),
        ""
    );

    // The keyboard comes back to the setting, and the object behind the page is still there.
    fixture.click("Back to all shared settings");
    let row = fixture.line(TITLE);
    fixture.wait("the focus", || {
        fixture.focus().as_ref() == Some(row.upcast_ref())
    });
    fixture.select(0);
    fixture.wait("the object", || fixture.page() == "This computer");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_host_that_is_off_keeps_its_last_value_and_is_read_when_it_answers() {
    let hosts = json!({"here": follows("prompt"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.says("prompt on 2 hosts");
    fixture.one(TITLE);
    fixture.set("ssh-failure", "Connection refused\n");
    fixture.wait("the lost host", || {
        fixture.shows("The value is from the last answer.") && fixture.shows("Can’t reach")
    });
    fixture.says("could not be compared on 1");
    fixture.unset("ssh-failure");
    fixture.click("Refresh");
    fixture.wait("the host again", || fixture.shows("prompt on 2 hosts"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_setting_is_saved_for_all_hosts_and_a_save_that_was_not_sent_leads_to_its_page() {
    let hosts = json!({"here": follows("prompt"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.select(0);
    fixture.wait("the object", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    fixture.edit(TITLE);
    let text = format!("{FAR} takes the value when it receives the shared settings.");
    fixture.wait("the other host", || fixture.shows(&text));
    let choose = || {
        fixture
            .check("On all hosts that share these settings")
            .set_active(true);
        fixture.find::<adw::EntryRow>().set_text("ask");
    };
    choose();
    fixture.fits_folded("the choice");
    // The value changes on the host after the dialog has shown it.
    fixture.shares(json!({"here": follows("no"), "far": follows("prompt")}));
    fixture.set("asked", "[]");
    fixture.click("Review change");
    fixture.wait("the reason", || {
        fixture.shows("The setting has changed on this host since this dialog was opened.")
    });
    assert_eq!(fixture.planned(), "", "nothing was planned");
    fixture.wait("the new value", || fixture.is_open("Review change"));
    fixture.click("Review change");
    fixture.confirm("Save for all hosts");
    let asked = format!("set {NAME} ask --scope shared --git --pull");
    assert_eq!(fixture.planned(), asked);
    // Meanwhile the user writes something else, which is not what was saved.
    fixture.wait("the closed review", || fixture.dialogs() == 0);
    fixture.edit(TITLE);
    fixture.find::<adw::EntryRow>().set_text("later");
    fixture.leave();
    fixture.shares(json!({"here": unsent(follows("ask"), Some("ask")), "far": follows("prompt")}));
    fixture.unset("looked-far");
    fixture.set("fail-send", "");
    fixture.wait("what was not sent", || {
        fixture.shows("was saved on this computer, but it did not reach the Git server")
    });
    // The other host is read again, whichever page is open.
    fixture.wait("the look of the other host", || {
        fixture.root.join("looked-far").exists()
    });
    fixture.says("not saved yet");
    fixture.fits_folded("a save that was not sent");
    fixture.click("Repository");
    fixture.wait("the page", || {
        fixture.shows("1 change of this host is not shared")
    });

    // The host differs by now, so it cannot send it.
    fixture.shares(
        json!({"here": diverged(unsent(follows("ask"), Some("ask"))), "far": follows("prompt")}),
    );
    fixture.compare();
    fixture.wait("the other way", || {
        fixture.shows("Take the shared version on the page Repository of this computer.")
    });
    fixture.says("was saved on this computer, but it did not reach the Git server");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_shared_value_is_removed_after_the_page_said_what_each_host_has_then() {
    let hosts = json!({"here": follows("prompt"), "far": hides("prompt", "no")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.select(0);
    fixture.wait("the object", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    fixture.edit(TITLE);
    fixture.find::<adw::EntryRow>().set_text("mine");
    fixture.leave();
    fixture.compare();
    fixture.one(TITLE);
    fixture.click("Remove the shared value…");
    fixture.wait("the question", || fixture.shows("What each host has then"));
    fixture.says("off · default of Subyard");
    fixture.says("no · saved on this host");
    let review = fixture.button("Review plan").unwrap();
    assert!(!review.is_focus());
    fixture.fits_folded("the removal");
    fixture.click("Review plan");
    fixture.wait("the plan", || fixture.is_open("Remove for all hosts"));
    assert_eq!(
        fixture.planned(),
        format!("unset {NAME} --scope shared --git --pull")
    );
    fixture.says("Remove a shared value, from this computer?");
    // Another change waits there. That is no result of this operation.
    let mut without = unsent(has(json!({"default": "off"})), None);
    without["outgoing"][NAME] = "prompt".into();
    fixture.shares(json!({"here": without, "far": hides("prompt", "no")}));
    fixture.set("fail-send", "");
    fixture.confirm("Remove for all hosts");
    fixture.wait("the end", || {
        fixture.shows("Failed: Remove a shared value, from this computer")
            && fixture.shows("Something saved on this computer is not on the Git server.")
    });
    assert!(!fixture.shows("was saved on"));
    // The text of the user has nothing to do with it, also when a removal ends well.
    let kept = || {
        fixture.select(0);
        fixture.edit(TITLE);
        assert_eq!(fixture.find::<adw::EntryRow>().text(), "mine");
        fixture.leave();
    };
    kept();
    fixture.unset("fail-send");
    fixture.shares(json!({"here": follows("prompt"), "far": hides("prompt", "no")}));
    fixture.compare();
    fixture.click("Refresh");
    fixture.checked();
    fixture.wait("the way", || fixture.is_open("Remove the shared value…"));
    fixture.click("Remove the shared value…");
    fixture.click("Review plan");
    fixture.confirm("Remove for all hosts");
    fixture.set("finish", "");
    fixture.wait("the end", || {
        fixture.shows("Reported as done: Remove a shared value, from this computer")
    });
    kept();
    // The host still showed the value. Once it does not, the result is there.
    let without = has(json!({"default": "off"}));
    fixture.shares(json!({"here": without, "far": hides("prompt", "no")}));
    fixture.compare();
    fixture.click("Refresh");
    fixture.checked();
    fixture.wait("the result", || {
        fixture.shows("Removed a shared value, from this computer")
            && fixture.shows("The host shows the result.")
    });
}

/// The plan of a save is over or lost. Meanwhile the value changed on the host.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_save_for_all_that_is_reviewed_again_is_compared_with_its_dialog() {
    let hosts = json!({"here": follows("prompt"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.select(0);
    fixture.wait("the object", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    let everywhere = "On all hosts that share these settings";
    let asks = |value: &str| {
        fixture.wait("the choice", || fixture.check(everywhere).is_sensitive());
        fixture.check(everywhere).set_active(true);
        fixture.find::<adw::EntryRow>().set_text(value);
        fixture.click("Review change");
    };
    fixture.edit(TITLE);
    fixture.set("plan-seconds", "1");
    asks("ask");
    fixture.wait("the end of the plan", || fixture.shows("no longer valid"));
    fixture.unset("plan-seconds");
    // Nothing changed: the same plan again, compared once more later.
    fixture.set("asked", "[]");
    fixture.set("plan-seconds", "1");
    fixture.click("Review again");
    let asked = format!("set {NAME} ask --scope shared --git --pull");
    fixture.wait("the plan", || fixture.planned() == asked);
    fixture.wait("its end", || fixture.shows("no longer valid"));
    fixture.unset("plan-seconds");
    let changed = "The setting has changed on this host since this dialog was opened.";
    let compared = |what: &str| {
        fixture.wait(what, || {
            fixture.shows(changed) && fixture.is_open("Review change")
        });
        assert_eq!(fixture.planned(), "", "{what}: nothing was planned");
        assert_eq!(fixture.find::<adw::EntryRow>().text(), "ask");
        assert!(fixture.check(everywhere).is_active());
        assert!(!fixture.shows("Not started") && !fixture.shows("Review again"));
    };
    fixture.shares(json!({"here": follows("no"), "far": follows("prompt")}));
    fixture.set("asked", "[]");
    fixture.click("Review again");
    compared("a plan that is over");

    // The session of the review is lost.
    fixture.click("Review change");
    fixture.wait("the plan", || fixture.is_open("Save for all hosts"));
    // Each of its sessions takes one mark.
    fixture.wait("the lost review", || {
        fixture.set("exit-on-here", "");
        fixture.shows("Not started:")
    });
    let _ = fs::remove_file(fixture.root.join("exit-on-here"));
    fixture.wait("the host", || fixture.connected());
    fixture.shares(json!({"here": follows("off"), "far": follows("prompt")}));
    fixture.set("asked", "[]");
    fixture.wait("the next review", || fixture.is_open("Review again"));
    fixture.pump(Duration::from_millis(500));
    fixture.click("Review again");
    compared("a lost session");
}

/// A dialog that the user opens meanwhile stays, whatever the comparison says.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_review_again_gives_way_to_another_dialog() {
    let hosts = json!({"here": follows("prompt"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.select(0);
    fixture.wait("the object", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    fixture.edit(TITLE);
    let everywhere = "On all hosts that share these settings";
    fixture.wait("the choice", || fixture.check(everywhere).is_sensitive());
    fixture.check(everywhere).set_active(true);
    fixture.find::<adw::EntryRow>().set_text("ask");
    fixture.set("plan-seconds", "1");
    // The user goes on before the plan is there, so its review is in the bar and has no dialog.
    fixture.set("hold-plan", "");
    fixture.click("Review change");
    fixture.wait("the bar", || {
        fixture.dialogs() == 0 && fixture.shows("The host is preparing the plan")
    });
    fixture.select(-1);
    fixture.wait("all hosts", || fixture.page() == "Hosts and yards");
    fixture.unset("hold-plan");
    fixture.wait("the end of the plan", || fixture.shows("no longer valid"));
    fixture.unset("plan-seconds");
    fixture.set("asked", "[]");
    fixture.select(0);
    fixture.wait("the object again", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    fixture.stack().set_visible_child_name("Overview");
    let again = |stays: bool| {
        fixture.set("hold-status-here", "");
        fixture.click("Review again");
        fixture.wait("the question", || {
            fixture.shows("Checking that nothing changed on the host since.")
        });
        assert_eq!(fixture.dialogs(), 0);
        ActionRowExt::activate(&fixture.row("Create yard…"));
        fixture.wait("the other dialog", || fixture.dialogs() == 1);
        if !stays {
            fixture.leave();
        }
        fixture.unset("hold-status-here");
        fixture.wait("the reason", || {
            fixture.shows("Something else was opened meanwhile, so nothing was asked.")
        });
        fixture.pump(Duration::from_millis(500));
        assert_eq!(fixture.dialogs(), usize::from(stays));
        assert_eq!(fixture.planned(), "");
        if stays {
            fixture.leave();
        }
    };
    again(true);
    again(false);
    fixture.shares(json!({"here": follows("no"), "far": follows("prompt")}));
    again(true);
    // The review can still be reached.
    fixture.click("Review again");
    fixture.wait("the dialog of the setting", || {
        fixture.shows("The setting has changed on this host since this dialog was opened.")
    });
    assert_eq!(fixture.find::<adw::EntryRow>().text(), "ask");
}

/// Nobody knows how the save ended. What is known of its host is told all the same.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn an_unknown_end_of_a_save_says_what_waits_on_its_host() {
    let hosts =
        json!({"here": follows("prompt"), "far": follows("prompt"), "2": follows("prompt")});
    let slow = "user2@owner.test";
    let fixture = Fixture::sharing(hosts, &[FAR, slow]);
    // One host has something that is not sent, and another one is slow.
    let far = unsent(follows("prompt"), None);
    fixture.shares(json!({"here": follows("prompt"), "far": far, "2": follows("prompt")}));
    fixture.set("hold-status-2", "");
    fixture.click("Refresh");
    fixture.wait("the hosts", || fixture.shows("not sent on 1"));
    fixture.select(0);
    fixture.wait("the object", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    fixture.edit(TITLE);
    let warning = format!("{FAR} has something that is not sent; it cannot receive before that.");
    fixture.wait("what is known", || {
        fixture.shows(&warning) && fixture.shows(&format!("Checking {slow}…"))
    });
    fixture
        .check("On all hosts that share these settings")
        .set_active(true);
    fixture.find::<adw::EntryRow>().set_text("ask");
    fixture.click("Review change");
    fixture.confirm("Save for all hosts");
    fixture.unset("hold-status-2");
    fixture.wait("the save", || {
        fixture.shows("Saving a setting for all hosts")
    });
    let here = unsent(follows("prompt"), None);
    fixture.shares(json!({"here": here, "far": follows("prompt"), "2": follows("prompt")}));
    fixture.set("crash", "");
    fixture.wait("the unknown end", || fixture.shows("Outcome unknown: "));
    fixture.unset("crash");
    fixture.wait("what waits there", || {
        fixture.shows("Not everything was sent")
            && fixture.shows("Something saved on this computer is not on the Git server.")
    });
    fixture.says("Outcome unknown: ");
    fixture.fits_folded("an unknown end");
    fixture.click("Repository");
    fixture.wait("the page", || {
        fixture.shows("1 change of this host is not shared")
    });
}

/// The shared value is hidden here, so each place has another value to save.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn the_place_to_save_decides_anew_whether_there_is_something_to_save() {
    let hosts = json!({"here": hides("prompt", "no"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.select(0);
    fixture.wait("the object", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    fixture.edit(TITLE);
    let everywhere = fixture.check("On all hosts that share these settings");
    let here = fixture.check("Only on this host");
    fixture.wait("the choice", || everywhere.is_sensitive());
    for _ in 0..2 {
        assert!(!fixture.is_open("Review change"));
        everywhere.set_active(true);
        fixture.wait("the value for all", || fixture.is_open("Review change"));
        here.set_active(true);
        fixture.wait("the value here", || !fixture.is_open("Review change"));
    }
    // Nothing was written.
    fixture.leave();
    assert!(!fixture.shows("not saved yet"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_review_reads_its_own_host_again() {
    let hosts = json!({"here": follows("prompt"), "far": hides("prompt", "no")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.one(TITLE);
    fixture.click(&format!("Use shared value… ({FAR})"));
    fixture.wait("the plan", || fixture.is_open("Reset setting"));
    fixture.set("unloaded", "");
    fixture.click("Refresh");
    fixture.wait("the obstacle", || {
        fixture.shows("The host does not answer now.") && fixture.is_open("Try again")
    });
    assert!(!fixture.is_open("Reset setting"));
    fixture.unset("unloaded");
    fixture.unset("looked-far");
    fixture.click("Try again");
    fixture.wait("the host of the plan", || fixture.is_open("Reset setting"));
    assert!(fixture.root.join("looked-far").exists());
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_host_that_differs_takes_the_shared_version_from_both_pages() {
    let stuck = diverged(follows("prompt"));
    let hosts = json!({"here": stuck, "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.set("stuck", "");
    fixture.one(TITLE);
    let state = fixture.labels().into_iter();
    let mut state = state.filter(|label| label.text() == "Differs from the shared copy");
    let lines = state.next().unwrap().layout().line_count();
    assert_eq!(lines, 1, "a wide page has room for the state");
    fixture.fits_folded("a setting of two versions");
    fixture.click("Take the shared version… (This computer)");
    fixture.wait("the plan", || fixture.is_open("Take the shared version"));
    fixture.pump(Duration::from_millis(300));
    assert_eq!(fixture.planned(), "sync pull --set-aside");
    fixture.click("Discard");
    fixture.wait("the page", || fixture.dialogs() == 0);

    fixture.select(0);
    fixture.stack().set_visible_child_name("Repository");
    fixture.wait("the state", || fixture.is_open("Take the shared version…"));
    assert!(fixture.button("Receive the shared settings").is_none());
    fixture.fits_folded("two versions");
    fixture.set("asked", "[]");
    fixture.click("Take the shared version…");
    fixture.wait("the plan", || fixture.is_open("Take the shared version"));
    fixture.pump(Duration::from_millis(300));
    assert_eq!(fixture.planned(), "sync pull --set-aside");
    fixture.says("is set aside there");
    fixture.click("Discard");
    fixture.wait("the page", || fixture.dialogs() == 0);
    // The page leads to all hosts.
    fixture.click("Compare all hosts");
    fixture.wait("all hosts", || fixture.page() == names::SHARED);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_receive_that_brings_nothing_is_an_answer_and_no_question() {
    let blind = with(
        hides("prompt", "no"),
        json!({"history": {"fetch": "failed", "fetchFailure": "network"}}),
    );
    let fixture = Fixture::sharing(json!({"here": follows("prompt"), "far": blind}), &[FAR]);
    fixture.one(TITLE);
    fixture.says("Cannot tell whether newer settings wait.");
    fixture.set("nothing-new", "");
    fixture.click(&format!("Receive… ({FAR})"));
    fixture.wait("the answer", || {
        fixture.shows(&format!(
            "Nothing is new: {FAR} has the newest shared settings."
        ))
    });
    assert_eq!(fixture.dialogs(), 0);
    // Now the value in the way can go.
    fixture.wait("the next step", || {
        fixture.is_open(&format!("Use shared value… ({FAR})"))
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn hosts_without_a_repository_are_led_to_connect_one() {
    let apart = apart(json!({"default": "off", "host": "no"}));
    let fixture = Fixture::sharing(json!({"here": apart, "far": apart}), &[FAR]);
    fixture.says("One list of settings for all your hosts");
    fixture.fits_folded("no host is connected");
    assert!(fixture.is_open(SET_UP));
    fixture.press("<Alt>2");
    fixture.wait("the hosts", || {
        fixture.shows("Which hosts follow the shared settings.")
    });
    fixture.fits_folded("the hosts");
    fixture.click(&format!("Connect {FAR} to the shared settings…"));
    let title = format!("Connect {FAR} to the shared settings");
    fixture.wait("the dialog", || fixture.shows(&title));
    assert_eq!(fixture.page(), names::SHARED);
    fixture.leave();
    // One of them has it: the other one stands apart.
    fixture.shares(json!({"here": follows("prompt"), "far": apart}));
    fixture.click("Refresh");
    fixture.checked();
    // The page is where the user left it.
    fixture.says("Which hosts follow the shared settings.");
    fixture.press("<Alt>1");
    fixture.wait("the one host", || {
        fixture.shows(&format!("{FAR} is not connected to the shared settings"))
    });
    fixture.press("<Alt>2");
    fixture.wait("the address", || {
        fixture.shows("Where the shared settings are")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_row_leads_to_the_setting_on_its_host() {
    let hosts = json!({"here": follows("prompt"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.one(TITLE);
    fixture.click(&format!("Change on this host… ({FAR})"));
    fixture.wait("the setting", || {
        fixture.page() == FAR && fixture.shows("Where the value comes from")
    });
    fixture.click("Compare all hosts");
    fixture.wait("the same setting", || {
        fixture.page() == names::SHARED && fixture.shows("Shared value: prompt")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_host_that_is_slow_holds_up_no_other() {
    let hosts = json!({"here": hides("prompt", "no"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.set("hold-shared-far", "");
    fixture.one(TITLE);
    fixture.click("Refresh");
    fixture.wait("one host", || {
        fixture.shows("Checking…") && fixture.is_open("Use shared value… (This computer)")
    });
    fixture.unset("hold-shared-far");
    fixture.checked();
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn many_hosts_and_settings_fit_and_stay_quick() {
    let many = |own: Option<&str>| {
        let settings = (0..100).map(|index| {
            let mut layers = json!({"default": "off", "shared": "prompt"});
            if let Some(own) = own.filter(|_| index % 3 == 0) {
                layers["host"] = own.into();
            }
            let name = format!("SHARED_SAMPLE_{}", (b'A' + index / 26) as char);
            let name = format!("{name}{}", (b'A' + index % 26) as char);
            (name, json!({"summary": "A sample", "layers": layers}))
        });
        json!({"settings": settings.collect::<serde_json::Map<_, _>>()})
    };
    let servers: Vec<_> = (2..13)
        .map(|index| format!("user{index}@owner.test"))
        .collect();
    let mut hosts = json!({"here": many(None)});
    for index in 2..13 {
        hosts[index.to_string()] = many((index % 4 == 0).then_some("no"));
    }
    let servers: Vec<_> = servers.iter().map(String::as_str).collect();
    let fixture = Fixture::sharing(hosts, &servers);
    fixture.wait("all hosts", || fixture.shows("What 12 hosts have"));
    fixture.fits_folded("many hosts");
    // The longest pause between two beats of the main loop, until every answer was drawn. The answers
    // of the hosts are held back, and then come in one after another.
    let pause = |act: &dyn Fn()| {
        let last = std::rc::Rc::new(std::cell::Cell::new((Instant::now(), Duration::ZERO)));
        let beats = last.clone();
        let heart = glib::timeout_add_local(Duration::from_millis(2), move || {
            let (before, longest) = beats.get();
            beats.set((Instant::now(), longest.max(before.elapsed())));
            glib::ControlFlow::Continue
        });
        let keys: Vec<_> = std::iter::once("here".into())
            .chain((2..13).map(|index: usize| index.to_string()))
            .collect();
        for key in &keys {
            fixture.set(&format!("hold-shared-{key}"), "");
        }
        act();
        for key in &keys {
            fixture.pump(Duration::from_millis(60));
            fixture.unset(&format!("hold-shared-{key}"));
        }
        fixture.checked();
        fixture.pump(Duration::from_millis(100));
        heart.remove();
        last.get().1
    };
    let chip = |name: &str| {
        let widgets = fixture.widgets().into_iter();
        let mut chips = widgets.filter_map(|part| part.downcast::<gtk::ToggleButton>().ok());
        let named =
            |chip: &gtk::ToggleButton| chip.label().is_some_and(|label| label.starts_with(name));
        chips.find(named).unwrap()
    };
    for (what, act) in [
        ("a refresh", &(|| fixture.click("Refresh")) as &dyn Fn()),
        ("a filter", &|| chip("Need attention").set_active(true)),
        ("all again", &|| chip("All").set_active(true)),
    ] {
        let longest = pause(act);
        eprintln!("{what}: {longest:?}");
        // Far less on a free machine. This is only the safety stop for one that is busy.
        assert!(longest < Duration::from_secs(5), "{what}: {longest:?}");
    }
}

/// A save for all of a server that needs the administrator password. A closed dialog sends nothing,
/// and the comparisons before and after it are those of every save.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_save_for_all_with_a_password_is_compared_before_and_read_after() {
    let (right, wrong) = (invented(), invented());
    let hosts = json!({"here": follows("prompt"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.select(2);
    fixture.wait("the server", || {
        fixture.page() == FAR && fixture.connected()
    });
    fixture.asks(NO_HELPER, &[(PROMPT, &right)]);
    let everywhere = "On all hosts that share these settings";
    let label = format!("Administrator password of {FAR}");
    let asked = format!("set {NAME} ask --scope shared --git --pull");
    let sent = || fixture.requested("stream operation.execute");
    fixture.edit(TITLE);
    fixture.wait("the choice", || fixture.check(everywhere).is_sensitive());
    fixture.check(everywhere).set_active(true);
    fixture.find::<adw::EntryRow>().set_text("ask");
    fixture.click("Review change");
    fixture.confirm("Save for all hosts");
    fixture.asked(&label);
    assert_eq!(fixture.planned(), asked);
    assert_eq!(fixture.requested("stream operation.plan"), 1);

    // Nothing is sent. The same text that waits on the host by now came from somebody else.
    fixture.shares(json!({"here": follows("prompt"), "far": unsent(follows("ask"), Some("ask"))}));
    fixture.set("requests", "");
    fixture.leave_password();
    fixture.wait("the end", || {
        fixture.shows("You cancelled the password dialog. Nothing was changed.")
    });
    fixture.wait("the host is read again", || {
        fixture.requested("host.sync.status") > 0
    });
    fixture.pump(Duration::from_millis(500));
    assert!(!fixture.shows("was saved on") && fixture.shows("Cancelled: Save a setting"));
    assert_eq!(sent(), 0);

    // The server refuses a wrong password before it starts anything, so this is not its result
    // either.
    fixture.shares(json!({"here": follows("prompt"), "far": follows("prompt")}));
    fixture.press_bar("Review again");
    fixture.confirm("Save for all hosts");
    fixture.asked(&label);
    fixture.shares(json!({"here": follows("prompt"), "far": unsent(follows("ask"), Some("ask"))}));
    fixture.set("requests", "");
    fixture.answer(&wrong);
    fixture.wait("the refusal", || fixture.shows("Failed: Save a setting"));
    fixture.wait("the host is read again", || {
        fixture.requested("host.sync.status") > 0
    });
    fixture.pump(Duration::from_millis(500));
    assert!(!fixture.shows("was saved on") && fixture.shows("Failed: Save a setting"));
    assert!(fixture.shows("The password is wrong, or the server asks for more than a password"));
    assert!(fixture.is_open("Review again") && fixture.shows("not saved yet"));
    assert_eq!(sent(), 1);

    // The next review is compared with what the dialog showed.
    fixture.shares(json!({"here": follows("prompt"), "far": follows("no")}));
    fixture.set("asked", "[]");
    fixture.press_bar("Review again");
    fixture.wait("the reason", || {
        fixture.shows("The setting has changed on this host since this dialog was opened.")
            && fixture.is_open("Review change")
    });
    assert_eq!(fixture.planned(), "", "nothing was planned");
    fixture.click("Review change");
    fixture.confirm("Save for all hosts");
    fixture.asked(&label);
    // The connection ends while the dialog waits: the host is read again too.
    fixture.set("requests", "");
    fixture.set("stream-lost", "");
    fixture.wait("the end", || {
        fixture.shows("Not started: Save a setting") && fixture.dialogs() == 0
    });
    fixture.wait("the host is read again", || {
        fixture.requested("host.sync.status") > 0
    });
    fixture.unset("stream-lost");
    // Nothing changed this time.
    fixture.press_bar("Review again");
    fixture.confirm("Save for all hosts");
    fixture.asked(&label);
    fixture.answer(&right);
    fixture.wait("the run", || {
        fixture.shows("It reports nothing before the end.")
    });
    fixture.shares(json!({"here": follows("prompt"), "far": follows("ask")}));
    fixture.unset("looked-here");
    fixture.set("finish", "");
    fixture.wait("the end", || {
        fixture.shows("Saved a setting for all hosts")
            && fixture.shows("The host shows the result.")
    });
    assert_eq!(sent(), 1);
    fixture.wait("the look of the other host", || {
        fixture.root.join("looked-here").exists()
    });
    assert!(!fixture.stored("desktop").contains("unknown"));
    fixture.nowhere(&right);
}

/// The plan of the server did not say that it needs the password, so the user asks for the dialog.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_shared_change_goes_on_with_a_password_that_nobody_announced() {
    let right = invented();
    let hosts = json!({"here": follows("prompt"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.select(2);
    fixture.wait("the server", || {
        fixture.page() == FAR && fixture.connected()
    });
    fixture.asks(NO_HELPER, &[(PROMPT, &right)]);
    fixture.unset("privilege");
    let everywhere = "On all hosts that share these settings";
    let label = format!("Administrator password of {FAR}");
    fixture.edit(TITLE);
    fixture.wait("the choice", || fixture.check(everywhere).is_sensitive());
    fixture.check(everywhere).set_active(true);
    fixture.find::<adw::EntryRow>().set_text("ask");
    fixture.click("Review change");
    fixture.confirm("Save for all hosts");
    fixture.wait("the refusal", || fixture.is_open("Enter password"));
    assert_eq!(fixture.requested("stream operation.plan"), 0);
    // The host is compared first, and then the plan is one of a stream.
    fixture.set("requests", "");
    fixture.press_bar("Enter password");
    fixture.confirm("Save for all hosts");
    fixture.asked(&label);
    let requests = fs::read_to_string(fixture.root.join("requests")).unwrap();
    let place = |method: &str| requests.lines().position(|line| line == method);
    assert!(place("host.sync.status").unwrap() < place("stream operation.plan").unwrap());
    assert_eq!(place("operation.plan"), None);
    let unknown = format!("Outcome unknown: A change of the settings of {FAR}");
    // It was saved and not sent, and nobody knows what else was done: both are told.
    fixture.shares(json!({"here": follows("prompt"), "far": unsent(follows("ask"), Some("ask"))}));
    fixture.set("late-refusal", "");
    fixture.answer(&right);
    fixture.wait("what was not sent", || {
        fixture.shows("but it did not reach the Git server") && fixture.is_open("Repository")
    });
    fixture.says(&unknown);
    fixture.fits_folded("a save with a password that was not sent");
    fixture.press_bar("Dismiss");
    fixture.pump(Duration::from_millis(300));
    fixture.says(&unknown);
    assert!(fixture.stored("desktop").contains("unknown"));
    fixture.unset("late-refusal");

    // A host of two versions refuses the first plan of the stream, which leads to the other one.
    let stuck = diverged(follows("prompt"));
    fixture.shares(json!({"here": follows("prompt"), "far": stuck}));
    fixture.set("stuck", "");
    fixture.compare();
    fixture.click("Refresh");
    fixture.checked();
    fixture.one(TITLE);
    fixture.click(&format!("Take the shared version… ({FAR})"));
    fixture.confirm("Take the shared version");
    fixture.wait("the refusal", || fixture.is_open("Enter password"));
    fixture.set("requests", "");
    fixture.checked();
    fixture.press_bar("Enter password");
    fixture.confirm("Take the shared version");
    fixture.asked(&label);
    assert_eq!(fixture.planned(), "sync pull --set-aside");
    assert_eq!(fixture.requested("stream operation.plan"), 2);
    assert_eq!(fixture.requested("operation.plan"), 0);
    assert_eq!(fixture.page(), names::SHARED);
    fixture.answer(&right);
    fixture.shares(json!({"here": follows("prompt"), "far": follows("prompt")}));
    fixture.set("finish", "");
    fixture.wait("the same value", || fixture.shows("prompt on 2 hosts"));
    fixture.nowhere(&right);
}

/// This computer asks while its save for all runs.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_save_that_is_compared_before_the_next_frame_opens_its_review() {
    let hosts = json!({"here": follows("prompt"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.select(0);
    fixture.wait("the object", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    let everywhere = "On all hosts that share these settings";
    fixture.edit(TITLE);
    fixture.wait("the choice", || fixture.check(everywhere).is_sensitive());
    fixture.check(everywhere).set_active(true);
    fixture.find::<adw::EntryRow>().set_text("ask");
    fixture.set("asked", "[]");
    fixture.click("Review change");
    // The button that was pressed is off, and GTK looks for another one in its next frame.
    fixture.wait("the request", || {
        let asked = !fixture.planned().is_empty();
        if !asked {
            GtkWindowExt::set_focus(&fixture.window(), None::<&gtk::Widget>);
        }
        asked
    });
    fixture.confirm("Save for all hosts");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn this_computer_asks_during_a_save_for_all_and_is_read_after_it() {
    let right = invented();
    let hosts = json!({"here": follows("prompt"), "far": follows("prompt")});
    let fixture = Fixture::sharing(hosts, &[FAR]);
    fixture.select(0);
    fixture.wait("the object", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    fixture.asks(NEEDED, &[(PROMPT, &right)]);
    let everywhere = "On all hosts that share these settings";
    let label = "Administrator password of this computer";
    fixture.edit(TITLE);
    fixture.wait("the choice", || fixture.check(everywhere).is_sensitive());
    fixture.check(everywhere).set_active(true);
    fixture.find::<adw::EntryRow>().set_text("ask");
    fixture.click("Review change");
    fixture.confirm("Save for all hosts");
    fixture.asked(label);
    // The host had saved it before it asked: both are told.
    fixture.shares(json!({"here": unsent(follows("prompt"), None), "far": follows("prompt")}));
    fixture.leave_password();
    fixture.wait("the end", || {
        fixture.shows("You cancelled the password dialog")
            && fixture.shows("Something saved on this computer is not on the Git server.")
    });
    fixture.says("Cancelled: Save a setting");
    assert!(fixture.is_open("Review again") && fixture.is_open("Repository"));
    fixture.fits_folded("a cancelled save beside something that waits");

    fixture.shares(json!({"here": follows("prompt"), "far": follows("prompt")}));
    fixture.press_bar("Review again");
    fixture.confirm("Save for all hosts");
    fixture.asked(label);
    fixture.answer(&right);
    fixture.shares(json!({"here": follows("ask"), "far": follows("prompt")}));
    fixture.unset("looked-far");
    fixture.set("finish", "");
    fixture.wait("the end", || {
        fixture.shows("Saved a setting for all hosts")
            && fixture.shows("The host shows the result.")
    });
    fixture.wait("the look of the other host", || {
        fixture.root.join("looked-far").exists()
    });
    fixture.nowhere(&right);
}

/// Two hosts and an empty repository, from the first page until both follow the shared settings.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn the_list_starts_in_an_empty_repository_and_the_next_host_joins_it() {
    let bare = || apart(json!({"default": "off"}));
    let fixture = Fixture::sharing(json!({"here": bare(), "far": bare()}), &[FAR]);
    fixture.pictures("first", &[1080], || {});
    let line = || fixture.entry("Git address of the repository");
    fixture.click(SET_UP);
    fixture.wait("the dialog", || fixture.shows("Set up the shared settings"));
    assert!(!fixture.is_open("Review plan"));
    line().set_text("https://me:secret@git.example/config.git");
    assert_eq!(line().text(), "");
    fixture.says("without a password or token");
    line().set_text(ADDRESS);
    fixture.wait("the question", || {
        fixture.shows("Say what is in the repository.")
    });
    assert!(!fixture.is_open("Review plan"));
    fixture.fits_folded("the question");

    // Leaving keeps the address, and the page says how far the user got.
    fixture.leave();
    let kept = format!("You entered {ADDRESS} for this computer.");
    fixture.wait("what is kept", || fixture.shows(&kept));
    assert!(!fixture.stored("desktop").contains("secret"));
    fixture.pictures("first-again", &[1080], || {});
    fixture.click(SET_UP);
    fixture.wait("the dialog", || fixture.shows("Set up the shared settings"));
    assert_eq!(line().text(), ADDRESS);
    fixture.check("Nothing yet").set_active(true);
    fixture.wait("the way on", || fixture.is_open("Review plan"));
    fixture.says("This computer starts the list. No value changes");
    fixture.says("Git needs a name and an email address for the first change.");
    fixture.pictures("start", &[1080, 360], || {});
    fixture.fits_folded("the start");
    fixture.click("Review plan");
    fixture.wait("the plan", || fixture.is_open("Start shared settings"));
    fixture.pump(Duration::from_millis(300));
    assert_eq!(fixture.planned(), format!("sync connect {ADDRESS} --init"));
    fixture.says("Start the shared settings with this computer?");
    assert!(!fixture.shows("Git needs a name"), "the plan is there");
    fixture.pictures("start-plan", &[1080], || {});
    fixture.confirm("Start shared settings");
    fixture.wait("the run", || fixture.shows("Starting the shared settings"));
    fixture.shares(json!({"here": follows("prompt"), "far": bare()}));
    fixture.set("finish", "");
    fixture.wait("the end", || {
        fixture.shows("Started the shared settings with this computer")
            && fixture.shows("The host shows the result.")
    });
    fixture.unset("finish");
    fixture.checked();
    assert!(!fixture.stored("desktop").contains("config.git"));

    // The page offers the other host by itself.
    let connect = format!("Connect {FAR} to the shared settings…");
    fixture.wait("the next host", || fixture.is_open(&connect));
    fixture.fits_folded("the next host");
    fixture.pictures("next", &[1080], || {});
    fixture.click(&connect);
    fixture.wait("what changes", || {
        fixture.shows("off now, prompt afterwards")
    });
    assert_eq!(line().text(), ADDRESS, "with the name of the user");
    fixture.says(&format!(
        "{FAR} keeps the values that are saved on it, and these hide the shared ones."
    ));
    assert!(!fixture.shows("What is in the repository?"));
    fixture.pictures("join", &[1080], || {});
    fixture.fits_folded("a host that joins");
    fixture.click("Review plan");
    fixture.wait("the plan", || fixture.is_open("Connect"));
    fixture.pump(Duration::from_millis(300));
    assert_eq!(fixture.planned(), format!("sync connect {ADDRESS}"));
    fixture.says("off now, prompt afterwards");
    fixture.pictures("join-plan", &[1080], || {});
    fixture.fits_folded("the plan of a host that joins");
    fixture.confirm("Connect");
    fixture.wait("the run", || {
        fixture.shows("Connecting the shared settings")
    });
    fixture.shares(json!({"here": follows("prompt"), "far": follows("prompt")}));
    fixture.set("finish", "");
    fixture.wait("both hosts", || fixture.shows("prompt on 2 hosts"));
    fixture.checked();
    assert!(!fixture.shows("not connected to the shared settings"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_start_without_a_plan_names_what_git_needs_and_the_other_case() {
    let bare = apart(json!({"default": "off"}));
    let fixture = Fixture::sharing(json!({"here": bare, "far": bare}), &[FAR]);
    let error = json!({"code": "plan_failed", "message": "synthetic"});
    fixture.set("refuse-plan", &error.to_string());
    fixture.click(SET_UP);
    fixture.wait("the dialog", || fixture.shows("Set up the shared settings"));
    fixture
        .entry("Git address of the repository")
        .set_text(ADDRESS);
    fixture.check("Nothing yet").set_active(true);
    fixture.wait("the way on", || fixture.is_open("Review plan"));
    fixture.click("Review plan");
    fixture.wait("the refusal", || {
        fixture.shows("Not possible now: Start the shared settings with this computer")
            && fixture.shows("“Details” has the likely causes.")
    });
    fixture.click("Details");
    fixture.wait("the causes", || {
        fixture.shows("Maybe Git has no name or no email address for the first change.")
            && fixture.shows("Maybe the repository is not empty")
    });
    fixture.pictures("no-plan", &[1080], || {});
    fixture.leave();
    // The same again, after the user set the name.
    fixture.unset("refuse-plan");
    fixture.click("Review again");
    fixture.wait("the plan", || fixture.is_open("Start shared settings"));
    fixture.click("Discard");
    fixture.wait("the page", || fixture.dialogs() == 0);
    fixture.says(&format!("You entered {ADDRESS} for this computer."));
}

/// The plan names files and no values, so what the dialog said has to be true until the end.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_host_joins_only_while_what_was_said_of_its_values_is_true() {
    let own = || apart(json!({"default": "off", "host": "no"}));
    let fixture = Fixture::sharing(json!({"here": follows("prompt"), "far": own()}), &[FAR]);
    let connect = format!("Connect {FAR} to the shared settings…");
    // The dialog asks anew when it opens: nothing told the window of this change.
    fixture.shares(json!({"here": follows("prompt"), "far": apart(json!({"default": "off"}))}));
    fixture.click(&connect);
    fixture.wait("what is so now", || {
        fixture.shows("off now, prompt afterwards")
    });
    fixture.leave();
    fixture.shares(json!({"here": follows("prompt"), "far": own()}));
    fixture.click(&connect);
    fixture.wait("what stays", || fixture.shows("No value in force changes."));
    fixture.says(&format!("The shared value stays hidden for “{TITLE}”."));
    // Subyard does not show the name of the user.
    fixture.says("Subyard shows this address without the name of the user.");
    fixture.pictures("join-own", &[1080], || {});
    fixture.click("Review plan");
    fixture.wait("the plan", || fixture.is_open("Connect"));
    // Its own value is gone meanwhile.
    fixture.shares(json!({"here": follows("prompt"), "far": apart(json!({"default": "off"}))}));
    fixture.pump(Duration::from_millis(300));
    fixture.click("Refresh");
    fixture.wait("the obstacle", || {
        fixture.shows("What the connection changes is not the same any more")
    });
    assert!(!fixture.is_open("Connect"));
    fixture.pictures("join-moved", &[1080], || {});
    fixture.click("Discard");
    fixture.wait("the page", || fixture.dialogs() == 0);

    // The host with the shared values cannot be read.
    fixture.set("hold-shared-here", "");
    fixture.click("Refresh");
    fixture.click(&connect);
    fixture.wait("the reading", || fixture.shows("The hosts are being read."));
    assert!(!fixture.is_open("Review plan"));
    let unknown = json!({"history": {"fetch": "failed", "fetchFailure": "network"}});
    let blind = with(follows("prompt"), unknown);
    fixture.shares(json!({"here": blind, "far": own()}));
    fixture.unset("hold-shared-here");
    fixture.wait("the reason", || {
        fixture.shows("It is not known which values change") && fixture.is_open("Try again")
    });
    assert!(!fixture.is_open("Review plan"));
    fixture.fits_folded("a host that cannot be compared");
    fixture.pictures("join-unknown", &[1080], || {});
    fixture.shares(json!({"here": follows("prompt"), "far": own()}));
    fixture.click("Try again");
    fixture.wait("the way on", || fixture.is_open("Review plan"));
}

/// Nobody knows how the first connection ended, until the host itself shows it.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_connection_with_an_unknown_end_is_followed_up_once_its_host_shows_it() {
    let bare = || apart(json!({"default": "off"}));
    let fixture = Fixture::sharing(json!({"here": bare(), "far": bare()}), &[FAR]);
    fixture.click(SET_UP);
    fixture.wait("the dialog", || fixture.shows("Set up the shared settings"));
    let line = || fixture.entry("Git address of the repository");
    line().set_text(ADDRESS);
    fixture.check("Nothing yet").set_active(true);
    fixture.wait("the way on", || fixture.is_open("Review plan"));
    fixture.click("Review plan");
    fixture.confirm("Start shared settings");
    fixture.wait("the run", || fixture.shows("Starting the shared settings"));
    fixture.set("crash", "");
    fixture.wait("an unknown end", || fixture.shows("Outcome unknown"));
    fixture.unset("crash");
    assert!(fixture.stored("desktop").contains("config.git"));
    fixture.shares(json!({"here": follows("prompt"), "far": bare()}));
    fixture.click("Refresh");
    let connect = format!("Connect {FAR} to the shared settings…");
    fixture.wait("the next host", || fixture.is_open(&connect));
    fixture.checked();
    // The draft is used up, and the next host gets the address with the name of the user.
    assert!(!fixture.stored("desktop").contains("config.git"));
    fixture.click(&connect);
    fixture.wait("the dialog", || fixture.shows("off now, prompt afterwards"));
    assert_eq!(line().text(), ADDRESS);
}

/// The server refused the first change: both pages say the same of that host, and nothing leads to it.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_copy_without_a_repository_is_described_once_and_not_offered_again() {
    let broken = || {
        let git = json!({"available": false, "upstream": "not configured", "remote": ""});
        with(has(json!({"default": "off"})), json!({"git": git}))
    };
    let fixture = Fixture::sharing(json!({"here": broken(), "far": broken()}), &[FAR]);
    let what = "The copy of the shared settings on this host has no connection to a repository";
    let way = "No operation of Subyard repairs it";
    for host in ["This computer", FAR] {
        fixture.says(&format!("{host}: {what}."));
    }
    fixture.says("No other host is left that could start the list.");
    assert!(!fixture.is_open(SET_UP));
    fixture.fits_folded("no host can start");
    fixture.pictures("no-host", &[1080], || {});

    // Another host can start, and the dialog says so if that ends.
    let bare = apart(json!({"default": "off"}));
    fixture.shares(json!({"here": broken(), "far": bare}));
    fixture.click("Refresh");
    fixture.wait("the other host", || fixture.is_open(SET_UP));
    fixture.says("Another host can start the list.");
    fixture.pictures("first-broken", &[1080], || {});
    fixture.shares(json!({"here": broken(), "far": broken()}));
    fixture.click(SET_UP);
    fixture.wait("the reason", || {
        fixture.shows("No host can start the list now.") && fixture.is_open("Try again")
    });
    assert!(!fixture.is_open("Review plan"));
    fixture.pictures("start-nobody", &[1080], || {});
    fixture.leave();

    // The page of the host itself.
    fixture.select(0);
    fixture.wait("this computer", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    fixture.stack().set_visible_child_name("Repository");
    fixture.wait("the same words", || {
        fixture.shows(what) && fixture.shows(way)
    });
    assert!(!fixture.is_open("Connect a repository…"));
    fixture.pictures("broken-repository", &[1080], || {});
}
