//! What a host shows after it reported that an operation is done. Each sentence about a result
//! comes from here, never from that report alone.
use crate::state::StateKey;
use crate::status::{yard_state, YardState};
use veranda_lib::client::{Part, Verified};
use veranda_lib::local_fleet::{LocalProject, YardKey};
use veranda_lib::release::{Release, ReleaseId, ReleaseState};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// It shows what the operation was for.
    Confirmed,
    /// It tells nothing about that.
    Silent,
    /// It shows something else.
    Denied,
    /// It could not be read.
    Unread,
    /// This version of Subyard is active now, as it was planned.
    Updated(String),
    /// The version stayed, as it was planned: Subyard only put this one in order.
    Repaired(String),
    /// The plan had nothing to do.
    Current(String),
}

/// What is known about the Subyard of the host before it was updated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// The version that was active when the plan was asked for.
    pub before: Option<String>,
    /// The release that the plan makes active.
    pub release: Option<ReleaseId>,
    /// All steps of the plan are skipped.
    pub nothing: bool,
}

/// The operation, and the objects that it was asked for: a name can pass to another one.
pub struct Asked<'a> {
    pub command: &'a str,
    pub arguments: &'a [String],
    pub key: &'a StateKey,
    pub project: Option<&'a LocalProject>,
    pub target: &'a Target,
}

/// What the host shows about the operation. `now` was read for that after its end.
pub fn find(asked: &Asked, now: &Verified) -> Finding {
    let owner = &now.fleet.owner;
    if owner.id != asked.key.host {
        return Finding::Unread;
    }
    let yard = asked.key.yard.as_ref().and_then(|key| {
        owner.yards.iter().find(|yard| match key {
            // A yard gets its ID when it is created.
            YardKey::Name(name) if asked.command == "init" => yard.name == *name,
            key => yard.key() == *key,
        })
    });
    let state = yard.map(|yard| yard_state(yard, None));
    let shows = |yes: bool| {
        if yes {
            Finding::Confirmed
        } else {
            Finding::Denied
        }
    };
    let version = now.fleet.subyard.version();
    match (asked.command, asked.arguments, state) {
        ("teardown", _, state) => shows(state.is_none_or(|state| state == YardState::NotCreated)),
        ("update", ..) => updated(asked.target, version),
        ("migrate", ..) => finished(asked.target, version, now.release.as_ref()),
        // Only a removal ends a yard.
        ("start" | "stop" | "init" | "clone" | "remove", _, None) => Finding::Denied,
        ("start" | "stop", _, Some(YardState::Unknown(_))) => Finding::Silent,
        ("start", _, Some(state)) => {
            shows(matches!(state, YardState::Running | YardState::Waiting))
        }
        ("stop", _, Some(state)) => shows(state == YardState::Stopped),
        // Creation can be confirmed by identity. The applied settings remain unknown.
        ("init", _, Some(YardState::NotCreated)) => Finding::Denied,
        ("init", [flag, _], Some(YardState::Running | YardState::Waiting | YardState::Stopped))
            if flag == "--profile"
                && matches!(asked.key.yard, Some(YardKey::Name(_)))
                && yard.is_some_and(|yard| yard.id.is_some()) =>
        {
            Finding::Confirmed
        }
        ("clone", [_, name], _) => {
            shows(yard.is_some_and(|yard| yard.projects.iter().any(|has| has.name == *name)))
        }
        ("remove", ..) => match (yard, asked.project) {
            (Some(yard), Some(project)) => {
                let listed = |same: &dyn Fn(&LocalProject) -> bool| yard.projects.iter().any(same);
                if listed(&|has| has.id == project.id) {
                    Finding::Denied
                } else if listed(&|has| has.name.eq_ignore_ascii_case(&project.name)) {
                    // Another one took the name, so the host may have removed something else.
                    Finding::Silent
                } else {
                    Finding::Confirmed
                }
            }
            _ => Finding::Silent,
        },
        _ => Finding::Silent,
    }
}

/// Only the planned version says that it was updated, and only a plan for the version that was
/// there already says that it was repaired.
fn updated(target: &Target, version: &str) -> Finding {
    let stayed = target.before.as_deref() == Some(version);
    let planned = target.release.as_ref().map(ReleaseId::version);
    match planned {
        _ if stayed && target.nothing => Finding::Current(version.into()),
        Some(planned) if planned == version && stayed => Finding::Repaired(version.into()),
        Some(planned) if planned == version && target.before.is_some() => {
            Finding::Updated(version.into())
        }
        Some(_) if stayed => Finding::Denied,
        _ => Finding::Silent,
    }
}

