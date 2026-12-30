//! Which apps that open a yard are installed on this computer.
//!
//! The answer comes from the places where the programs are put, and for VS Code from its own list
//! of extensions. Nothing else of the apps is read. `hc` is never run: its queries start a stopped
//! Herdr.
use crate::sessions::{code_program, lists_remote_ssh};
use crate::ssh;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Presence {
    Installed,
    /// Not in the places where it is usually put. It can still be somewhere else.
    NotFound,
    /// Veranda has no way to be sure.
    #[default]
    Unknown,
}

/// Everything is unknown until [`Installed::detect`] looked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    /// The desktop app.
    pub herdr: Presence,
    /// The command `hc`. It also comes with the Core of Herdr alone, so it is no proof of the app.
    pub hc: Presence,
    pub orca: Presence,
    pub vscode: Presence,
    /// The extension of VS Code that opens a yard.
    pub remote_ssh: Presence,
}

/// For all places together.
const LOOK_LIMIT: Duration = Duration::from_secs(3);
/// For the list of extensions; its own limit stops the program before.
const LIST_LIMIT: Duration = Duration::from_secs(10);

impl Installed {
    /// Looks once. It can take some seconds, so it must not run on the thread of the window.
    pub fn detect() -> Self {
        let home = std::env::home_dir().filter(|home| home.is_absolute());
        let path = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect())
            .unwrap_or_default();
        let system = if cfg!(target_os = "linux") {
            System::Linux
        } else if cfg!(target_os = "macos") {
            System::MacOs
        } else {
            System::Other
        };
        Places {
            system,
            root: "/".into(),
            home,
            path,
            executable,
            limit: LOOK_LIMIT,
        }
        .detect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum System {
    Linux,
    MacOs,
    Other,
}

struct Places {
    system: System,
    /// Holds the fixed places of the system.
    root: PathBuf,
    home: Option<PathBuf>,
    path: Vec<PathBuf>,
    executable: fn(&Path) -> bool,
    limit: Duration,
}

const HERDR_ON_MACOS: &str = "Applications/Herdr.app/Contents/MacOS/Herdr";
const CODE_ON_MACOS: &str = "Applications/Visual Studio Code.app/Contents/Resources/app/bin/code";

impl Places {
    fn detect(&self) -> Installed {
        let bundle = |place| match self.system {
            System::MacOs => vec![Some(self.root.join(place)), self.home(place)],
            _ => vec![],
        };
        // Where Herdr and Orca are put on other systems was not tried.
        let known = |files| match self.system {
            System::Other => vec![],
            _ => files,
        };
        let mut herdr = bundle(HERDR_ON_MACOS);
        herdr.push(self.home(".local/bin/herdr-app"));
        let orca = self.root.join("opt/Orca/resources/bin/orca-ide");
        let [herdr, hc, orca, code] = self.find([
            known(self.files("herdr-app", herdr)),
            known(self.files("hc", vec![self.home(".local/bin/hc")])),
            known(self.files("orca-ide", vec![Some(orca)])),
            self.files(code_program(), bundle(CODE_ON_MACOS)),
        ]);
        Installed {
            herdr: self.presence(&herdr),
            hc: self.presence(&hc),
            orca: self.presence(&orca),
            vscode: self.presence(&code),
            remote_ssh: match code {
                Found::At(code) => answer(move || remote_ssh(&code))
                    .recv_timeout(LIST_LIMIT)
                    .unwrap_or_default(),
                _ => Presence::Unknown,
            },
        }
    }
    fn home(&self, place: &str) -> Option<PathBuf> {
        self.home.as_ref().map(|home| home.join(place))
    }
    /// Where a program can be, in the order of the search.
    fn files(&self, program: &str, places: Vec<Option<PathBuf>>) -> Vec<PathBuf> {
        // A relative entry means another file in each working directory.
        let path = self.path.iter().filter(|entry| entry.is_absolute());
        path.map(|entry| entry.join(program))
            .chain(places.into_iter().flatten())
            .collect()
    }
    /// Each directory is asked by a thread of its own: one on a network share that is gone blocks
    /// whoever asks, and must not hide what the others have.
    fn find<const N: usize>(&self, programs: [Vec<PathBuf>; N]) -> [Found; N] {
        let deadline = Instant::now() + self.limit;
        let mut asked: Vec<(PathBuf, Vec<PathBuf>)> = vec![];
        for file in programs.iter().flatten() {
            let directory = file.parent().unwrap_or(file);
            match asked.iter_mut().find(|(known, _)| known == directory) {
                Some((_, files)) => files.push(file.clone()),
                None => asked.push((directory.into(), vec![file.clone()])),
            }
        }
        let executable = self.executable;
        let answers: Vec<_> = asked
            .into_iter()
            .map(|(directory, mut files)| {
                let found = answer(move || {
                    files.retain(|file| executable(file));
                    files
                });
                (directory, found)
            })
            .collect();
        let mut found = vec![];
        let mut silent = vec![];
        for (directory, answer) in answers {
            match answer.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(files) => found.extend(files),
                Err(_) => silent.push(directory),
            }
        }
        programs.map(|files| {
            let first = files.iter().find(|file| found.contains(file));
            let unsure = || {
                files
                    .iter()
                    .any(|file| silent.iter().any(|one| file.starts_with(one)))
            };
            match first {
                Some(file) => Found::At(file.clone()),
                None if unsure() => Found::NoAnswer,
                None => Found::Nowhere,
            }
        })
    }
    fn presence(&self, found: &Found) -> Presence {
        match found {
            Found::At(_) => Presence::Installed,
            // Elsewhere an app is often without a program in these places.
            Found::Nowhere
                if self.system == System::Linux && self.home.is_some() && !self.path.is_empty() =>
            {
                Presence::NotFound
            }
            _ => Presence::Unknown,
        }
    }
}

enum Found {
    At(PathBuf),
    Nowhere,
    /// One of its places did not answer in time.
    NoAnswer,
}

/// Does the work on a thread, which stays behind if it never ends.
fn answer<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (sender, receiver) = mpsc::channel();
    // Without a thread the sender is gone, which is no answer too.
    let _ = thread::Builder::new().spawn(move || {
        let _ = sender.send(work());
    });
    receiver
}

fn executable(file: &Path) -> bool {
    let Ok(metadata) = file.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}

/// Prints the list without opening a window; time and output are bounded.
fn remote_ssh(code: &Path) -> Presence {
    match ssh::bounded_output(Command::new(code).arg("--list-extensions"), None) {
        Ok(list) if lists_remote_ssh(&list) => Presence::Installed,
        Ok(_) => Presence::NotFound,
        Err(_) => Presence::Unknown,
    }
}

#[cfg(all(test, unix))]
#[path = "installed_tests.rs"]
mod tests;
