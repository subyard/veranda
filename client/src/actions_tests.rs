use super::*;
use crate::repair::tests::{fixture, yard};

fn remove(name: &str) -> Action {
    Action(Form::RemoveProject(name.into()))
}
fn https(path: &str) -> Action {
    Action::add_project(path, "").unwrap()
}

#[test]
fn every_request_is_the_one_of_the_contract() {
    let clone = Action::add_project("https://example.invalid/sample.git", "sample").unwrap();
    let tool = |on| Action::turn_tool("codex", on).unwrap();
    let yard = Some("default");
    for (name, action, target) in [
        ("clone", clone, yard),
        ("remove", remove("Demo"), yard),
        ("integration-enable", tool(true), yard),
        ("integration-disable", tool(false), yard),
        ("update", Action::UPDATE_SUBYARD, None),
        ("migrate", Action::FINISH_MIGRATION, None),
        ("cleanup", Action::CLEAN_UP, yard),
        ("teardown", Action::remove_yard(Extent::Yard), yard),
    ] {
        let golden = fixture(&format!("request-plan-{name}"));
        let request = action.request("default");
        assert_eq!(golden["params"]["command"], request.command(), "{name}");
        let arguments = serde_json::json!(request.arguments());
        assert_eq!(golden["params"]["arguments"], arguments, "{name}");
        assert_eq!(request.yard(), target, "{name}");
    }
}

