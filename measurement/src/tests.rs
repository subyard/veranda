use super::*;
use std::time::Duration;

fn latencies(recorder: &Recorder) -> Vec<Kind> {
    let report = recorder.report(true);
    report
        .latencies
        .iter()
        .map(|latency| latency.kind)
        .collect()
}

#[test]
fn only_a_finished_start_becomes_a_latency_and_only_with_a_frame() {
    let recorder = Recorder::default();
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    recorder.state().started(Kind::LocalRequest, 1, at(0));
    recorder.state().started(Kind::OwnerEvent, 2, at(5));
    recorder.state().painted(at(10));
    assert!(latencies(&recorder).is_empty(), "nothing was finished");
    recorder.state().finished(Kind::LocalRequest, 1);
    assert!(latencies(&recorder).is_empty(), "nothing was painted");
    recorder.state().painted(at(20));
    recorder.state().painted(at(30));
    let report = recorder.report(true);
    assert_eq!(
        report.latencies,
        [Latency {
            kind: Kind::LocalRequest,
            micros: 20_000
        }]
    );
    let unknown = Unknown {
        owner_event: 1,
        ..Unknown::default()
    };
    assert_eq!(report.unknown, unknown, "the event still waits");
}

#[test]
fn kinds_and_scopes_are_separate_and_a_discarded_start_is_unknown() {
    let recorder = Recorder::default();
    for owner in [None, Some("remote")] {
        recorder.started(Kind::OwnerEvent, owner);
        recorder.started(Kind::Reconnect, owner);
    }
    recorder.finished(Kind::OwnerEvent, Some("remote"));
    recorder.finished(Kind::Reconnect, None::<&str>);
    // A result that did not stay on screen until the frame.
    recorder.discarded(Kind::Reconnect, None::<&str>);
    recorder.state().painted(Instant::now());
    let report = recorder.report(true);
    assert_eq!(latencies(&recorder), [Kind::OwnerEvent]);
    assert_eq!(
        (report.unknown.owner_event, report.unknown.reconnect),
        (1, 2)
    );
}

#[test]
fn a_repeated_start_is_unknown_and_the_first_one_keeps_its_time() {
    let recorder = Recorder::default();
    let start = Instant::now();
    let second = start + Duration::from_millis(7);
    let end = start + Duration::from_millis(9);
    recorder.state().started(Kind::OwnerEvent, 1, start);
    recorder.state().started(Kind::OwnerEvent, 1, second);
    recorder.state().finished(Kind::OwnerEvent, 1);
    // Later than the result that waits for its frame, so a start of its own.
    recorder.state().started(Kind::OwnerEvent, 1, second);
    recorder.state().painted(end);
    let report = recorder.report(true);
    assert_eq!(report.latencies.len(), 1);
    assert_eq!(report.latencies[0].micros, 9_000);
    assert_eq!(report.unknown.owner_event, 2);
}

#[test]
fn a_selection_supersedes_everything_that_waits() {
    let recorder = Recorder::default();
    recorder.started(Kind::LocalRequest, 1);
    recorder.started(Kind::Selection, 1);
    recorder.finished(Kind::Selection, 1);
    recorder.started(Kind::Selection, 2);
    recorder.finished(Kind::Selection, 2);
    recorder.state().painted(Instant::now());
    let report = recorder.report(true);
    assert_eq!(latencies(&recorder), [Kind::Selection]);
    assert_eq!(
        (report.unknown.selection, report.unknown.local_request),
        (1, 1)
    );
}

#[test]
fn memory_is_bounded_and_what_does_not_fit_is_unknown() {
    let recorder = Recorder::default();
    for scope in 0..MAX_WAITING + 3 {
        recorder.started(Kind::OwnerEvent, scope);
    }
    assert_eq!(recorder.state().waiting.len(), MAX_WAITING);
    assert_eq!(recorder.state().unknown.owner_event, 3);
    for _ in 0..MAX_LATENCIES + 2 {
        recorder.started(Kind::LocalRequest, 0);
        recorder.finished(Kind::LocalRequest, 0);
        recorder.state().painted(Instant::now());
    }
    let report = recorder.report(true);
    assert_eq!(report.latencies.len(), MAX_LATENCIES);
    assert!(report.unknown.local_request >= 2);
}

#[cfg(unix)]
#[test]
fn the_report_is_a_new_private_file_without_scopes() {
    use std::os::unix::fs::PermissionsExt;
    let output = std::env::temp_dir().join(format!("veranda-measurement-{}", std::process::id()));
    let run = Run::new(output.clone().into());
    run.recorder.started(Kind::OwnerEvent, "private-owner");
    run.try_write(false).unwrap();
    let text = std::fs::read_to_string(&output).unwrap();
    let mode = std::fs::metadata(&output).unwrap().permissions().mode();
    let replaced = run.try_write(true);
    std::fs::remove_file(&output).unwrap();
    assert_eq!(mode & 0o777, 0o600);
    assert!(replaced.is_err(), "an existing file was replaced");
    assert_eq!(
        text,
        r#"{"schema_version":1,"exit_success":false,"renderer":"unknown","display":"unknown","latencies":[],"unknown":{"selection":0,"local_request":0,"owner_event":1,"reconnect":0}}"#
    );
    assert!(Run::new("relative".into()).try_write(true).is_err());
}

