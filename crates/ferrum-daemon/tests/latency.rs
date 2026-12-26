//! `cargo xtask latency` (`NFR-PERF-01`, `AC-PERF-01`): keystroke to frame-ready on the app's
//! real path (`docs/03` §4: "write byte to fake PTY echo, time until renderer reports frame
//! ready").
//!
//! The real `ferrum` (release, `FERRUM_TEST_FERRUM`) runs against a real `ferrumd` (release,
//! `FERRUM_TEST_FERRUMD`) at the reference window (`docs/03` §1, 1440×900). The daemon is
//! started with `ECHO_PTY_VAR`, so its session is the fake PTY echo (`ferrum_daemon::echo_pty`):
//! no kernel PTY and no child, each written byte comes back as output inside the daemon (the same
//! on the three OS). The UI's test script times each keystroke (`latency` step, `ferrum-app`
//! `script.rs`): from the key event, through the keymap, the encoding, the `Input` frame written
//! on the main thread, the daemon writing the fake PTY, the echo parsed and sent as damage, the
//! IPC thread and the event-loop proxy, to the frame with the echo painted into the window
//! buffer (frame-ready, without scan-out). Keys are typed 40 ms apart, as a person types, so each echo is its own frame.
//! The app does not sleep while a timed key waits, as it does for a user's: the number is for
//! comparing revisions and leaves out that wake-up (`ferrum-app` `script.rs`).
//!
//! The test prints the `LATENCY` line and writes `p50_us`/`p99_us` and every timed key
//! (`samples_us`) to `FERRUM_LATENCY_REPORT`;
//! `xtask latency` holds the verdict (absolute limits, and the comparison with another revision
//! of `docs/08` §8).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    reason = "test code; the measurement is printed for xtask"
)]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/ui_process.rs"]
mod ui_process;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use ferrum_daemon::echo_pty::ECHO_PTY_VAR;
use harness::{Guard, Home};
use ui_process::{start_ui, times_in_view, ui_executable, wait_ui_exit, write_script};

/// Keystrokes timed, and keystrokes typed before them (glyphs cached, buffers grown).
const KEYS: usize = 300;
const WARM_UP_KEYS: usize = 20;
/// The UI types a timed key every 40 ms (`ferrum-app` `script::TYPING_INTERVAL`), each taking
/// a few ms at most: the whole script ends well within this.
const RUN_DEADLINE: Duration = Duration::from_secs(180);
/// The report file `xtask` reads (`p50_us`, `p99_us`, `samples_us`).
const REPORT_VAR: &str = "FERRUM_LATENCY_REPORT";

/// The UI's script: the warm-up keys (the first waits for the session), then the timed keys,
/// then quit. The keys stay on one
/// line (the echo wraps past the grid's width, as typing does); the timed step's first key comes
/// a typing interval after the warm-up's last echo, like every other timed key, since the
/// `latency` step's pacing carries over from one step to the next.
fn ui_script(dir: &Path) -> (Vec<String>, PathBuf) {
    let (warm_up, timed) = (dir.join("latency-warm-up.txt"), dir.join("latency.txt"));
    let steps = vec![
        "quick-terminal".to_owned(),
        format!("latency {WARM_UP_KEYS} {}", warm_up.display()),
        format!("latency {KEYS} {}", timed.display()),
        "quit".to_owned(),
    ];
    (steps, timed)
}

/// The `percent` percentile of `sorted` (nearest rank).
fn percentile(sorted: &[u64], percent: usize) -> u64 {
    let index = (sorted.len() * percent).div_ceil(100).saturating_sub(1);
    sorted[index.min(sorted.len() - 1)]
}

#[test]
#[ignore = "the NFR-PERF-01 measurement run by cargo xtask latency"]
fn keystroke_to_frame_ready() {
    let home = Home::new("latency");
    let _daemon = start_echo_daemon(&home);
    // Connected for the whole run: the daemon is up before the UI starts, and has a client.
    let _client = home.connect();
    let (steps, timed) = ui_script(home.root.path());
    let script = write_script(&home, &steps);
    let mut ui = start_ui(&ui_executable(), &home, &home.run_dir(), &script);
    wait_ui_exit(&mut ui, &home, RUN_DEADLINE);
    let text = std::fs::read_to_string(&timed).unwrap();
    let mut micros = times_in_view(&text);
    assert_eq!(micros.len(), KEYS, "every timed key was reported");
    micros.sort_unstable();
    // A keystroke timed at 0 us was closed by a frame that painted nothing (its paint time is
    // older than the key): the run measured no echo for it, so it is not a measurement.
    assert!(micros[0] > 0, "a timed key ended on a frame that was not painted: {micros:?}");
    let (p50, p99, max) = (percentile(&micros, 50), percentile(&micros, 99), micros[KEYS - 1]);
    println!(
        "LATENCY keystroke to frame-ready (real ferrum + ferrumd, fake PTY echo) over {KEYS} keys: \
         p50 {:.3} ms, p99 {:.3} ms, max {:.3} ms",
        ms(p50),
        ms(p99),
        ms(max)
    );
    if let Some(report) = std::env::var_os(REPORT_VAR) {
        let samples: Vec<String> = micros.iter().map(u64::to_string).collect();
        let samples = samples.join(" ");
        std::fs::write(report, format!("p50_us {p50}\np99_us {p99}\nsamples_us {samples}\n"))
            .unwrap();
    }
}

/// `ferrumd` (`FERRUM_TEST_FERRUMD`) on `home`'s directories with every session on the fake PTY
/// echo; killed when the guard drops.
fn start_echo_daemon(home: &Home) -> Guard {
    let daemon = std::env::var_os("FERRUM_TEST_FERRUMD")
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_ferrumd")), PathBuf::from);
    let child = Command::new(daemon)
        .env(ferrum_platform::CONFIG_DIR_VAR, home.dir("config"))
        .env(ferrum_platform::DATA_DIR_VAR, home.dir("data"))
        .env(ferrum_platform::STATE_DIR_VAR, home.dir("state"))
        .env(ferrum_platform::RUNTIME_DIR_VAR, home.run_dir())
        .env(ECHO_PTY_VAR, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    Guard(child)
}

/// Microseconds as milliseconds.
fn ms(micros: u64) -> f64 {
    Duration::from_micros(micros).as_secs_f64() * 1_000.0
}
