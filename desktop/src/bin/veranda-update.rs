//! One polkit action, one package. No caller-supplied path, command or environment.
#[cfg(not(target_os = "linux"))]
fn main() {
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux::run()
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::{self, File};
    use std::io::{self, Write};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitCode, Stdio};
    use std::time::{Duration, Instant};
    use veranda_lib::download::Version;
    use veranda_lib::install::Failure;
    use veranda_lib::update::{Code, Frame};

    const CACHE: &str = "/var/cache/subyard-veranda";
    const PREVIOUS: &str = "/var/cache/subyard-veranda/previous";
    const PACKAGE: &str = "subyard-veranda";
    type Result<T> = std::result::Result<T, Code>;

    fn system(error: io::Error) -> Code {
        match error.kind() {
            io::ErrorKind::StorageFull => Code::Space,
            io::ErrorKind::WouldBlock => Code::Busy,
            _ => Code::System,
        }
    }

    fn tool(program: &str) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("LC_ALL", "C")
            .env("DEBIAN_FRONTEND", "noninteractive")
            .current_dir("/")
            .stdin(Stdio::null());
        command
    }

    // A caller can stop reading either pipe. Only this detached writer can
    // block on it. Use private handles so process exit never flushes the pipe.
    use std::os::fd::AsFd;
    use std::sync::{mpsc, OnceLock};
    enum Message {
        Stage(String),
        Detail(Vec<u8>),
        End(String),
    }
    static PIPE: OnceLock<mpsc::Sender<Message>> = OnceLock::new();
    fn send(message: Message) {
        let _ = PIPE.get().unwrap().send(message);
    }
    fn writer() -> mpsc::Receiver<()> {
        let (tx, rx) = mpsc::channel();
        PIPE.set(tx).unwrap();
        let (done, wait) = mpsc::channel();
        std::thread::spawn(move || {
            let mut out = io::stdout().as_fd().try_clone_to_owned().map(File::from);
            let mut err = io::stderr().as_fd().try_clone_to_owned().map(File::from);
            for message in rx {
                match message {
                    Message::Stage(line) => {
                        if let Ok(f) = &mut out {
                            let _ = writeln!(f, "stage {line}");
                        }
                    }
                    Message::Detail(bytes) => {
                        if let Ok(f) = &mut err {
                            let _ = f.write_all(&bytes);
                        }
                    }
                    Message::End(line) => {
                        if let Ok(f) = &mut out {
                            let _ = writeln!(f, "{line}");
                        }
                        break;
                    }
                }
            }
            let _ = done.send(());
        });
        wait
    }

    fn output(command: &mut Command) -> Result<String> {
        let out = command.output().map_err(system)?;
        send(Message::Detail(out.stderr.clone()));
        if !out.status.success() {
            send(Message::Detail(out.stdout));
            let error = String::from_utf8_lossy(&out.stderr);
            // Debian names the lock holder. Ubuntu says "another process".
            let locked = if command.get_program() == "/usr/bin/dpkg" {
                error.starts_with("dpkg: error: dpkg frontend lock was locked by ")
                    || error.starts_with("dpkg: error: dpkg database lock was locked by ")
            } else {
                error.contains("Could not get lock") || error.contains("Unable to acquire the dpkg")
            };
            return Err(if locked {
                Code::Busy
            } else if error.contains("No space left") {
                Code::Space
            } else {
                Code::System
            });
        }
        String::from_utf8(out.stdout).map_err(|_| Code::System)
    }

    fn installed() -> Result<(Version, String)> {
        let report = output(tool("/usr/bin/dpkg-query").args([
            "-W",
            "-f=${Version} ${db:Status-Status}",
            PACKAGE,
        ]))?;
        let (version, state) = report.split_once(' ').ok_or(Code::System)?;
        Ok((Version::parse(version).ok_or(Code::System)?, state.into()))
    }

    fn directory(path: &Path) -> Result<()> {
        match fs::create_dir(path) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(system(e)),
            _ => {}
        }
        let info = path.symlink_metadata().map_err(system)?;
        if !info.is_dir() || info.uid() != 0 || info.mode() & 0o7777 != 0o755 {
            return Err(Code::System);
        }
        Ok(())
    }

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn receive(dir: &Path, installed: Version, arch: &str) -> Result<PathBuf> {
        // A shared descriptor can block even after poll reported readiness.
        // On timeout the process exits without waiting for the reader.
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .spawn(move || {
                let _ = sender.send(Frame::read(io::stdin().lock()));
            })
            .map_err(system)?;
        let frame = receiver
            .recv_timeout(Duration::from_secs(60))
            .map_err(|_| Code::Input)?
            .map_err(|_| Code::Input)?;
        let version = frame
            .accept(installed, arch)
            .map_err(|failure| match failure {
                Failure::CannotCheck(_) => Code::CannotCheck,
                Failure::Newer(_) => Code::NotNewer,
                _ => Code::NotOriginal,
            })?;
        let file = dir.join("update.deb");
        let mut copy = File::create_new(&file).map_err(system)?;
        copy.write_all(frame.package()).map_err(system)?;
        copy.sync_all().map_err(system)?;
        drop(copy);
        check(&file, version, arch)?;
        Ok(file)
    }

    fn check(file: &Path, version: Version, arch: &str) -> Result<()> {
        let fields = output(tool("/usr/bin/dpkg-deb").arg("-f").arg(file).args([
            "Package",
            "Version",
            "Architecture",
        ]))?;
        let expected = [
            format!("Package: {PACKAGE}"),
            format!("Version: {version}"),
            format!("Architecture: {arch}"),
        ];
        if fields.lines().count() != 3
            || !expected
                .iter()
                .all(|field| fields.lines().any(|line| line == field))
        {
            return Err(Code::NotOriginal);
        }
        Ok(())
    }

    fn backup(dir: &Path, version: Version, arch: &str) -> Result<()> {
        directory(Path::new(PREVIOUS))?;
        output(
            tool("/usr/bin/dpkg-repack")
                .current_dir(dir)
                .args(["--tag=none", PACKAGE]),
        )?;
        let copy = dir.join(format!("{PACKAGE}_{version}_{arch}.deb"));
        check(&copy, version, arch)?;
        File::open(&copy)
            .and_then(|f| f.sync_all())
            .map_err(system)?;
        fs::rename(copy, Path::new(PREVIOUS).join("veranda.deb")).map_err(system)?;
        File::open(PREVIOUS)
            .and_then(|f| f.sync_all())
            .map_err(system)
    }

    fn transaction(action: &str) -> Result<()> {
        let arch = output(tool("/usr/bin/dpkg").arg("--print-architecture"))?;
        let arch = arch.trim();
        if action == "check" {
            let dir = PathBuf::from(format!("/tmp/veranda-check-{}", std::process::id()));
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&dir)
                .map_err(system)?;
            let dir = Scratch(dir);
            receive(&dir.0, Version::parse("0.0.0").unwrap(), arch)?;
            return Ok(());
        }
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open("/run/subyard-veranda-update.lock")
            .map_err(system)?;
        lock.try_lock().map_err(|e| system(e.into()))?;
        directory(Path::new(CACHE))?;
        let (version, state) = installed()?;
        let dir = Path::new(CACHE).join("incoming");
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(system)?;
        }
        fs::create_dir(&dir).map_err(system)?;
        let scratch = Scratch(dir);
        let previous = action == "previous";
        let file = if previous {
            directory(Path::new(PREVIOUS))?;
            let file = Path::new(PREVIOUS).join("veranda.deb");
            let info = file.symlink_metadata().map_err(|_| Code::Backup)?;
            if !info.is_file() || info.uid() != 0 || info.mode() & 0o022 != 0 {
                return Err(Code::Backup);
            }
            file
        } else {
            send(Message::Stage("verify".into()));
            let file = receive(&scratch.0, version, arch)?;
            if state != "installed" {
                return Err(Code::Interrupted);
            }
            send(Message::Stage("backup".into()));
            backup(&scratch.0, version, arch).map_err(|e| {
                if e == Code::Space {
                    e
                } else {
                    Code::Backup
                }
            })?;
            file
        };
        send(Message::Stage("install".into()));
        let deadline = Instant::now() + Duration::from_secs(60);
        let updates = fs::read_dir("/var/lib/dpkg/updates").map_err(system)?;
        if state != "installed"
            || updates.flatten().any(|entry| {
                entry
                    .file_name()
                    .as_encoded_bytes()
                    .iter()
                    .all(u8::is_ascii_digit)
            })
        {
            if let Err(code) = dpkg(tool("/usr/bin/dpkg").args(["--configure", "-a"]), deadline) {
                if !previous || code == Code::Busy {
                    return Err(code);
                }
                // A different pending package can fail. Restore directly.
                return install(&file, true, true, deadline);
            }
        }
        // After a power cut even "satisfy" fetches a repository copy to
        // repair a half-installed Veranda. Only previous can reach this
        // state. Let dpkg restore the backup with the existing dependencies.
        install(&file, state == "half-installed", previous, deadline)
    }

    fn install(file: &Path, half_installed: bool, previous: bool, deadline: Instant) -> Result<()> {
        let field = |name: &str| output(tool("/usr/bin/dpkg-deb").arg("-f").arg(file).arg(name));
        let expected = field("Version")?;
        let pre = field("Pre-Depends")?;
        let depends = field("Depends")?;
        let requirements = [pre.trim(), depends.trim()]
            .into_iter()
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(", ");

        // apt can substitute a repository build even for an absolute file argument.
        // Give it only dependency expressions. Only dpkg gets the local package.

        if !half_installed && !requirements.is_empty() {
            let text = output(tool("/usr/bin/apt-get").args([
                "satisfy",
                "-y",
                "--no-install-recommends",
                "--no-remove",
                "-o",
                &format!(
                        "DPkg::Lock::Timeout={}",
                        deadline
                            .saturating_duration_since(Instant::now())
                            .as_secs()
                            .min(59)
                            + 1
                    ),
                "--",
                &requirements,
            ]))?;
            send(Message::Detail(text.into_bytes()));
        }
        let mut command = tool("/usr/bin/dpkg");
        if !previous {
            command.arg("--refuse-downgrade");
        }
        dpkg(command.arg("--install").arg(file), deadline)?;
        let (actual, state) = installed()?;
        if state != "installed"
            || actual.to_string() != expected.trim()
            || output(tool("/usr/bin/dpkg").args(["--verify", PACKAGE]))?
                .lines()
                .any(|line| !excluded_doc(line))
        {
            return Err(Code::Interrupted);
        }
        Ok(())
    }

    fn dpkg(command: &mut Command, deadline: Instant) -> Result<()> {
        loop {
            match output(command) {
                Err(Code::Busy) if Instant::now() < deadline => {
                    std::thread::sleep(
                        Duration::from_secs(1)
                            .min(deadline.saturating_duration_since(Instant::now())),
                    );
                }
                result => {
                    send(Message::Detail(result?.into_bytes()));
                    break;
                }
            }
        }
        Ok(())
    }

    fn excluded_doc(line: &str) -> bool {
        let mut fields = line.split_whitespace();
        matches!((fields.next(),fields.next(),fields.next()),(Some("missing"),Some(path),None)
            if matches!(path,"/usr"|"/usr/share") || Path::new(path).starts_with("/usr/share/doc"))
    }

    pub(super) fn run() -> ExitCode {
        let action = std::env::args_os().nth(1).unwrap_or_default();
        let action = action.to_str().unwrap_or_default();
        let root = unsafe { libc::geteuid() } == 0;
        if !matches!(
            (root, action),
            (true, "install" | "previous") | (false, "check")
        ) {
            return ExitCode::FAILURE;
        }
        unsafe {
            // Before starting any thread. Children also get an explicit environment.
            if libc::clearenv() != 0 {
                return ExitCode::FAILURE;
            }
            libc::umask(0o022);
            if libc::prctl(libc::PR_SET_PDEATHSIG, 0, 0, 0, 0) != 0 {
                return ExitCode::FAILURE;
            }
            if root {
                let unlimited = libc::rlimit {
                    rlim_cur: libc::RLIM_INFINITY,
                    rlim_max: libc::RLIM_INFINITY,
                };
                for limit in [libc::RLIMIT_CPU, libc::RLIMIT_FSIZE] {
                    if libc::setrlimit(limit, &unlimited) != 0 {
                        return ExitCode::FAILURE;
                    }
                }
            }
            for signal in [
                libc::SIGTERM,
                libc::SIGHUP,
                libc::SIGPIPE,
                libc::SIGINT,
                libc::SIGQUIT,
                libc::SIGTSTP,
            ] {
                if libc::signal(signal, libc::SIG_IGN) == libc::SIG_ERR {
                    return ExitCode::FAILURE;
                }
            }
        }
        let wait = writer();
        let result = transaction(action);
        let code = result.err().unwrap_or(Code::Ok);
        let status = installed()
            .map(|(version, state)| format!("{version} {state}"))
            .unwrap_or_else(|_| "- -".into());
        let word = serde_json::to_value(code).unwrap();
        send(Message::End(format!(
            "result {} {status}",
            word.as_str().unwrap()
        )));
        let _ = wait.recv_timeout(Duration::from_secs(2));
        if code == Code::Ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}