#[test]
fn another_view_retires_all_but_the_selection_that_causes_it() {
    let recorder = Recorder::default();
    recorder.shows("first");
    let start = || {
        recorder.started(Kind::LocalRequest, 1);
        recorder.finished(Kind::LocalRequest, 1);
        recorder.started(Kind::OwnerEvent, 1);
    };
    start();
    recorder.shows("first");
    assert_eq!(recorder.state().waiting.len(), 2, "the same view stays");
    recorder.shows("second");
    recorder.state().painted(Instant::now());
    assert!(latencies(&recorder).is_empty());
    let unknown = recorder.report(true).unknown;
    assert_eq!((unknown.local_request, unknown.owner_event), (1, 1));

    recorder.started(Kind::Selection, 1);
    recorder.shows("third");
    recorder.finished(Kind::Selection, 1);
    recorder.state().painted(Instant::now());
    assert_eq!(latencies(&recorder), [Kind::Selection]);
    // A finished selection that another view replaces before its frame.
    recorder.started(Kind::Selection, 1);
    recorder.finished(Kind::Selection, 1);
    recorder.shows("fourth");
    start();
    recorder.hides();
    recorder.state().painted(Instant::now());
    assert_eq!(latencies(&recorder), [Kind::Selection]);
    let unknown = recorder.report(true).unknown;
    assert_eq!(
        (
            unknown.selection,
            unknown.local_request,
            unknown.owner_event
        ),
        (1, 2, 2)
    );
}

#[test]
#[ignore = "runs in its own process with a full stderr"]
fn a_failing_write_actor() {
    Run::new("relative".into()).write(true);
}

#[cfg(target_os = "linux")]
#[test]
fn a_failed_report_is_only_announced_even_if_stderr_is_full() {
    let run = |stderr: std::process::Stdio| {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["tests::a_failing_write_actor", "--exact", "--ignored"])
            .args(["--nocapture", "--test-threads=1"])
            .stderr(stderr)
            .output()
            .unwrap()
    };
    let full = OpenOptions::new().write(true).open("/dev/full").unwrap();
    let output = run(full.into());
    assert!(output.status.success(), "{output:?}");
    let output = run(std::process::Stdio::piped());
    assert!(output.status.success());
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("Veranda trace: UNKNOWN"), "{text}");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_latency_ends_at_the_painted_frame_of_the_real_window() {
    gtk::init().unwrap();
    let recorder = Recorder::default();
    let label = gtk::Label::new(Some("before"));
    let window = gtk::Window::builder().child(&label).build();
    recorder.attach(&window);
    window.present();
    let painted = std::rc::Rc::new(std::cell::Cell::new(None));
    let context = gtk::glib::MainContext::default();
    let wait = |done: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < end, "no frame");
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    wait(&|| window.is_mapped() && window.frame_clock().is_some_and(|c| c.frame_counter() > 0));
    let settled = Instant::now() + Duration::from_millis(200);
    wait(&|| Instant::now() > settled);
    let clock = window.frame_clock().unwrap();
    clock.connect_paint({
        let painted = painted.clone();
        move |_| painted.set(Some(Instant::now()))
    });

    // Superseded and failed starts, and one whose result never came.
    recorder.started(Kind::Selection, 1);
    recorder.finished(Kind::Selection, 1);
    let start = Instant::now();
    recorder.started(Kind::Selection, 2);
    recorder.started(Kind::LocalRequest, 1);
    recorder.discarded(Kind::LocalRequest, 1);
    recorder.started(Kind::OwnerEvent, 1);
    std::thread::sleep(Duration::from_millis(20));
    label.set_text("after");
    recorder.finished(Kind::Selection, 2);
    assert!(latencies(&recorder).is_empty(), "no frame showed the text");
    wait(&|| !latencies(&recorder).is_empty());
    let whole = start.elapsed();

    let report = recorder.report(true);
    assert_eq!(latencies(&recorder), [Kind::Selection]);
    let measured = Duration::from_micros(report.latencies[0].micros);
    let frame = painted.get().unwrap().duration_since(start);
    assert!(
        measured + Duration::from_millis(1) >= frame && measured <= whole,
        "{measured:?} {frame:?} {whole:?}"
    );
    assert!(measured >= Duration::from_millis(20));
    let unknown = Unknown {
        selection: 1,
        local_request: 1,
        owner_event: 1,
        reconnect: 0,
    };
    assert_eq!(report.unknown, unknown);
    assert_eq!((report.renderer, report.display), ("cairo", "x11"));

    // A window that goes away does not turn its last result into a latency.
    recorder.started(Kind::Reconnect, 1);
    recorder.finished(Kind::Reconnect, 1);
    window.set_visible(false);
    window.present();
    let settled = Instant::now() + Duration::from_millis(200);
    wait(&|| Instant::now() > settled);
    assert_eq!(recorder.report(true).unknown.reconnect, 1);
    window.close();
}