fn finished(target: &Target, version: &str, release: Option<&Part<Release>>) -> Finding {
    let planned = target.release.as_ref().map(ReleaseId::version);
    match release {
        Some(Part::Failed(_)) => Finding::Unread,
        Some(Part::Read(release)) => match release.state() {
            ReleaseState::Unfinished | ReleaseState::NeedsCare => Finding::Denied,
            ReleaseState::Ready if planned == Some(version) => Finding::Confirmed,
            ReleaseState::Ready | ReleaseState::Unknown => Finding::Silent,
        },
        Some(Part::Unavailable(_)) | None => Finding::Silent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::fleet;
    use serde_json::json;
    use veranda_lib::functions::Subyard;
    use veranda_lib::local_fleet::{LocalFleetSnapshot, NativeError};
    use veranda_lib::protocol::ProjectMode;

    fn project(id: &str, name: &str) -> LocalProject {
        LocalProject {
            id: id.into(),
            name: name.into(),
            mode: Some(ProjectMode::Copied),
        }
    }
    fn read_as(status: &str) -> Option<Part<Release>> {
        let release = serde_json::from_value(json!({ "status": status })).unwrap();
        Some(Part::Read(release))
    }
    /// For the first yard, which has an ID, and its project `shop`.
    fn look(
        (command, arguments): (&str, &[&str]),
        target: &Target,
        release: Option<Part<Release>>,
        change: impl FnOnce(&mut LocalFleetSnapshot),
    ) -> Finding {
        let mut fleet = fleet(None);
        fleet.owner.yards[0].id = Some("yard-1".into());
        fleet.owner.yards[0].projects = vec![project("p-1", "shop")];
        let key = StateKey {
            connection: None,
            host: fleet.owner.id.clone(),
            yard: Some(fleet.owner.yards[0].key()),
        };
        change(&mut fleet);
        let arguments: Vec<String> = arguments.iter().map(|word| (*word).into()).collect();
        let asked = Asked {
            command,
            arguments: &arguments,
            key: &key,
            project: Some(&project("p-1", "shop")),
            target,
        };
        find(&asked, &Verified { fleet, release })
    }
    fn target(before: &str, release: &str) -> Target {
        let step = format!("activate and verify release {release}-0123456789ab");
        Target {
            before: Some(before.into()),
            release: Some(ReleaseId::activated(&step).unwrap()),
            nothing: false,
        }
    }

    #[test]
    fn the_state_of_a_yard_confirms_or_denies_what_was_done_with_it() {
        let state = |command: (&str, &[&str]), state: &str| {
            look(command, &Target::default(), None, |read| {
                read.owner.yards[0].state = state.into();
            })
        };
        for (command, now, finding) in [
            ("start", "RUNNING", Finding::Confirmed),
            ("start", "STOPPED", Finding::Denied),
            ("start", "FROZEN", Finding::Silent),
            ("stop", "STOPPED", Finding::Confirmed),
            ("stop", "RUNNING", Finding::Denied),
            ("init", "NOT_CREATED", Finding::Denied),
            ("init", "RUNNING", Finding::Silent),
            ("teardown", "NOT_CREATED", Finding::Confirmed),
            ("teardown", "STOPPED", Finding::Denied),
            ("cleanup", "RUNNING", Finding::Silent),
        ] {
            assert_eq!(state((command, &[]), now), finding, "{command} {now}");
        }
        let add = ("clone", &["https://example.org/a.git", "a"][..]);
        assert_eq!(state(add, "RUNNING"), Finding::Denied);
        let add = ("clone", &["https://example.org/a.git", "shop"][..]);
        assert_eq!(state(add, "RUNNING"), Finding::Confirmed);
        // The name was left to Subyard.
        assert_eq!(state(("clone", &add.1[..1]), "RUNNING"), Finding::Silent);
    }

    #[test]
    fn another_object_with_the_same_name_says_nothing_about_this_one() {
        let none = Target::default();
        let commands: [(&str, &[&str], Finding); 6] = [
            ("start", &[], Finding::Denied),
            ("stop", &[], Finding::Denied),
            ("init", &[], Finding::Denied),
            (
                "clone",
                &["https://example.org/a.git", "shop"],
                Finding::Denied,
            ),
            ("remove", &["shop"], Finding::Denied),
            ("teardown", &[], Finding::Confirmed),
        ];
        for (command, arguments, finding) in commands {
            for state in ["RUNNING", "STOPPED"] {
                // The yard was renamed or is gone, and another one has its name.
                let found = look((command, arguments), &none, None, |read| {
                    read.owner.yards[0].id = Some("yard-2".into());
                    read.owner.yards[0].state = state.into();
                });
                assert_eq!(found, finding, "{command} {state}");
            }
            let other = look((command, arguments), &none, None, |read| {
                read.owner.id = "another-host".into();
            });
            assert_eq!(other, Finding::Unread, "{command}");
        }
        let removed = |listed: Vec<LocalProject>| {
            look(("remove", &["shop"]), &none, None, |read| {
                read.owner.yards[0].projects = listed;
            })
        };
        assert_eq!(removed(vec![]), Finding::Confirmed);
        assert_eq!(removed(vec![project("p-2", "other")]), Finding::Confirmed);
        for name in ["shop", "Shop"] {
            assert_eq!(removed(vec![project("p-2", name)]), Finding::Silent);
        }
        assert_eq!(removed(vec![project("p-1", "store")]), Finding::Denied);
    }

    #[test]
    fn a_new_yard_is_known_by_its_name_until_it_has_an_id() {
        let mut fleet = fleet(None);
        fleet.owner.yards[0].id = Some("yard-9".into());
        fleet.owner.yards[0].state = "NOT_CREATED".into();
        let key = StateKey {
            connection: None,
            host: fleet.owner.id.clone(),
            yard: Some(YardKey::Name(fleet.owner.yards[0].name.clone())),
        };
        let asked = |command| Asked {
            command,
            arguments: &[],
            key: &key,
            project: None,
            target: &Target {
                before: None,
                release: None,
                nothing: false,
            },
        };
        let mut now = Verified {
            fleet,
            release: None,
        };
        assert_eq!(find(&asked("init"), &now), Finding::Denied);
        now.fleet.owner.yards[0].state = "RUNNING".into();
        assert_eq!(find(&asked("init"), &now), Finding::Silent);
        assert_eq!(find(&asked("start"), &now), Finding::Denied);
        let create = Asked {
            arguments: &["--profile".into(), "small".into()],
            ..asked("init")
        };
        assert_eq!(find(&create, &now), Finding::Confirmed);
        now.fleet.owner.yards[0].id = None;
        assert_eq!(find(&create, &now), Finding::Silent);
        now.fleet.owner.id = "different".into();
        assert_eq!(find(&create, &now), Finding::Unread);
    }

    #[test]
    fn an_update_is_claimed_only_with_the_version_that_was_planned() {
        let after = |target: &Target, version: &str| {
            look(("update", &[]), target, None, |read| {
                read.subyard = Subyard::new(version, 7, vec![]);
            })
        };
        let (old, new) = ("0.44.0", "0.45.0");
        assert_eq!(after(&target(old, new), new), Finding::Updated(new.into()));
        assert_eq!(after(&target(old, old), old), Finding::Repaired(old.into()));
        // The version stayed, although another one was planned.
        assert_eq!(after(&target(old, new), old), Finding::Denied);
        // A third version, and a plan whose target nobody knows.
        for planned in [new, old] {
            assert_eq!(after(&target(old, planned), "0.46.0"), Finding::Silent);
        }
        let mut unnamed = target(old, new);
        unnamed.release = None;
        for version in [old, new] {
            assert_eq!(after(&unnamed, version), Finding::Silent);
        }
        let mut nothing = target(new, new);
        nothing.nothing = true;
        assert_eq!(after(&nothing, new), Finding::Current(new.into()));
        assert_eq!(after(&nothing, "0.46.0"), Finding::Silent);
    }

    #[test]
    fn an_update_is_finished_only_if_its_version_is_ready() {
        let after = |target: &Target, version: &str, release| {
            look(("migrate", &[]), target, release, |read| {
                read.subyard = Subyard::new(version, 7, vec![]);
            })
        };
        let planned = target("0.44.0", "0.45.0");
        for (status, finding) in [
            ("ready", Finding::Confirmed),
            ("recovering", Finding::Denied),
            ("operator-action-required", Finding::Denied),
            ("later", Finding::Silent),
        ] {
            assert_eq!(after(&planned, "0.45.0", read_as(status)), finding);
        }
        assert_eq!(after(&planned, "0.44.0", read_as("ready")), Finding::Silent);
        let unnamed = Target::default();
        assert_eq!(after(&unnamed, "0.45.0", read_as("ready")), Finding::Silent);
        assert_eq!(after(&planned, "0.45.0", None), Finding::Silent);
        let failed = Part::Failed(NativeError::new("rpc_timeout", "Late."));
        assert_eq!(after(&planned, "0.45.0", Some(failed)), Finding::Unread);
    }
}
