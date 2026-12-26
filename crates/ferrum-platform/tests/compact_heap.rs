//! `use_compact_system_heap` in a process of its own, which has one thread as `ferrum` has at the
//! start of `main` (so no libtest here): it starts over at most once, and the environment stays.

#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stdout, reason = "test code")]

#[path = "support/protocol.rs"]
mod protocol;

#[cfg(target_os = "macos")]
mod mac {
    #![allow(unsafe_code, reason = "test code: the environment as the system has it")]

    use std::ffi::{CStr, CString, c_char};
    use std::io::{BufRead as _, BufReader};
    use std::path::Path;
    use std::process::{Command, Stdio};

    use ferrum_platform::memory::use_compact_system_heap;

    use super::protocol::Test;

    const SETTING: &str = "MallocSpaceEfficient";
    const MARK: &str = "--second-start";
    /// The argument of the child, before its case.
    const CHILD: &str = "child";
    /// Starts after which the parent ends the child: a failure must not go on for ever.
    const CAP: usize = 5;

    /// The environment, entry after entry, as the C library has it.
    fn environment() -> Vec<CString> {
        let mut entries = Vec::new();
        // SAFETY: `_NSGetEnviron` points to the null-terminated array of the C strings of the
        // environment, and this process has no other thread that could change them.
        unsafe {
            let mut entry = *libc::_NSGetEnviron();
            while !(*entry).is_null() {
                entries.push(CStr::from_ptr(*entry).to_owned());
                entry = entry.add(1);
            }
        }
        entries
    }

    /// Repeated, without `=`, without a name and not UTF-8, in no order.
    fn odd_environment() -> Vec<CString> {
        let entries: [&[u8]; 7] =
            [b"Z=1", b"TWICE=first", b"TWICE=second", b"NO_EQUALS", b"=no name", b"B=\xff", b"A="];
        entries.map(|entry| CString::new(entry).unwrap()).into()
    }

    /// The program that starts over: tells each start and, past the call, its environment.
    pub(crate) fn child(args: &[String]) {
        let is_marked = args.iter().any(|arg| arg == MARK);
        println!("start {} {is_marked}", std::process::id());
        match args.last().unwrap().as_str() {
            // SAFETY: this process has one thread.
            "lost" => unsafe { std::env::remove_var(SETTING) },
            "odd" if !is_marked => {
                // The system adds a variable of its own at each start when it is not there.
                let system =
                    environment().into_iter().filter(|entry| entry.as_bytes().starts_with(b"_"));
                let entries = odd_environment().into_iter().chain(system).map(CString::into_raw);
                let entries: Vec<*mut c_char> = entries.chain([std::ptr::null_mut()]).collect();
                // SAFETY: a null-terminated array of C strings; none is ever freed.
                unsafe { *libc::_NSGetEnviron() = entries.leak().as_mut_ptr() };
                println!("before {:?}", environment());
            }
            "gone" => std::fs::remove_file(std::env::current_exe().unwrap()).unwrap(),
            "threads" => std::thread::spawn(|| {}).join().unwrap(),
            _ => {}
        }
        use_compact_system_heap(MARK, is_marked);
        println!("past {:?}", environment());
    }

    /// What the child of `case`, started from `program`, tells: whether each start was marked, and
    /// the environment past the call (empty when it never came there).
    fn told(program: &Path, case: &str, setting: Option<&str>) -> (Vec<bool>, String) {
        let (starts, _, past) = all_told(program, case, setting);
        (starts, past)
    }

    /// As [`told`], with the environment that the child of `odd` gave itself in the middle.
    fn all_told(program: &Path, case: &str, setting: Option<&str>) -> (Vec<bool>, String, String) {
        let mut command = Command::new(program);
        command.args([CHILD, case]).env_remove(SETTING).stdout(Stdio::piped());
        command.envs(setting.map(|value| (SETTING, value)));
        let mut child = command.spawn().unwrap();
        let id = child.id().to_string();
        let (mut starts, mut before, mut past) = (Vec::new(), String::new(), String::new());
        for line in BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap) {
            if let Some(start) = line.strip_prefix("start ") {
                let (own, is_marked) = start.split_once(' ').unwrap();
                assert_eq!(own, id, "the same process");
                starts.push(is_marked == "true");
            } else if let Some(line) = line.strip_prefix("before ") {
                line.clone_into(&mut before);
            } else if let Some(line) = line.strip_prefix("past ") {
                line.clone_into(&mut past);
            }
            if starts.len() == CAP {
                break;
            }
        }
        let _ended = child.kill(); // an error: it ended by itself
        child.wait().unwrap();
        (starts, before, past)
    }

    fn own() -> std::path::PathBuf {
        std::env::current_exe().unwrap()
    }

    fn it_starts_over_once_and_removes_the_setting() {
        let (starts, past) = told(&own(), "plain", None);
        assert_eq!(starts, [false, true]);
        assert!(!past.is_empty() && !past.contains(SETTING), "{past}");
    }

    /// Something in the process, or between the two starts, takes the setting away.
    fn a_lost_setting_does_not_make_it_start_over_again() {
        let (starts, past) = told(&own(), "lost", None);
        assert_eq!(starts, [false, true]);
        assert!(!past.is_empty(), "it goes on");
    }

    fn a_setting_that_is_there_is_kept_from_the_children() {
        for value in ["1", "0"] {
            let (starts, past) = told(&own(), "plain", Some(value));
            assert_eq!(starts, [false]);
            assert!(!past.is_empty() && !past.contains(SETTING), "{past}");
        }
    }

    fn the_environment_stays_as_it_was() {
        let (starts, before, past) = all_told(&own(), "odd", None);
        assert_eq!(starts, [false, true]);
        assert!(before.contains("TWICE=first") && before.contains("NO_EQUALS"), "{before}");
        assert_eq!(past, before);
    }

    fn a_program_that_is_gone_goes_on() {
        let copy = std::env::temp_dir().join(format!("ferrum-heap-{}", std::process::id()));
        std::fs::copy(own(), &copy).unwrap();
        let (starts, past) = told(&copy, "gone", None);
        assert_eq!(starts, [false]);
        assert!(!past.is_empty() && !past.contains(SETTING), "{past}");
    }

    fn a_process_that_had_threads_is_left_as_it_is() {
        for value in [None, Some("1")] {
            let (starts, past) = told(&own(), "threads", value);
            assert_eq!(starts, [false]);
            assert_eq!(past.contains(SETTING), value.is_some(), "{past}");
        }
    }

    pub(crate) const TESTS: &[Test] = &[
        (
            "it_starts_over_once_and_removes_the_setting",
            it_starts_over_once_and_removes_the_setting,
        ),
        (
            "a_lost_setting_does_not_make_it_start_over_again",
            a_lost_setting_does_not_make_it_start_over_again,
        ),
        (
            "a_setting_that_is_there_is_kept_from_the_children",
            a_setting_that_is_there_is_kept_from_the_children,
        ),
        ("the_environment_stays_as_it_was", the_environment_stays_as_it_was),
        ("a_program_that_is_gone_goes_on", a_program_that_is_gone_goes_on),
        (
            "a_process_that_had_threads_is_left_as_it_is",
            a_process_that_had_threads_is_left_as_it_is,
        ),
    ];

    /// The arguments of the child, when this is one.
    pub(crate) fn child_args() -> Option<Vec<String>> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        args.iter().any(|arg| arg == CHILD).then_some(args)
    }
}

#[cfg(target_os = "macos")]
fn main() {
    match mac::child_args() {
        Some(args) => mac::child(&args),
        None => protocol::run(mac::TESTS),
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    protocol::run(&[]);
}
