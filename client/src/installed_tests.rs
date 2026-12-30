//! Fake programs in a directory of the test; nothing of this computer is looked at.
use super::*;
use std::os::unix::fs::PermissionsExt;
use Presence::{Installed as Present, NotFound, Unknown};

struct Computer(PathBuf);
impl Computer {
    fn new() -> Self {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let id = u128::from_ne_bytes(random);
        let root = std::env::temp_dir().join(format!("veranda-installed-{id:032x}"));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
    /// Every program leaves a mark when it runs.
    fn program(&self, place: &str, script: &str) -> PathBuf {
        let file = self.0.join(place);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mark = self.0.join("ran").display().to_string();
        let script = format!("#!/bin/sh\necho \"$0 $*\" >> '{mark}'\n{script}\n");
        std::fs::write(&file, script).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        file
    }
    fn ran(&self) -> String {
        std::fs::read_to_string(self.0.join("ran")).unwrap_or_default()
    }
    fn places(&self, system: System) -> Places {
        Places {
            system,
            root: self.0.join("system"),
            home: Some(self.0.join("home")),
            path: vec!["relative".into(), self.0.join("bin")],
            executable,
            limit: LOOK_LIMIT,
        }
    }
    fn detect(&self, system: System) -> Installed {
        self.places(system).detect()
    }
}
impl Drop for Computer {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn only_on_linux_an_app_counts_as_not_found() {
    let computer = Computer::new();
    let nothing = Installed {
        herdr: NotFound,
        hc: NotFound,
        orca: NotFound,
        vscode: NotFound,
        remote_ssh: Unknown,
    };
    assert_eq!(computer.detect(System::Linux), nothing);
    assert_eq!(computer.detect(System::MacOs), Installed::default());
    assert_eq!(computer.detect(System::Other), Installed::default());
    // Without the places to look at, nothing found says nothing.
    let mut places = computer.places(System::Linux);
    places.path.clear();
    assert_eq!(places.detect(), Installed::default());
    let mut places = computer.places(System::Linux);
    places.home = None;
    assert_eq!(places.detect(), Installed::default());
}

#[test]
fn herdr_and_orca_are_found_without_running_them() {
    for (herdr, orca) in [
        (
            "home/.local/bin/herdr-app",
            "system/opt/Orca/resources/bin/orca-ide",
        ),
        ("bin/herdr-app", "bin/orca-ide"),
    ] {
        let computer = Computer::new();
        computer.program(herdr, "");
        computer.program(orca, "");
        for system in [System::Linux, System::MacOs] {
            let installed = computer.detect(system);
            assert_eq!((installed.herdr, installed.orca), (Present, Present));
        }
        let other = computer.detect(System::Other);
        assert_eq!((other.herdr, other.orca), (Unknown, Unknown));
        assert_eq!(computer.ran(), "");
    }
}

#[test]
fn the_command_of_herdr_is_no_proof_of_its_app() {
    // The Core alone puts it there as a link to itself.
    let computer = Computer::new();
    computer.program("home/.local/bin/herdr-core", "");
    std::os::unix::fs::symlink("herdr-core", computer.0.join("home/.local/bin/hc")).unwrap();
    let installed = computer.detect(System::Linux);
    assert_eq!((installed.herdr, installed.hc), (NotFound, Present));
    let installed = computer.detect(System::MacOs);
    assert_eq!((installed.herdr, installed.hc), (Unknown, Present));
    assert_eq!(computer.ran(), "");
}

#[test]
fn a_place_that_does_not_answer_takes_no_longer_than_the_limit_and_hides_no_other() {
    fn gone(file: &Path) -> bool {
        while file.components().any(|part| part.as_os_str() == "gone") {
            thread::park();
        }
        executable(file)
    }
    let computer = Computer::new();
    computer.program("bin/orca-ide", "");
    let mut places = computer.places(System::Linux);
    places.path.insert(0, computer.0.join("gone"));
    places.executable = gone;
    places.limit = Duration::from_millis(300);
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(places.detect()));
    let installed = receiver
        .recv_timeout(Duration::from_secs(20))
        .expect("detection ends");
    assert_eq!(installed.orca, Present);
    // It can be in the place that did not answer.
    assert_eq!((installed.herdr, installed.vscode), (Unknown, Unknown));
}

#[test]
fn a_file_that_cannot_run_is_no_app() {
    let computer = Computer::new();
    let file = computer.program("bin/herdr-app", "");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::create_dir_all(computer.0.join("bin/orca-ide")).unwrap();
    std::os::unix::fs::symlink("nowhere", computer.0.join("bin/code")).unwrap();
    let installed = computer.detect(System::Linux);
    assert_eq!(
        (installed.herdr, installed.orca, installed.vscode),
        (NotFound, NotFound, NotFound)
    );
}

#[test]
fn the_extension_is_present_only_if_vs_code_lists_it() {
    for (script, extension) in [
        ("echo other.one; echo MS-vscode-remote.remote-ssh", Present),
        ("echo ms-vscode-remote.remote-ssh-edit", NotFound),
        ("", NotFound),
        ("echo ms-vscode-remote.remote-ssh; exit 1", Unknown),
        ("head -c 70000 /dev/zero", Unknown),
    ] {
        let computer = Computer::new();
        let code = computer.program("bin/code", script);
        let installed = computer.detect(System::Linux);
        assert_eq!(installed.vscode, Present, "{script}");
        assert_eq!(installed.remote_ssh, extension, "{script}");
        assert_eq!(
            computer.ran(),
            format!("{} --list-extensions\n", code.display())
        );
    }
}

#[test]
fn apps_on_macos_are_found_in_their_bundles() {
    for place in ["system", "home"] {
        let computer = Computer::new();
        let list = "echo ms-vscode-remote.remote-ssh";
        computer.program(&format!("{place}/{CODE_ON_MACOS}"), list);
        computer.program(&format!("{place}/{HERDR_ON_MACOS}"), "");
        let installed = computer.detect(System::MacOs);
        assert_eq!((installed.vscode, installed.remote_ssh), (Present, Present));
        assert_eq!(installed.herdr, Present);
        let linux = computer.detect(System::Linux);
        assert_eq!((linux.vscode, linux.herdr), (NotFound, NotFound));
    }
}
