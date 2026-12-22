//! `ferrum --transfer` as the UI starts it: the job on the standard input, the outcome on the
//! standard output, the files in the directories the `FERRUM_*_DIR` variables name.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::io::Write as _;
use std::process::{Command, Stdio};

use ferrum_testkit::temp::TempDir;

#[test]
fn the_helper_does_the_job_it_is_given() {
    let home = TempDir::new("helper").unwrap();
    std::fs::create_dir(home.join("config")).unwrap();
    std::fs::write(home.join("config").join("settings.toml"), "schema_version = 1\n").unwrap();
    let archive = home.join("all.ferrum");
    let job = format!(
        "schema_version = 1\n[body.Export]\nid = 1\npath = '{}'\nparts = [\"Settings\"]\n",
        archive.display()
    );
    let run = |input: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ferrum"))
            .args(["--transfer", "7"])
            .env("FERRUM_CONFIG_DIR", home.join("config"))
            .env("FERRUM_DATA_DIR", home.join("data"))
            .env("FERRUM_STATE_DIR", home.join("state"))
            .env("FERRUM_RUNTIME_DIR", home.join("run"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let output = child.wait_with_output().unwrap();
        (output.status.success(), String::from_utf8(output.stdout).unwrap())
    };
    let (succeeded, outcome) = run(&job);
    assert!(succeeded && outcome.contains("[body.Exported]"), "{outcome}");
    assert!(archive.is_file());
    let (succeeded, outcome) = run("not a job");
    assert!(!succeeded && outcome.is_empty(), "{outcome}");
}
