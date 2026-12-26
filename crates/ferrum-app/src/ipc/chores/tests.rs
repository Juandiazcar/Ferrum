//! Folders looked at, and helpers that answer much, nothing, or for another.

use super::*;
use ferrum_testkit::temp::TempDir;

#[test]
fn only_usable_absolute_directories_are_directories() {
    let dir = TempDir::new("inspect").unwrap();
    let file = dir.join("file.txt");
    std::fs::write(&file, b"x").unwrap();
    let repo = dir.join("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::write(repo.join(".git").join("HEAD"), b"ref: refs/heads/main\n").unwrap();
    let paths = [repo, file, PathBuf::from("relative"), dir.join("missing")];
    let infos: Vec<DirInfo> = inspect(&paths).into_iter().map(|(_, info)| info).collect();
    assert_eq!(infos[0], DirInfo::Directory(Some("main".into())));
    assert!(infos[1..].iter().all(|info| *info == DirInfo::NotADirectory));
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_not_usable() {
    use std::os::unix::ffi::OsStrExt as _;
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff"));
    assert_eq!(inspect(&[path])[0].1, DirInfo::NotUsable);
}

/// The helper's answer, waiting on its watch as the IPC thread's read does.
fn answer(picker: &mut HelperPicker) -> (u64, Picked) {
    loop {
        if let Some(answer) = picker.collect() {
            return answer;
        }
        ferrum_platform::child_output::wait(picker.watches().into_iter().flatten().next().unwrap())
            .unwrap();
    }
}

/// Paths of the large answer, and their length: 50 folders of 200 characters print far
/// more than a pipe buffer (4 KiB on Windows).
const PATHS: usize = 50;
const NAME: usize = 200;

/// A fake helper in `dir` that prints [`PATHS`] long paths as the real one does.
#[cfg(unix)]
fn large_helper(dir: &TempDir) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let script = dir.join("helper.sh");
    let body = format!(
        "#!/bin/sh\ni=0\nwhile [ $i -lt {PATHS} ]; do printf '/w/%0{NAME}d\\000' $i; i=$((i+1)); done\n"
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// A fake helper in `dir` that prints [`PATHS`] long paths as the real one does (UTF-16).
#[cfg(windows)]
fn large_helper(dir: &TempDir) -> PathBuf {
    let script = dir.join("helper.cmd");
    let body = format!(
        "@powershell -NoProfile -NonInteractive -Command \"$o=[Console]::OpenStandardOutput(); \
         foreach($i in 1..{PATHS}){{ $b=[Text.Encoding]::Unicode.GetBytes('C:\\w\\' + ('x'*{NAME}) + [char]0); \
         $o.Write($b,0,$b.Length) }}; $o.Flush()\"\r\n"
    );
    std::fs::write(&script, body).unwrap();
    script
}

#[test]
fn a_large_answer_is_read_while_the_helper_runs() {
    let dir = TempDir::new("helper").unwrap();
    let mut picker = HelperPicker::new(large_helper(&dir));
    assert_eq!(picker.start(9, &Task::Folders), []);
    let (token, answered) = answer(&mut picker);
    let Picked::Paths(paths) = answered else { panic!("no answer: {answered:?}") };
    assert_eq!((token, paths.len()), (9, PATHS), "every folder, the helper not blocked");
    assert!(paths.iter().all(|path| path.as_os_str().len() > NAME));
}

/// A helper that exits without an answer fails; one that prints nothing and succeeds is a
/// cancelled dialog; a second start while one runs is refused; an aborted one is reaped.
#[cfg(unix)]
#[test]
fn helpers_that_end_without_an_answer_are_reported() {
    let mut failing = HelperPicker::new(PathBuf::from("/usr/bin/false"));
    assert_eq!(failing.start(1, &Task::Folders), []);
    assert_eq!(failing.start(2, &Task::Folders), [(2, Picked::Failed)], "one picker at a time");
    assert_eq!(answer(&mut failing), (1, Picked::Failed));
    let mut cancelled = HelperPicker::new(PathBuf::from("/usr/bin/true"));
    assert_eq!(cancelled.start(3, &Task::Folders), []);
    assert_eq!(answer(&mut cancelled), (3, Picked::Paths(Vec::new())));
    let mut aborted = HelperPicker::new(PathBuf::from("/bin/cat"));
    assert_eq!(aborted.start(4, &Task::Folders), []);
    assert_eq!(aborted.abort(), Some((4, Picked::Failed)));
    assert!(aborted.watches().iter().all(Option::is_none), "nothing runs");
}
/// The job reaches the helper's standard input and its outcome comes back; a second one is
/// refused while it runs, and a `Discard` ends it first.
#[cfg(unix)]
#[test]
fn a_transfer_gets_its_job_and_answers_with_its_outcome() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TempDir::new("transfer").unwrap();
    let script = dir.join("helper.sh");
    let body = "#!/bin/sh\n[ \"$1\" = --transfer ] || exit 1\njob=$(cat)\ncase \"$job\" in\n\
         *Discard*) printf 'schema_version = 1\\nbody = \"Discarded\"\\n';;\n\
         *) exec sleep 600;;\nesac\n";
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut helper = HelperPicker::new(script);
    let open = Task::Transfer(TransferJob::Open { id: 1, path: "/a.ferrum".into() });
    assert_eq!(helper.start(1, &open), []);
    let busy = Picked::Transferred(TransferOutcome::Failed(TransferFailure::Busy));
    assert_eq!(helper.start(2, &open), [(2, busy)]);
    let discard = |ends| Task::Discard { job: TransferJob::Discard { id: 1, path: None }, ends };
    // The dialogs of two other windows are cancelled: nothing of this one ends, and they wait.
    assert_eq!(helper.start(3, &discard(vec![9])), []);
    assert_eq!(helper.start(4, &discard(Vec::new())), []);
    assert_eq!(helper.start(5, &discard(vec![8, 1])), [(1, Picked::Failed)]);
    assert!(helper.outlives_connection());
    for token in 3..=5 {
        assert_eq!(helper.abort(), None, "it goes on without the connection");
        let answered = answer(&mut helper);
        assert_eq!(answered, (token, Picked::Transferred(TransferOutcome::Discarded)));
    }
    assert!(helper.watches().iter().all(Option::is_none), "nothing runs");
}

/// The list of what is installed never keeps the user from a dialog, and comes after it.
#[cfg(unix)]
#[test]
fn a_list_gives_way_to_a_dialog_and_comes_after_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TempDir::new("list").unwrap();
    let (script, first) = (dir.join("helper.sh"), dir.join("first"));
    let body = format!(
        "#!/bin/sh\n[ \"$1\" = {INSTALLED_OPTION} ] || {{ printf '/w\\000'; exit 0; }}\n\
         if [ ! -e {0} ]; then touch {0}; exec sleep 600; fi\n\
         printf 'schema_version = 1\\nfonts = [[\"Mono\"]]\\n'\n",
        first.display()
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut picker = HelperPicker::new(script);
    assert_eq!(picker.start(1, &Task::Installed), []);
    while !first.exists() {
        std::thread::yield_now(); // the first list runs, and will not end by itself
    }
    assert_eq!(picker.start(2, &Task::Folders), [], "not refused");
    assert_eq!(answer(&mut picker), (2, Picked::Paths(vec!["/w".into()])));
    let (token, listed) = answer(&mut picker);
    let Picked::Installed(installed) = listed else { panic!("{listed:?}") };
    assert_eq!((token, installed.fonts), (1, vec!["Mono".to_owned()]));
    assert_eq!(picker.start(3, &Task::Folders), []);
    assert_eq!(picker.start(4, &Task::Installed), [], "it waits its turn");
    assert_eq!(answer(&mut picker).0, 3);
    assert_eq!(answer(&mut picker).0, 4);
}

/// A native picker open over a dialog that is cancelled: the window hears that it ended, or
/// it would refuse every later one.
#[cfg(unix)]
#[test]
fn a_discard_reports_the_picker_it_ends() {
    let mut picker = HelperPicker::new(PathBuf::from("/bin/cat"));
    assert_eq!(picker.start(4, &Task::Folders), []);
    let job = TransferJob::Discard { id: 1, path: None };
    let told = picker.start(5, &Task::Discard { job, ends: vec![4] });
    assert_eq!(told.first(), Some(&(4, Picked::Failed)));
    let _ended = answer(&mut picker);
}

/// The updater is the program beside `ferrum`. It runs beside another helper, takes what it needs
/// as arguments, one at a time, and is not ended with the other helpers.
#[cfg(unix)]
#[test]
fn an_update_check_runs_beside_the_other_helpers() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TempDir::new("updater").unwrap();
    let ferrum = dir.join("ferrum");
    std::fs::write(&ferrum, "#!/bin/sh\nexec sleep 600\n").unwrap();
    let body = "#!/bin/sh\n[ \"$*\" = \"--check 2 beta /the state\" ] && printf '0 ready 1.2.3'\n";
    std::fs::write(dir.join("ferrum-update"), body).unwrap();
    for script in [&ferrum, &dir.join("ferrum-update")] {
        std::fs::set_permissions(script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let check = Check { channel: ferrum_config::Channel::Beta, state: "/the state".into() };
    let task = Task::Update(check);
    let mut picker = HelperPicker::new(ferrum);
    assert_eq!(picker.start(1, &Task::Folders), []);
    assert_eq!(picker.start(2, &task), []);
    assert_eq!(picker.start(3, &task), [(3, Picked::Failed)], "one check at a time");
    assert_eq!(picker.abort(), Some((1, Picked::Failed)));
    let found = "0 ready 1.2.3".parse().unwrap();
    assert_eq!(answer(&mut picker), (2, Picked::Update(found)));
    let mut alone = HelperPicker::new(dir.join("elsewhere").join("ferrum"));
    assert_eq!(alone.start(4, &task), [(4, Picked::NoUpdater)], "no updater there");
}

/// The settings of one window wait for the list while a picker of another is open: cancelling that
/// one's dialog ends the picker, and the list still comes.
#[cfg(unix)]
#[test]
fn a_cancelled_dialog_keeps_the_list_another_window_waits_for() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TempDir::new("waiting-list").unwrap();
    let script = dir.join("helper.sh");
    let body = format!(
        "#!/bin/sh\ncase \"$1\" in\n\
         {INSTALLED_OPTION}) printf 'schema_version = 1\\nfonts = [[\"Mono\"]]\\n';;\n\
         {TRANSFER_OPTION}) cat >/dev/null;;\n*) exec sleep 600;;\nesac\n"
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut picker = HelperPicker::new(script);
    assert_eq!(picker.start(1, &Task::Archive), []);
    assert_eq!(picker.start(2, &Task::Installed), []);
    let job = TransferJob::Discard { id: 1, path: None };
    assert_eq!(picker.start(3, &Task::Discard { job, ends: vec![1] }), [(1, Picked::Failed)]);
    assert_eq!(answer(&mut picker).0, 3);
    assert!(picker.watches().iter().any(Option::is_some), "the list was forgotten");
    let (token, listed) = answer(&mut picker);
    assert!(token == 2 && matches!(listed, Picked::Installed(_)), "{listed:?}");
}

/// A helper that writes the staging directory of each job it is told to discard to a file in `dir`,
/// named after its token, and otherwise runs until it is ended.
#[cfg(unix)]
fn discarding_helper(dir: &TempDir) -> HelperPicker {
    use std::os::unix::fs::PermissionsExt as _;
    let script = dir.join("helper.sh");
    let body = format!(
        "#!/bin/sh\njob=$(cat)\ncase \"$job\" in\n*Discard*) : > '{}'/\"done-$2\";;\n\
         *) exec sleep 600;;\nesac\n",
        dir.path().display()
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    HelperPicker::new(script)
}

#[cfg(unix)]
fn discard(id: u64, ends: Vec<u64>) -> Task {
    Task::Discard { job: TransferJob::Discard { id, path: None }, ends }
}

/// Waits until the helper of `token` did its job.
#[cfg(unix)]
fn wait_until_done(dir: &TempDir, token: u64) {
    let until = std::time::Instant::now() + super::super::fakes::DEADLINE;
    while !dir.join(format!("done-{token}")).exists() {
        assert!(std::time::Instant::now() < until, "{token} was never done");
        std::thread::yield_now();
    }
}

/// The UI exits: every removal that waits is done though no one collects the one before it, but
/// the one of the import that is ended, which the next start of Ferrum finishes or undoes.
#[cfg(unix)]
#[test]
fn an_exit_starts_every_removal_but_that_of_the_import_it_ends() {
    let dir = TempDir::new("leaving").unwrap();
    let mut picker = discarding_helper(&dir);
    let import = TransferJob::Import {
        id: 7,
        mode: ferrum_project::transfer::ImportMode::Merge,
        roots: Vec::new(),
    };
    assert_eq!(picker.start(1, &Task::Transfer(import)), []);
    for (token, id) in [(2, 7), (3, 8), (4, 9)] {
        assert_eq!(picker.start(token, &discard(id, Vec::new())), []);
    }
    picker.leave();
    wait_until_done(&dir, 3);
    wait_until_done(&dir, 4);
    assert!(picker.discards.is_empty() && picker.running.is_none(), "the import ended");
    assert!(!dir.join("done-2").exists());
}

/// One under way is left to end by itself.
#[cfg(unix)]
#[test]
fn an_exit_leaves_a_running_removal() {
    let dir = TempDir::new("leaving-one").unwrap();
    let mut picker = discarding_helper(&dir);
    assert_eq!(picker.start(1, &discard(7, Vec::new())), []);
    picker.leave();
    wait_until_done(&dir, 1);
}
