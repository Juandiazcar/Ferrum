//! A panic in the work of each kind of job.

use super::*;

/// The guard that catches it, its job, and whether the answer says that nothing came of the job.
type Case<'a> = (&'static str, usize, Job, &'a dyn Fn(&Done) -> bool);

fn import(dir: &TempDir) -> Import {
    Import::new(transfer::ImportJob {
        data_dir: dir.join("data"),
        settings_file: dir.join("settings.toml"),
        settings: ferrum_config::Settings::default(),
        transfer: 7,
        mode: ferrum_proto::ImportMode::Merge,
        order: Vec::new(),
        has_scratch: false,
        next_session: 1,
    })
}

/// `NFR-REL-01`: who waits for such a job is answered, and the worker goes on.
#[test]
fn a_job_whose_work_panics_answers_that_nothing_came_of_it() {
    let dir = TempDir::new("panics").unwrap();
    let (term, asker) = (history_of(5_000), CancelOnDrop::default());
    let at = ferrum_vt::Point { line: 0, col: 0 };
    let (session, client, request, stamp) = (MOVED, 1, 1, Stamp { numbering: 0, top: 0 });
    let selection = ferrum_vt::Selection::between(ferrum_vt::SelectionKind::Simple, at, at);
    let (source, cancel) = (term.copy_source(), asker.flag());
    let copy = CopyJob { client, request, source, selection, cancel };
    let (source, cancel) = (term.copy_source(), asker.flag());
    let walk = WalkJob { client, session, source, at, cancel };
    let (input, cancel) = (crate::prompts::PromptInput::of(&term), asker.flag());
    let ask = PromptAsk { request, line: 0 };
    let prompts = PromptJob { client, session, input, ask, stamp, cancel };
    let import = import(&dir);
    let replay = Replay::new(MOVED, history_of(0), dir.join("none"));
    let reflow = |done: &Done| matches!(done, Done::Returned { term: None, .. });
    let cases: [Case<'_>; 10] = [
        ("worker.rs", 1, resize(MOVED, history_of(0), 0), &reflow),
        ("copying.rs", 0, Job::Copy(Box::new(copy)), &|done| {
            matches!(done, Done::Copied { copied: None, .. })
        }),
        ("copying.rs", 0, Job::Walk(Box::new(walk)), &|done| {
            matches!(done, Done::Walked { line: None, .. })
        }),
        (
            "prompts.rs",
            0,
            Job::Prompts(Box::new(prompts)),
            &|done| matches!(done, Done::Prompts { list, .. } if *list == PromptList::default()),
        ),
        ("files.rs", 0, Job::Sweep(Arc::new(WholeTurn), SystemTime::UNIX_EPOCH), &|done| {
            matches!(done, Done::Swept(None))
        }),
        ("files.rs", 0, Job::Dump(Box::new(Dump::of(&term, dir.join("dump")))), &|done| {
            matches!(done, Done::Dumped(Err(_)))
        }),
        ("files.rs", 0, Job::Import(Box::new(import)), &|done| {
            matches!(done, Done::Imported(Err(_)))
        }),
        ("files.rs", 0, Job::Replay(Box::new(replay)), &reflow),
        (
            "searching.rs",
            0,
            search(&searched(), &asker),
            &|done| matches!(done, Done::Searched { found: Ok(found), .. } if found.matches.is_empty()),
        ),
        ("decoding.rs", 0, image(), &|done| matches!(done, Done::Decoded { result: Err(_), .. })),
    ];
    let mut worker = Worker::start(Box::new(|| {})).unwrap();
    for (file, skip, job, is_nothing) in cases {
        crate::injected::set(file, skip);
        assert!(worker.try_send(job).is_ok());
        let done = worker.done.recv_timeout(DEADLINE).unwrap();
        assert!(crate::injected::has_struck() && is_nothing(&done), "{file}");
    }
    worker.stop([]);
}