/// A login is looked for only where the form of the address has one.
#[test]
fn every_address_is_read_by_its_form() {
    let (invalid, password) = (InputError::AddressInvalid, InputError::AddressHasPassword);
    // The login forms of GitHub on port 443, GitLab, Azure DevOps and SourceHut have example hosts.
    for (address, name) in [
        // With `://`: the path is never examined.
        ("https://example.org/team/project.git", "project"),
        ("http://example.org:8080/project", "project"),
        ("git://example.org/project.git", "project"),
        ("https://github.com/team/project.git", "project"),
        ("https://gitlab.com/group/part/deep/project.git", "project"),
        ("https://dev.azure.com/org/a%20b/_git/project", "project"),
        ("https://git.sr.ht/~someone/project", "project"),
        ("https://git.example.org:8443/team/project.git", "project"),
        ("https://[2001:db8::1]/team/project.git", "project"),
        ("ssh://git@example.org:22/team/project.git", "project"),
        ("ssh://git@example.com:443/team/project.git", "project"),
        ("ssh://git@[2001:db8::1]:2222/team/project.git", "project"),
        ("https://example.org/@team/project.git", "project"),
        ("https://example.org/team/pro@ject/sample.git", "sample"),
        ("https://example.org:8443/@team/project.git", "project"),
        ("https://example.org:8443/group/p@q/project.git", "project"),
        ("ssh://git@example.org/@team/project.git", "project"),
        ("https://user:123/@example.org/project.git", "project"),
        ("https://user:12/ken@example.org/project", "project"),
        (
            "https://example.org/https://a:b@example.org/project",
            "project",
        ),
        // A login before the first `:`: the path is never examined.
        ("git@example.org:team/project.git", "project"),
        ("git@github.com:team/project.git", "project"),
        ("git@example.com:group/part/deep/project.git", "project"),
        ("git@example.com:v3/org/a%20b/project", "project"),
        ("git@example.com:~someone/project", "project"),
        ("git@example.org:@team/project.git", "project"),
        ("git@example.org:group/@team/project.git", "project"),
        ("git@example.org:team/pro@ject/sample.git", "sample"),
        ("git@example.org:repo@branch/p.git", "p"),
        ("git@example.org:x:token@example.org/project.git", "project"),
        ("user@corp:token@example.org/project.git", "project"),
        // Only a host before it: `@` is allowed after the first part.
        ("example.org:project", "project"),
        ("example.org:group/@team/project.git", "project"),
        ("user:dummy/@example.org/project.git", "project"),
        ("user:to/ken@example.org/project", "project"),
    ] {
        let parsed = GitAddress::parse(address);
        let parsed = parsed.unwrap_or_else(|error| panic!("{address}: {error:?}"));
        assert_eq!(parsed.as_str(), address);
        assert_eq!(parsed.suggested_name().unwrap().as_str(), name, "{address}");
    }
    for (address, refused) in [
        // A login in the authority.
        ("https://user:token@example.org/project.git", password),
        ("HTTPS://user:token@example.org/project.git", password),
        ("https://token@example.org/project.git", password),
        ("https://git@example.org@token/project.git", password),
        ("ssh://git:word@example.org/project.git", password),
        // Only a host before the first `:` and `@` in the first part.
        ("user:token@example.org/project.git", password),
        ("user:token@example.org:project.git", password),
        ("alex:dummy@example.org/repo.git", password),
        ("example.org:@team/project.git", password),
        // A scheme without `//`, and names of transports.
        ("https:/user:token@example.org/project.git", invalid),
        ("https:/alex:dummy@example.org/repo.git", invalid),
        ("https:user:token@example.org/project.git", invalid),
        ("https:/example.org/project", invalid),
        ("ssh:git:token@example.org/project.git", invalid),
        ("ssh:project", invalid),
        ("ext:project", invalid),
        ("file:/srv/project", invalid),
        ("FILE:/srv/project", invalid),
        // No host, or a wrong one.
        ("https:///user:token@example.org/project.git", invalid),
        ("https://user:to/ken@example.org/project", invalid),
        ("ssh://git%3Atoken@example.org/project", invalid),
        ("https:///project", invalid),
        ("https://example.org:0/project", invalid),
        ("ssh://-oProxyCommand=x/project", invalid),
        ("ssh://-G/project", invalid),
        ("git@-G:project", invalid),
        ("-oProxyCommand=x@example.org:project", invalid),
        ("-u:project", invalid),
        ("--upload-pack=x", invalid),
        ("C:\\project", invalid),
        ("C:/project", invalid),
        // No address of a repository on a server.
        ("/srv/project", invalid),
        ("../project", invalid),
        ("project", invalid),
        ("file:///srv/project", invalid),
        ("ftp://example.org/project", invalid),
        ("ext::sh -c touch% x", invalid),
        ("ext::sh", invalid),
        ("https://example.org", invalid),
        ("https://example.org/", invalid),
        ("https://example.org/project?x=1", invalid),
        (
            "https://example.org?user:token@example.org/project",
            invalid,
        ),
        (
            "https://example.org#user:token@example.org/project",
            invalid,
        ),
        ("https://example.org/a b", invalid),
        ("https://example.org/a\u{202e}b", invalid),
        ("https://example.org/a\nb", invalid),
        (" ", InputError::AddressMissing),
    ] {
        assert_eq!(GitAddress::parse(address), Err(refused), "{address}");
        // The text is fixed, so it cannot repeat a password.
        assert!(!refused.text().contains("token"));
    }
    assert!(GitAddress::parse("  https://example.org/a.git\n").is_ok());
    let long = format!("https://example.org/{}", "a".repeat(MAX_ADDRESS));
    assert_eq!(GitAddress::parse(&long), Err(invalid));
}

