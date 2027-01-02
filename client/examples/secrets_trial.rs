//! Stores secrets and connects GitHub with the public client, for checks on disposable machines only.
//! Usage: secrets_trial STORE connect DESTINATION FINGERPRINT
//!        secrets_trial STORE SERVER COMMAND ..., where SERVER is the ID of a saved one or `local`
//! It prints facts of plans and results, never a value: the caller compares hashes on the server.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use veranda_lib::client::{Client, OperationPlan, PlanCancel, Planned, VerandaEvent};
use veranda_lib::credentials::{self, Change, NewCredential, Readers, Seen};
use veranda_lib::local_fleet::NativeError;
use veranda_lib::profile_setup::{self, Form, Progress, Setup};
use veranda_lib::protected::{Cancel, Outcome, Plan, Secret, Told};
use veranda_lib::secret_input;

type Server = Option<String>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (send, events) = mpsc::channel();
    let send = Mutex::new(send);
    let client = Client::new(
        PathBuf::from(args[0]),
        Arc::new(move |event| {
            let _ = send.lock().unwrap().send(event);
        }),
    );
    if let ["connect", destination, fingerprint] = args[1..] {
        let review = client.assess(destination, None).unwrap();
        assert_eq!(review.fingerprint(), fingerprint);
        let id = review.id().to_owned();
        let saved = client.connect(&id, true, fingerprint);
        println!(
            "saved {}",
            saved.map_or_else(|error| error.code, |it| it.id)
        );
        return client.shutdown();
    }
    let server = (args[1] != "local").then(|| args[1].to_string());
    let trial = Trial {
        client: client.clone(),
        server,
        events,
    };
    let result = match args[2..] {
        ["list"] => trial.list(),
        ["add", name, file] => trial.credential(added(name), file, None),
        ["add", name, file, cut] => trial.credential(added(name), file, cut.parse().ok()),
        ["replace", name, file] => trial
            .listed(name)
            .and_then(|id| trial.credential(Change::Replace(id), file, None)),
        ["replace", name, file, cut] => trial
            .listed(name)
            .and_then(|id| trial.credential(Change::Replace(id), file, cut.parse().ok())),
        ["setup", yard, app, installation, file] => {
            trial.setup(yard, [app, installation], file, None)
        }
        ["setup", yard, app, installation, file, cut] => {
            trial.setup(yard, [app, installation], file, cut.parse().ok())
        }
        ["question", yard] => trial.question(yard),
        ["progress", yard] => {
            trial.progress(yard);
            Ok(())
        }
        ["ask", yard, which] => trial.ask(yard, which),
        ["put-in-use", name] => trial.put_in_use(name),
        ["operation", yard, which] => trial.operation(yard, which),
        _ => panic!("unknown arguments"),
    };
    if let Err(error) = &result {
        say_error("refused", error);
    }
    client.shutdown();
    if result.is_err() {
        std::process::exit(3);
    }
}

fn added(name: &str) -> Change {
    Change::Add(NewCredential::new(name, None).unwrap())
}
fn say_error(what: &str, error: &NativeError) {
    println!("{what} {}: {}", error.code, error.detail());
}
fn say_plan(plan: &OperationPlan) {
    println!("recovery {:?}", plan.recovery());
    for step in plan.steps() {
        println!("step {} {}", step.id(), step.decision());
    }
}
fn say_readers(plan: &OperationPlan, readers: &Readers) {
    for line in plan.consequences() {
        println!("consequence {line}");
    }
    for reader in readers.hosts() {
        println!("reader {} {:?}", reader.id(), reader.who());
    }
    println!("other lines {}", readers.other().len());
}
fn say_seen(seen: &Seen) {
    match seen {
        Seen::Changed(list) => println!("seen changed {}", list.len()),
        Seen::Unchanged => println!("seen unchanged"),
        Seen::Missing => println!("seen missing"),
        Seen::Unread(error) => say_error("seen unread", error),
    }
}
fn say_progress(progress: &Progress) {
    println!("connected {:?}", progress.connected);
    println!("enabled {:?}", progress.enabled);
    if let Some(git) = &progress.git {
        println!("git saved {:?} applied {:?}", git.saved, git.applied);
        println!("git apply {:?}", git.apply);
    }
    println!("next {:?}", progress.next());
}

