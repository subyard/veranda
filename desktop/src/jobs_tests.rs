use super::*;

fn yard(name: &str) -> StateKey {
    StateKey {
        connection: Some(name.into()),
        host: "h".into(),
        yard: None,
    }
}
/// A look that the user waits for, and one for the page alone.
fn page(jobs: &mut Jobs<&str>, key: &StateKey) -> Option<(u64, StateKey, bool)> {
    jobs.read(key);
    jobs.look()
}

#[test]
fn only_the_success_of_its_own_job_leads_on() {
    let (web, mut jobs) = (yard("web"), Jobs::default());
    let first = jobs.start(web.clone(), Job::CreateKey, None).unwrap();
    // It could not start, so nothing follows when the other one ends.
    assert_eq!(jobs.start(web.clone(), Job::EndService, Some("stop")), None);
    assert!(jobs.ended(first, true, false).is_some());
    assert_eq!(jobs.next(), None);
    jobs.left(None);

    let failed = jobs.start(web.clone(), Job::EndService, Some("stop"));
    assert!(jobs.ended(failed.unwrap(), false, true).is_some());
    assert_eq!(jobs.next(), None);
    jobs.left(None);

    let own = jobs.start(web.clone(), Job::EndService, Some("stop"));
    let own = own.unwrap();
    assert!(jobs.ended(first, true, false).is_none());
    assert_eq!(jobs.next(), None);
    jobs.ended(own, true, false);
    assert_eq!(jobs.take_next(), Some((web, "stop")));
}

#[test]
fn a_press_counts_for_its_yard_and_its_read() {
    let (web, api, mut jobs) = (yard("web"), yard("api"), Jobs::default());
    jobs.press(&web);
    assert!(jobs.look().is_none(), "the page is not read yet");
    let (_, _, ask) = page(&mut jobs, &api).unwrap();
    assert!(!ask);
    assert!(!page(&mut jobs, &web).unwrap().2, "it was given up before");

    let mut jobs = Jobs::<&str>::default();
    jobs.press(&web);
    jobs.left(Some(&api));
    assert!(!page(&mut jobs, &web).unwrap().2);
    let mut jobs = Jobs::<&str>::default();
    jobs.press(&web);
    jobs.unread();
    assert!(!page(&mut jobs, &web).unwrap().2);

    let mut jobs = Jobs::default();
    jobs.press(&web);
    let (serial, _, ask) = page(&mut jobs, &web).unwrap();
    assert!(ask && jobs.busy() && jobs.working(&web).is_some());
    assert!(jobs.working(&api).is_none());
    assert_eq!(jobs.looked(serial), Some((web.clone(), true)));
    assert!(!page(&mut jobs, &web).unwrap().2, "it counts once");
}

#[test]
fn a_press_from_before_the_end_of_a_job_leaves_what_it_reported() {
    let (web, mut jobs) = (yard("web"), Jobs::<&str>::default());
    for job in [Job::CreateKey, Job::EndService] {
        let ends = matches!(job, Job::EndService);
        // Before its start, while a look for the page runs, and before its end.
        for early in [true, false] {
            let (old, ..) = page(&mut jobs, &web).unwrap();
            if early {
                jobs.press(&web);
                assert!(page(&mut jobs, &web).is_none());
            }
            let serial = jobs.start(web.clone(), job.clone(), None).unwrap();
            assert_eq!(jobs.looked(old), None);
            if !early {
                jobs.press(&web);
            }
            jobs.ended(serial, false, true);
            let (look, _, ask) = jobs.look().unwrap();
            assert_eq!(ask, !ends);
            assert_eq!(jobs.looked(look), Some((web.clone(), false)));
        }
    }
    jobs.press(&web);
    let (look, _, ask) = page(&mut jobs, &web).unwrap();
    assert!(ask && jobs.looked(look).unwrap().1, "a later one counts");
}

#[test]
fn a_press_counts_after_a_job_that_reported_nothing() {
    let (web, mut jobs) = (yard("web"), Jobs::<&str>::default());
    let serial = jobs.start(web.clone(), Job::Device, None).unwrap();
    jobs.press(&web);
    jobs.ended(serial, false, false);
    let (look, _, ask) = jobs.look().unwrap();
    assert!(ask);
    assert_eq!(jobs.looked(look), Some((web, true)));
}

#[test]
fn an_operation_with_nothing_to_follow_leaves_what_waits() {
    let (web, mut jobs) = (yard("web"), Jobs::default());
    jobs.follow(Some((web.clone(), "connect")));
    jobs.follow(None);
    assert_eq!(jobs.next(), Some(&"connect"));
    jobs.follow(Some((web.clone(), "start")));
    assert_eq!(jobs.take_next(), Some((web, "start")));
}

#[test]
fn no_older_press_in_another_yard_starts_the_ended_service() {
    let (web, api, mut jobs) = (yard("web"), yard("api"), Jobs::<&str>::default());
    let serial = jobs.start(web, Job::EndService, None).unwrap();
    jobs.left(Some(&api));
    jobs.press(&api);
    jobs.ended(serial, true, false);
    assert!(jobs.look().is_none(), "the page is not read yet");
    let (look, _, ask) = page(&mut jobs, &api).unwrap();
    assert!(!ask);
    assert_eq!(jobs.looked(look), Some((api, false)));
}

#[test]
fn a_page_has_one_look_and_the_newer_wishes_one_more() {
    let (web, mut jobs) = (yard("web"), Jobs::default());
    let (first, ..) = page(&mut jobs, &web).unwrap();
    for _ in 0..3 {
        assert!(page(&mut jobs, &web).is_none());
    }
    jobs.press(&web);
    assert!(page(&mut jobs, &web).is_none());
    // Another yard does not wait for it.
    assert!(page(&mut jobs, &yard("api")).is_some());
    jobs.read(&web);
    assert!(jobs.looked(first).is_some());
    let (second, ..) = jobs.look().unwrap();
    assert!(jobs.look().is_none());
    assert!(jobs.looked(second).is_some() && jobs.look().is_none());
}

#[test]
fn a_job_makes_an_older_look_worthless_and_is_followed_by_one() {
    let (web, mut jobs) = (yard("web"), Jobs::<&str>::default());
    let (old, ..) = page(&mut jobs, &web).unwrap();
    let job = jobs.start(web.clone(), Job::CreateKey, None).unwrap();
    assert!(page(&mut jobs, &web).is_none(), "a look waits for the job");
    jobs.ended(job, true, false);
    assert!(jobs.look().is_none(), "two looks at the same yard");
    assert_eq!(jobs.looked(old), None);
    let (new, _, ask) = jobs.look().unwrap();
    assert!(!ask);
    assert_eq!(jobs.looked(new), Some((web, false)));
}