#[test]
fn a_project_name_is_checked_or_comes_from_the_address() {
    // As both supported releases do it.
    assert_eq!(MAX_PROJECT, 50);
    for good in ["Demo", ".dots", "_a", "a.b-c", &"a".repeat(MAX_PROJECT)] {
        assert!(ProjectName::parse(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        ".",
        "..",
        "-a",
        "a b",
        "a/b",
        "é",
        &"a".repeat(MAX_PROJECT + 1),
    ] {
        assert_eq!(
            ProjectName::parse(bad),
            Err(InputError::NameInvalid),
            "{bad}"
        );
    }
    let arguments = |action: Action| action.request("default").into_parts().2;
    let address = "https://example.org/team/sample.git";
    assert_eq!(arguments(https(address)), [address, "sample"]);
    assert_eq!(
        arguments(https("git@example.org:sample.git")),
        ["git@example.org:sample.git", "sample"]
    );
    assert_eq!(
        Action::add_project("https://example.org/team/a%20b.git", ""),
        Err(InputError::NameNeeded)
    );
    assert!(Action::add_project("https://example.org/team/a%20b.git", "ab").is_ok());
    assert_eq!(
        Action::add_project(address, "a b"),
        Err(InputError::NameInvalid)
    );
}

#[test]
fn a_taken_name_gets_the_first_free_number() {
    let project = |name: &str| LocalProject {
        id: name.into(),
        name: name.into(),
        mode: None,
    };
    let name = |name: &str| ProjectName::parse(name).unwrap();
    let has = ["Demo", "demo-2", "demo-4"].map(project);
    assert!(name("demo").taken(&has) && !name("demo-3").taken(&has));
    assert_eq!(name("demo").free(&has).as_str(), "demo-3");
    assert_eq!(name("other").free(&has).as_str(), "other");
    let long = "a".repeat(MAX_PROJECT);
    let free = name(&long).free(&[project(&long)]);
    assert_eq!(free.as_str(), format!("{}-2", "a".repeat(MAX_PROJECT - 2)));
    assert_eq!(ProjectName::parse(free.as_str()), Ok(free));
}

#[test]
fn an_entry_that_can_hold_a_password_is_not_kept() {
    for exposed in [
        "https://user:token@example.org",
        "https://token@",
        "https://user:to/ken@example.org/project",
        "https://user:p#ss@example.org/project",
        "https://user:p ss@example.org/project",
        "https:/user:token@example.org/project",
        "user:token@example.org/project",
        "ssh://git:token@example.org",
    ] {
        assert!(GitAddress::exposes(exposed), "{exposed}");
    }
    for plain in [
        "",
        "https://example.org",
        "https://example.org:8080/@team/project",
        "git@",
        "git@example.org",
        "git@example.org:",
        "git@example.org:@team/project",
        "ssh://git@example.org:22",
        "ssh://git@example.org:22/team/project",
    ] {
        assert!(!GitAddress::exposes(plain), "{plain}");
    }
}

#[test]
fn a_project_is_removed_only_if_its_name_is_still_its_own() {
    let project = |id: &str, name: &str, mode: ProjectMode| LocalProject {
        id: id.into(),
        name: name.into(),
        mode: Some(mode),
    };
    let other = project("p-9", "other", ProjectMode::Copied);
    for (mode, changed) in [
        (ProjectMode::Bound, ProjectMode::Copied),
        (ProjectMode::Copied, ProjectMode::Bound),
    ] {
        let shop = project("p-1", "shop", mode.clone());
        let remove = |listed: &[LocalProject]| Action::remove_project(&shop, listed);
        assert!(remove(&[other.clone(), shop.clone()]).is_ok());
        for gone in [
            vec![other.clone()],
            // Another project with this name, this one with another name, and other files.
            vec![project("p-2", "shop", mode.clone())],
            vec![project("p-1", "store", mode.clone())],
            vec![project("p-1", "shop", changed)],
        ] {
            assert_eq!(remove(&gone), Err(InputError::ProjectGone), "{gone:?}");
        }
        for twin in ["shop", "Shop"] {
            let twin = project("p-2", twin, mode.clone());
            let twice = Err(InputError::ProjectTwice);
            assert_eq!(remove(&[shop.clone(), twin.clone()]), twice);
            assert_eq!(remove(&[twin, shop.clone()]), twice);
        }
    }
}

#[test]
fn an_option_is_never_sent_in_the_place_of_a_name() {
    let project = |name: &str| LocalProject {
        id: "p".into(),
        name: name.into(),
        mode: None,
    };
    let removal =
        |project: LocalProject| Action::remove_project(&project, std::slice::from_ref(&project));
    assert!(removal(project("Demo")).is_ok());
    // A name that is longer than Subyard makes one is still the one that the host has.
    assert!(removal(project(&"a".repeat(MAX_TEXT))).is_ok());
    for bad in ["", "--soft", "a\u{202e}b", "a\nb", "a\u{fffd}b"] {
        assert!(removal(project(bad)).is_err(), "{bad:?}");
    }
    assert_eq!(
        Action::turn_tool("--all", true),
        Err(InputError::ToolInvalid)
    );
}

fn used(mode: Option<ProjectMode>) -> LocalYard {
    let mut yard = yard("default");
    yard.state = "running".into();
    yard.projects = (1..=9)
        .map(|number| LocalProject {
            id: format!("p{number}"),
            name: format!("Demo{number}"),
            mode: mode.clone(),
        })
        .collect();
    yard
}
fn notes_of(action: &Action) -> Notes {
    let yard = used(None);
    action.notes(Place::Server("harbor"), "default", Some(&yard), false)
}

const UNSAVED_WORK: &str = "Files that are not committed and commits that were not pushed";

/// The plans name neither the projects nor the work that is lost.
#[test]
fn removing_a_yard_says_what_is_lost() {
    for (extent, arguments, own) in [
        (Extent::Yard, &[][..], "with everything in it"),
        (
            Extent::KeepData,
            &["--keep-data"],
            "Its data volume stays on harbor",
        ),
        (
            Extent::Subyard,
            &["--full"],
            "saved credentials and secrets, agent sessions, logs and backups",
        ),
    ] {
        let action = Action::remove_yard(extent);
        assert_eq!(action.request("default").arguments(), arguments);
        assert!(action.loses());
        let losses = notes_of(&action).losses.join("\n");
        assert!(losses.contains(own), "{losses}");
        // The volume has the files of the projects, so nothing says that they are lost.
        let keeps = extent == Extent::KeepData;
        assert_eq!(losses.contains(UNSAVED_WORK), !keeps);
        assert_eq!(losses.contains("lost"), !keeps, "{losses}");
        assert_eq!(losses.contains(KEPT), keeps);
        assert!(losses.contains("Everything that runs in the yard ends."));
        for number in 1..=9 {
            assert!(losses.contains(&format!("Demo{number}")), "{losses}");
        }
        let whole = losses.contains("Also removes Subyard");
        assert_eq!(whole, extent == Extent::Subyard);
    }

    let mut empty = yard("default");
    empty.state = "Stopped".into();
    let action = Action::remove_yard(Extent::Yard);
    let shown = action.notes(Place::Here, "default", Some(&empty), false);
    let losses = shown.losses.join("\n");
    assert!(losses.contains("The yard has no projects."));
    assert!(!losses.contains("runs in the yard"));
    // Nothing says that something stays if no project is a folder used in place.
    assert!(shown.effects.is_empty());
    let mut yard = used(Some(ProjectMode::Bound));
    yard.projects[0].mode = Some(ProjectMode::Cloned);
    yard.projects.truncate(3);
    let shown = action.notes(Place::Here, "default", Some(&yard), false);
    assert_eq!(
        shown.effects,
        ["The folders of this computer that these projects use in place stay: Demo2, Demo3."]
    );
}

#[test]
fn rebuilding_a_yard_says_what_is_not_put_back_and_cleaning_it_up_loses_nothing() {
    let request = Action::REBUILD_YARD.request("default");
    assert_eq!(
        (request.command(), request.arguments()),
        ("cleanup", &["--hard".to_owned()][..])
    );
    assert!(Action::REBUILD_YARD.loses());
    let losses = notes_of(&Action::REBUILD_YARD).losses.join("\n");
    assert!(losses.contains("Only the registered projects are put back"));
    assert!(losses.contains("Demo9"));
    assert!(losses.contains("programs that you installed, sign-ins"));
    let shown = notes_of(&Action::CLEAN_UP);
    assert!(!Action::CLEAN_UP.loses() && shown.losses.is_empty());
    assert!(!shown.effects.join(" ").contains("stay"));
    assert!(Action::CLEAN_UP.deletes(None, false));
}

#[test]
fn the_files_of_a_project_stay_only_if_it_is_a_folder_used_in_place() {
    let action = remove("Demo1");
    let judged = |yard: Option<&LocalYard>, last| {
        let notes = action.notes(Place::Here, "default", yard, last);
        let lost = !notes.losses.is_empty();
        assert_eq!(lost, notes.effects.is_empty());
        assert_eq!(lost, action.deletes(yard, last));
        if lost {
            let losses = notes.losses.join("\n");
            assert!(losses.contains("Deletes the files of Demo1 in yard default"));
            assert!(losses.contains(UNSAVED_WORK));
        } else {
            let stays = "The files of the project stay in their folder on this computer.";
            assert_eq!(notes.effects, [stays]);
        }
        !lost
    };
    let bound = used(Some(ProjectMode::Bound));
    assert!(judged(Some(&bound), false));
    // The host contradicts itself.
    assert!(!judged(Some(&bound), true));
    let mut twice = bound.clone();
    twice.projects[1].name = "Demo1".into();
    assert!(judged(Some(&twice), false));
    twice.projects[1].mode = Some(ProjectMode::Cloned);
    assert!(!judged(Some(&twice), false));
    for mode in [
        None,
        Some(ProjectMode::Cloned),
        Some(ProjectMode::Copied),
        Some(ProjectMode::Unknown("later".into())),
    ] {
        assert!(!judged(Some(&used(mode)), false));
    }
    assert!(!judged(Some(&yard("default")), false));
    assert!(!judged(None, false));
    assert!(action.loses());
}

/// What the form lets the user add can be read back and removed again.
#[test]
fn every_name_of_a_new_project_can_be_read_and_removed() {
    for name in ["Demo", ".dots", "_a", "a.b-c", &"a".repeat(MAX_PROJECT)] {
        let action = Action::add_project("https://example.org/team/a.git", name).unwrap();
        let sent = action.request("default").into_parts().2.pop().unwrap();
        let listed = crate::local_fleet::listed(&sent);
        assert_eq!(listed.name, name);
        let removal = Action::remove_project(&listed, std::slice::from_ref(&listed)).unwrap();
        assert_eq!(removal.request("default").arguments(), [name]);
    }
}

#[test]
fn a_request_is_recognized_by_its_exact_spelling() {
    let known = |command: &str, arguments: &[&str]| {
        let arguments: Vec<_> = arguments.iter().map(|word| (*word).to_owned()).collect();
        Action::of_request(command, &arguments)
    };
    let project = Action::add_project("https://example.org/team/a.git", "b").unwrap();
    for action in [
        project,
        https("https://example.org/team/a.git"),
        remove("Demo"),
        Action::turn_tool("codex", false).unwrap(),
        Action::UPDATE_SUBYARD,
        Action::FINISH_MIGRATION,
        Action::CLEAN_UP,
        Action::REBUILD_YARD,
        Action::remove_yard(Extent::Yard),
        Action::remove_yard(Extent::Subyard),
        Action(Form::StartYard),
        Action(Form::App {
            id: ToolId::parse("demo").unwrap(),
            verb: AppVerb::Restart,
        }),
    ] {
        let (_, command, arguments) = action.request("default").into_parts();
        assert_eq!(Action::of_request(&command, &arguments), Some(action));
    }
    for (command, arguments) in [
        ("cleanup", &[][..]),
        ("clone", &[]),
        ("teardown", &["--force"]),
        ("remove", &["--all"]),
        ("stop", &[]),
        ("demo", &["wipe"]),
    ] {
        assert_eq!(known(command, arguments), None, "{command}");
    }
}

#[test]
fn buttons_are_plain_words() {
    let off = Action::turn_tool("later-tool", false).unwrap();
    assert_eq!(off.button(), "Turn off Later tool");
    assert_eq!(
        Action::turn_tool("claude", true).unwrap().button(),
        "Turn on Claude Code"
    );
    assert_eq!(Action::FINISH_MIGRATION.button(), "Finish update");
    assert_eq!(Action::CLEAN_UP.button(), "Clean up");
    let add = notes_of(&https("https://example.org/team/sample.git"));
    assert!(add.losses.is_empty());
    assert_eq!(
        add.effects[0],
        "Copies https://example.org/team/sample.git into yard default."
    );
}
