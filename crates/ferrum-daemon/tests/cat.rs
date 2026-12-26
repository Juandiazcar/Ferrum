//! `cargo xtask alacritty` (`docs/03` §4, informational): the wall time of `cat` of a 100 MB file
//! in the window of the real `ferrum` and in Alacritty's, on the same machine. The goal is at most
//! 1.5 times Alacritty's; nothing fails when it is missed.
//!
//! Both terminals run the same function ([`time_cat`]) on their tty, so the time is from the start
//! of `cat` to its end: the terminal has then taken all but what fits in the tty's buffer. The
//! windows open in turn, each with a new process and an empty history of 10 000 lines, the
//! default of both.

#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    reason = "test code; the measurement is printed for xtask"
)]

#[path = "../../../fixtures/output/output.rs"]
mod fixture;
#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/ui_process.rs"]
mod ui_process;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use harness::{Guard, Home, kill};
use ui_process::{start_ui, ui_executable, wait_for_ui_session, wait_ui_exit, write_script};

const FILE_BYTES: usize = 100_000_000;
const ROUNDS: usize = 5;
/// One terminal's turn; a slow one takes a few seconds.
const RUN_DEADLINE: Duration = Duration::from_secs(120);
/// The reference window's grid (`docs/03` §1).
const GRID: [&str; 4] = ["-o", "window.dimensions.columns=200", "-o", "window.dimensions.lines=55"];
/// The file and where its time goes, for the child of Alacritty.
const FILE_VAR: &str = "FERRUM_CAT_FILE";
const REPORT_VAR: &str = "FERRUM_CAT_REPORT";

/// The child of both terminals; ignored when run directly.
#[test]
#[ignore = "the child of the cat measurement, started by the terminals"]
fn helper_child() {
    if let (Some(file), Some(report)) = (std::env::var_os(FILE_VAR), std::env::var_os(REPORT_VAR)) {
        time_cat(Path::new(&file), Path::new(&report)).unwrap();
        return;
    }
    helper::run_if_child_with(|line, out| {
        let (file, report) = line.strip_prefix("cat ")?.split_once(' ')?;
        let timed = time_cat(Path::new(file), Path::new(report));
        Some(timed.and_then(|()| writeln!(out, "\r\nCAT-DONE")))
    });
}

/// Runs `cat file` on this process's tty and writes its microseconds to `report`.
fn time_cat(file: &Path, report: &Path) -> std::io::Result<()> {
    let start = Instant::now();
    let status = Command::new("cat").arg(file).status()?;
    let took = start.elapsed();
    assert!(status.success(), "cat failed");
    std::fs::write(report, took.as_micros().to_string())
}

fn read_time(report: &Path) -> f64 {
    let micros: u64 = std::fs::read_to_string(report).expect("cat ran").parse().unwrap();
    std::fs::remove_file(report).unwrap(); // the next one is not this one
    Duration::from_micros(micros).as_secs_f64()
}

fn in_ferrum(file: &Path) -> f64 {
    let home = Home::new("cat");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let steps = ["quick-terminal", "wait-text CAT-DONE", "quit"].map(str::to_owned);
    let script = write_script(&home, &steps);
    let mut ui = start_ui(&ui_executable(), &home, &home.run_dir(), &script);
    let (_, session) = wait_for_ui_session(&mut client);
    let report = home.dir("cat-time.txt");
    client.type_line(session, &format!("cat {} {}", file.display(), report.display()));
    wait_ui_exit(&mut ui, &home, RUN_DEADLINE);
    kill(&mut daemon);
    read_time(&report)
}

/// Without the user's settings of Alacritty, and the default ones for the rest.
fn in_alacritty(alacritty: &Path, file: &Path, dir: &Path) -> f64 {
    let (config, report) = (dir.join("alacritty.toml"), dir.join("alacritty-time.txt"));
    std::fs::write(&config, "").unwrap();
    let child = Command::new(alacritty)
        .arg("--config-file")
        .arg(&config)
        .args(GRID)
        .arg("-e")
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", "helper_child", "--ignored", "--nocapture"])
        .env(FILE_VAR, file)
        .env(REPORT_VAR, &report)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut window = Guard(child);
    let mut stdout = window.stdout.take().unwrap();
    let (done, ended) = sync_channel(1);
    std::thread::spawn(move || {
        let _drained = std::io::copy(&mut stdout, &mut std::io::sink());
        let _sent = done.send(());
    });
    ended.recv_timeout(RUN_DEADLINE).expect("Alacritty did not end in time");
    read_time(&report)
}

fn write_file(path: &Path) {
    let (rows, _) = fixture::Fixture::rows(1, fixture::Profile::Mixed, 200, 12_000);
    let mut block = Vec::new();
    fixture::stream::write_rows(&rows, &mut block).unwrap();
    let mut bytes = block.repeat(FILE_BYTES.div_ceil(block.len()));
    bytes.truncate(FILE_BYTES);
    std::fs::write(path, bytes).unwrap();
}

#[test]
#[ignore = "the comparison with Alacritty run by cargo xtask alacritty"]
fn cat_of_100_mb_beside_alacritty() {
    let alacritty = PathBuf::from(std::env::var_os("FERRUM_TEST_ALACRITTY").expect("xtask"));
    let home = Home::new("catfile");
    let file = home.dir("file.txt");
    write_file(&file);
    let (mut ours, mut theirs) = (Vec::new(), Vec::new());
    for round in 0..ROUNDS {
        // In turn, so neither is always the first.
        if round % 2 == 0 {
            ours.push(in_ferrum(&file));
            theirs.push(in_alacritty(&alacritty, &file, home.root.path()));
        } else {
            theirs.push(in_alacritty(&alacritty, &file, home.root.path()));
            ours.push(in_ferrum(&file));
        }
    }
    ours.sort_by(f64::total_cmp);
    theirs.sort_by(f64::total_cmp);
    println!("CAT seconds for {FILE_BYTES} bytes: ferrum {ours:.2?}, alacritty {theirs:.2?}");
    let ratio = ours[ROUNDS / 2] / theirs[ROUNDS / 2];
    println!("CAT median ratio ferrum / alacritty {ratio:.2} (goal at most 1.5, not a gate)");
}
