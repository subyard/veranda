use super::*;
use crate::model::tests::fleet;
use crate::model::Model;
use veranda_lib::connections::ConnectionSummary;

const SERVER: &str = "dev@server.example";

/// A server that was read, or was not, and then failed.
fn failed(error: NativeError, seen: bool) -> Model {
    let mut model = Model::new(vec![ConnectionSummary {
        id: "s".into(),
        host_id: "host".into(),
        destination: SERVER.into(),
        name: None,
        auth_label: String::new(),
    }]);
    model.update(&None, Ok(fleet(None)));
    model.initialize(None);
    let connection = Some("s".to_owned());
    model.select(connection.clone(), None);
    if seen {
        model.update(&connection, Ok(fleet(connection.clone())));
    }
    model.update(&connection, Err(error));
    model
}
fn code(code: &str) -> NativeError {
    NativeError::new(code, "The fixed text.")
}

#[test]
fn a_failed_host_has_a_page_and_an_open_yard_stays_as_it_was_seen() {
    let model = failed(code("ssh_timeout"), true);
    let shown = page(model.host(), false).unwrap();
    assert_eq!(shown.title, format!("Can’t reach {SERVER}"));
    assert_eq!((shown.icon, shown.seen), (Icon::Offline, true));
    assert_eq!(shown.presses, [Press::Again]);
    assert_eq!(page(model.host(), true), None);
    let banner = banner(model.host()).unwrap();
    assert_eq!(
        banner,
        format!("Can’t reach {SERVER}. This is what was last seen.")
    );
    // Without an earlier read there is nothing to stay.
    let model = failed(code("ssh_timeout"), false);
    assert!(!page(model.host(), true).unwrap().seen);
}

#[test]
fn a_changed_key_shows_nothing_of_the_host_and_offers_its_review() {
    let model = failed(code("ssh_host_key_changed"), true);
    let shown = page(model.host(), true).unwrap();
    assert!(!shown.seen && shown.text.contains("nothing was sent to the server"));
    assert_eq!(shown.presses, [Press::ReviewKey, Press::Remove]);
    // The key is the confirmed one, so there is none to review.
    let model = failed(code("host_identity_changed"), true);
    let shown = page(model.host(), true).unwrap();
    assert_eq!(shown.presses, [Press::Remove, Press::Again]);
}

#[test]
fn what_is_not_known_keeps_the_text_of_the_client_and_its_code_for_support() {
    let model = failed(code("later_code"), true);
    assert_eq!(page(model.host(), false).unwrap().text, "The fixed text.");
    for advanced in [false, true] {
        let facts = support(model.host(), Some("today".into()), advanced);
        let labels: Vec<_> = facts.iter().map(|(label, _)| &**label).collect();
        assert_eq!(
            labels,
            [
                "Address",
                "Error code",
                "Last answered",
                "Subyard",
                "Veranda"
            ]
        );
        assert_eq!(facts[1].1 == "later_code", advanced);
        assert!(advanced || facts[1].1.contains("Show advanced details"));
    }
}

#[test]
fn yards_whose_settings_do_not_load_are_named_with_reasons_of_veranda() {
    let yard = |name: &str, incomplete, refusals: serde_json::Value| {
        let yard = serde_json::json!({"yard": name, "valid": false, "incomplete": incomplete,
            "refusals": refusals});
        serde_json::from_value::<YardValidation>(yard).unwrap()
    };
    let refusal = |code: &str, names: &[&str]| serde_json::json!({"code": code, "text": "said by the host", "next": "run a command", "names": names});
    let mut error = code("owner_inventory_failed");
    let plain = failed(error.clone(), false);
    let shown = page(plain.host(), false).unwrap();
    assert_eq!(
        shown.title,
        format!("The yards on {SERVER} could not be read")
    );

    let yards = vec![
        yard("lab", true, serde_json::json!([])),
        yard(
            "work",
            false,
            serde_json::json!([
                refusal("source-invalid", &["SSH_PORT"]),
                refusal("source-invalid", &[]),
                refusal("later-code", &["A", "B"]),
                refusal("block-storage-requires-size", &[]),
            ]),
        ),
    ];
    error.unloaded = Some(Box::new(veranda_lib::validation::Unloaded(yards)));
    let model = failed(error, false);
    let shown = page(model.host(), false).unwrap();
    assert_eq!(
        shown.title,
        "The settings of yards lab and work do not load"
    );
    assert_eq!(shown.icon, Icon::Error);
    assert_eq!(
        shown.reasons[0].1,
        "Subyard on the host can tell the full reason."
    );
    assert_eq!(
        shown.reasons[1].1,
        "The value of “Host port for SSH connections to the yard” is not valid. A file with its settings has an error. A (Subyard says: “A”) and B (Subyard says: “B”) do not fit the other settings. Its block storage has no size."
    );
    assert!(!format!("{shown:?}").contains("run a command"));
    for (advanced, text) in [
        (false, "Subyard says: “said by the host”\n"),
        (true, "said by the host\n"),
    ] {
        let facts = support(model.host(), None, advanced);
        let work = facts.iter().find(|(label, _)| label == "Settings of work");
        assert!(work.unwrap().1.starts_with(text), "{work:?}");
        assert!(!format!("{facts:?}").contains("run a command"));
    }
}

#[test]
fn a_yard_that_is_gone_is_said_without_a_guess() {
    let shown = gone(names::LOCAL, "lab", false);
    assert_eq!(shown.title, "Yard “lab” is no longer here");
    assert!(shown
        .text
        .starts_with("This computer no longer has that yard. Veranda created"));
    let shown = gone(SERVER, "lab", true);
    assert!(shown.text.contains("Another one has its name now."));
}
