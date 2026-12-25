//! What another process did, read without `unsafe` and without waking it: how often its threads
//! were scheduled and its CPU time (`NFR-PERF-06`). A process that sleeps changes neither.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    unreachable_pub,
    reason = "test support"
)]

use std::time::Duration;

/// Totals since the process started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Activity {
    /// Context switches of all its threads: every wake-up is one.
    pub switches: u64,
    /// CPU time of all its threads.
    pub cpu: Duration,
}

/// `top`'s totals: the switches, and the time as `[hours:]minutes:seconds.hundredths`.
#[cfg(target_os = "macos")]
pub fn activity(pid: u32) -> Activity {
    let output = std::process::Command::new("top")
        .args(["-l", "1", "-pid", &pid.to_string(), "-stats", "csw,time"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    let last = text.lines().last().expect("top printed nothing");
    let (switches, time) = last.trim().split_once(char::is_whitespace).expect("two columns");
    let switches = switches.parse().unwrap_or_else(|_| panic!("top has no process {pid}: {last}"));
    let cpu = time.trim().split(':').fold(0.0, |sum, part| {
        sum * 60.0 + part.parse::<f64>().unwrap_or_else(|_| panic!("top's time: {time}"))
    });
    Activity { switches, cpu: Duration::from_secs_f64(cpu) }
}

/// The kernel's counts of every thread: a thread that ended or began changes them too.
#[cfg(target_os = "linux")]
pub fn activity(pid: u32) -> Activity {
    let (mut switches, mut nanos) = (0, 0);
    for task in std::fs::read_dir(format!("/proc/{pid}/task")).unwrap() {
        let task = task.unwrap().path();
        let status = std::fs::read_to_string(task.join("status")).unwrap();
        switches += status
            .lines()
            .filter_map(|line| line.split_once("ctxt_switches:")?.1.trim().parse::<u64>().ok())
            .sum::<u64>();
        // The first number is the time on a CPU.
        let schedule = std::fs::read_to_string(task.join("schedstat")).unwrap();
        nanos += schedule.split(' ').next().unwrap().parse::<u64>().unwrap();
    }
    Activity { switches, cpu: Duration::from_nanos(nanos) }
}

/// The raw performance counters of every thread, which are totals, and the process's time in
/// units of 100 ns.
#[cfg(windows)]
pub fn activity(pid: u32) -> Activity {
    let script = format!(
        "$t = Get-CimInstance Win32_PerfRawData_PerfProc_Thread -Filter 'IDProcess={pid}'; \
         ($t | Measure-Object -Sum ContextSwitchesPersec).Sum; \
         (Get-Process -Id {pid}).TotalProcessorTime.Ticks"
    );
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    let mut numbers = text.split_whitespace().map(|word| word.parse::<u64>().unwrap());
    let (switches, ticks) = (numbers.next().unwrap(), numbers.next().unwrap());
    assert!(switches > 0, "the counters have no process {pid}");
    Activity { switches, cpu: Duration::from_nanos(ticks * 100) }
}