/// The ssh processes of this one: the session and the stream.
fn connections() -> Vec<u32> {
    let parent = |pid: u32| -> Option<(String, u32)> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let (name, rest) = stat.split_once('(')?.1.rsplit_once(')')?;
        Some((name.into(), rest.split_whitespace().nth(1)?.parse().ok()?))
    };
    let own = std::process::id();
    let mut found = vec![];
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };
        let Some((name, mut above)) = parent(pid) else {
            continue;
        };
        while above > 1 && above != own {
            above = parent(above).map_or(0, |(_, next)| next);
        }
        if name == "ssh" && above == own {
            found.push(pid);
        }
    }
    found
}
fn end_connections() -> usize {
    let end = |pid: &u32| {
        let mut kill = Command::new("kill");
        kill.args(["-KILL", &pid.to_string()]);
        kill.status().is_ok_and(|status| status.success())
    };
    connections().iter().filter(|pid| end(pid)).count()
}
/// The bytes that the stream took in so far, those to send among them. It is the newest connection.
fn taken() -> u64 {
    let of = |pid: &u32| {
        let io = std::fs::read_to_string(format!("/proc/{pid}/io")).ok()?;
        io.lines()
            .find_map(|line| line.strip_prefix("rchar: "))?
            .parse::<u64>()
            .ok()
    };
    connections().iter().max().and_then(of).unwrap_or(0)
}
struct Trial {
    client: Arc<Client>,
    server: Server,
    events: mpsc::Receiver<VerandaEvent>,
}
impl Trial {
    fn listed(&self, name: &str) -> Result<String, NativeError> {
        let read = self.client.credentials(self.server.clone())?;
        let ledger = read.ledger().value().expect("the list is readable");
        let found: Vec<_> = ledger
            .credentials()
            .iter()
            .filter(|it| it.label() == name && it.state() == "active")
            .collect();
        assert_eq!(found.len(), 1, "one active secret has this name");
        Ok(found[0].id().into())
    }
    fn list(&self) -> Result<(), NativeError> {
        let read = self.client.credentials(self.server.clone())?;
        let ledger = read.ledger().value().expect("the list is readable");
        println!("own identity {}", ledger.own().is_some());
        for it in ledger.credentials() {
            println!(
                "secret {} {} {} {} replaceable {}",
                it.label(),
                it.kind(),
                it.consumer(),
                it.state(),
                it.replaceable().is_ok()
            );
        }
        Ok(())
    }
    /// Confirms once. With `cut` the connections end that many milliseconds after ssh took the value,
    /// which is long enough to be told from everything else.
    fn confirm(&self, stream: Box<Plan>, value: Secret, cut: Option<u64>) -> bool {
        let (send, told) = mpsc::channel();
        let started = Instant::now();
        let (length, before) = (value.len() as u64, taken());
        self.client
            .confirm(stream, Some(value), move |Told { outcome, event }| {
                let follow_ups = event.map(|event| event.follow_ups);
                println!("follow-ups {follow_ups:?}");
                let _ = send.send(outcome);
            });
        if let Some(cut) = cut {
            assert!(length > 1_500, "longer than the frames before it");
            while taken() < before + length && started.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_millis(1));
            }
            println!("taken after {}", started.elapsed().as_millis());
            std::thread::sleep(Duration::from_millis(cut));
            println!("connections ended {}", end_connections());
        }
        let outcome = told.recv_timeout(Duration::from_secs(600)).unwrap();
        println!("milliseconds {}", started.elapsed().as_millis());
        match outcome {
            Outcome::Done(_) => println!("outcome done"),
            Outcome::Unchanged(error) => say_error("outcome unchanged", &error),
            Outcome::Unknown(error) => {
                say_error("outcome unknown", &error);
                return true;
            }
        }
        false
    }
    fn credential(&self, change: Change, file: &str, cut: Option<u64>) -> Result<(), NativeError> {
        let review = credentials::plan(
            &self.client,
            self.server.clone(),
            change,
            &Cancel::default(),
        )?;
        say_plan(review.stream.review());
        say_readers(review.stream.review(), review.purpose.readers());
        let value = self.value(&review.stream, file)?;
        println!("leads to {:?}", review.purpose.put_in_use());
        let unknown = self.confirm(review.stream, value, cut);
        let seen = review.purpose.look();
        say_seen(&seen);
        if unknown {
            println!("told {}", review.purpose.unconfirmed(&seen));
            // The host can still have been storing it.
            std::thread::sleep(Duration::from_secs(8));
            print!("later ");
            say_seen(&review.purpose.look());
        }
        Ok(())
    }
    fn value(&self, stream: &Plan, file: &str) -> Result<Secret, NativeError> {
        let limit = stream.max_input().expect("the plan takes a value");
        println!("limit {limit}");
        let (value, _) = secret_input::from_file(Path::new(file), limit)?;
        println!("line break {}", secret_input::ends_with_line_break(&value));
        Ok(value)
    }
    fn setup(
        &self,
        yard: &str,
        values: [&str; 2],
        file: &str,
        cut: Option<u64>,
    ) -> Result<(), NativeError> {
        let profiles = self.client.profiles(self.server.clone(), yard.into())?;
        let profiles = profiles.value().expect("the profiles are readable");
        let host = self.client.host(self.server.clone())?;
        let github = profiles
            .profiles
            .iter()
            .find(|it| it.name() == "github")
            .expect("github is listed");
        let form = Form::of(host.subyard(), github)
            .expect("the form is offered")
            .expect("github has a form");
        let arguments = form.arguments(&values.map(String::from))?;
        let request = Setup::of_request("profile", &arguments).expect("a complete request");
        let review = profile_setup::plan(
            &self.client,
            self.server.clone(),
            yard.into(),
            &request,
            &Cancel::default(),
        )?;
        say_plan(review.stream.review());
        say_readers(review.stream.review(), review.purpose.readers());
        let value = self.value(&review.stream, file)?;
        let unknown = self.confirm(review.stream, value, cut);
        say_progress(&review.purpose.look());
        if unknown {
            std::thread::sleep(Duration::from_secs(8));
            println!("later");
            say_progress(&review.purpose.look());
        }
        Ok(())
    }
    /// The plan that tells whether GitHub is connected.
    fn question(&self, yard: &str) -> Result<(), NativeError> {
        let arguments = vec!["setup".into(), "github".into()];
        let (server, yard) = (self.server.clone(), Some(yard.to_string()));
        let plan = self
            .client
            .plan(server, yard, "profile".into(), arguments)?;
        say_plan(&plan);
        self.client.discard(&plan.plan_id)
    }
    fn progress(&self, yard: &str) -> Progress {
        let (server, yard) = (self.server.clone(), yard.to_string());
        if let Ok(read) = self.client.profiles(server.clone(), yard.clone()) {
            for it in read.value().map_or(&[][..], |list| &list.profiles) {
                if it.name() == "github" {
                    println!(
                        "convergence {} selected {}",
                        it.convergence(),
                        it.selected()
                    );
                }
            }
        }
        let progress = profile_setup::progress(&self.client, server, yard, "github");
        say_progress(&progress);
        progress
    }
    /// What the plan of a consumer file says, without carrying it out.
    fn ask(&self, yard: &str, which: &str) -> Result<(), NativeError> {
        let arguments = vec!["materialize".into(), which.into()];
        let (server, yard) = (self.server.clone(), Some(yard.to_string()));
        let plan = self.client.plan(server, yard, "keys".into(), arguments)?;
        for step in plan.steps() {
            println!("step {} {}", step.id(), step.decision());
            println!("observed {} desired {}", step.observed(), step.desired());
            println!("says {:?} verify {}", step.consequence(), step.verify());
        }
        println!("consequences {:?}", plan.consequences());
        println!("summary {}", plan.summary());
        let changed = plan.assessment().map(|said| said.changed);
        println!("changed {changed:?} recovery {:?}", plan.recovery());
        self.client.discard(&plan.plan_id)
    }
    /// One of the plans that the setup offers, as Veranda runs it.
    fn operation(&self, yard: &str, which: &str) -> Result<(), NativeError> {
        let git = || {
            profile_setup::progress(&self.client, self.server.clone(), yard.into(), "github")
                .git
                .expect("github has a third step")
        };
        let (command, arguments) = match which {
            "enable" => profile_setup::enable("github"),
            "git-on" => git().turn_on.expect("the choice is offered"),
            "git-off" => git().turn_off.expect("the choice is offered"),
            "apply" => git().apply.expect("an operation applies it"),
            _ => panic!("unknown operation"),
        };
        self.run(Some(yard.into()), (command, arguments))?;
        self.progress(yard);
        Ok(())
    }
    /// What the list offers for a secret that the host uses.
    fn put_in_use(&self, name: &str) -> Result<(), NativeError> {
        let id = self.listed(name)?;
        let read = self.client.credentials(self.server.clone())?;
        let ledger = read.ledger().value().expect("the list is readable");
        let mut all = ledger.credentials().iter();
        let secret = all.find(|it| it.id() == id).expect("it is listed");
        self.run(None, secret.put_in_use().expect("the host uses it"))
    }
    fn run(
        &self,
        yard: Option<String>,
        (command, arguments): profile_setup::Operation,
    ) -> Result<(), NativeError> {
        println!("command {command} {}", arguments.join(" "));
        let plan = self.client.plan_authorized(
            self.server.clone(),
            yard,
            (command, arguments, None),
            (&PlanCancel::default(), &Cancel::default()),
        )?;
        let Planned::Session(plan) = plan else {
            panic!("the trial account needs no password");
        };
        say_plan(&plan);
        let started = Instant::now();
        let operation = self.client.execute(&plan.plan_id, &plan.digest, true)?;
        loop {
            let left = Duration::from_secs(1800).saturating_sub(started.elapsed());
            let event = self.events.recv_timeout(left).expect("the operation ends");
            if event.operation_id.as_deref() != Some(operation.operation_id())
                || !matches!(
                    event.state.as_str(),
                    "completed" | "failed" | "cancelled" | "unknown"
                )
            {
                continue;
            }
            println!("seconds {}", started.elapsed().as_secs());
            println!(
                "state {}: {}",
                event.state,
                event.message.unwrap_or_default()
            );
            println!("follow-ups {}", event.follow_ups.len());
            break;
        }
        Ok(())
    }
}
