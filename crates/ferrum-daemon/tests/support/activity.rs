//! What another process did, read without `unsafe` and without waking it: how often its threads
//! were scheduled and its CPU time (`NFR-PERF-06`). A process that sleeps changes neither.
//!
//! Windows makes threads of its own in every process: the pool of `ntdll` and the workers of COM.
//! They are told apart by the address a thread started at, which lies in one of those two DLLs.
//! Every other thread is Ferrum's, also one that nothing is known about. The code of Ferrum that runs
//! in the pool cannot be told from the system's: it has none, and must not set a timer there.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    unreachable_pub,
    reason = "test support"
)]

use std::collections::BTreeMap;
use std::time::Duration;

/// Who made a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Maker {
    Ferrum,
    #[allow(dead_code, reason = "only Windows tells them")]
    System,
}

/// Totals since the process started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// The context switches of each thread, every wake-up being one; on macOS, which tells the sum
    /// only, of all of them as one.
    pub threads: BTreeMap<u32, (Maker, u64)>,
    /// CPU time of all its threads.
    pub cpu: Duration,
}

impl Activity {
    /// How often the threads of `maker` woke since `before`. One that began or ended did, too.
    pub fn wakes_since(&self, before: &Self, maker: Maker) -> u64 {
        let ended = before.threads.iter().filter(|(id, _)| !self.threads.contains_key(id));
        let ended = ended.filter(|(_, thread)| thread.0 == maker).count() as u64;
        let of_maker = self.threads.iter().filter(|(_, thread)| thread.0 == maker);
        let woke = of_maker.map(|(id, &(_, now))| match before.threads.get(id) {
            Some(&(_, before)) => now.abs_diff(before),
            None => now.max(1),
        });
        ended + woke.sum::<u64>()
    }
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
    let threads = BTreeMap::from([(0, (Maker::Ferrum, switches))]);
    Activity { threads, cpu: Duration::from_secs_f64(cpu) }
}

/// The kernel's counts of every thread: a thread that ended or began changes them too.
#[cfg(target_os = "linux")]
pub fn activity(pid: u32) -> Activity {
    let (mut threads, mut nanos) = (BTreeMap::new(), 0);
    for task in std::fs::read_dir(format!("/proc/{pid}/task")).unwrap() {
        let task = task.unwrap();
        let id = task.file_name().to_str().unwrap().parse().unwrap();
        let task = task.path();
        let status = std::fs::read_to_string(task.join("status")).unwrap();
        let switches = status
            .lines()
            .filter_map(|line| line.split_once("ctxt_switches:")?.1.trim().parse::<u64>().ok())
            .sum::<u64>();
        threads.insert(id, (Maker::Ferrum, switches));
        // The first number is the time on a CPU.
        let schedule = std::fs::read_to_string(task.join("schedstat")).unwrap();
        nanos += schedule.split(' ').next().unwrap().parse::<u64>().unwrap();
    }
    Activity { threads, cpu: Duration::from_nanos(nanos) }
}

/// Prints the process's time in units of 100 ns, then each thread: its number, its switches and
/// where it started, or 0.
#[cfg(windows)]
const LOOK: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Win -Name Api -MemberDefinition @'
[DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
[DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
[DllImport("ntdll.dll")] static extern int NtQueryInformationThread(
    IntPtr thread, int what, out IntPtr value, int size, IntPtr written);
public static long Start(uint id) {
    IntPtr thread = OpenThread(0x40, false, id), start = IntPtr.Zero;
    if (thread == IntPtr.Zero) return 0;
    if (NtQueryInformationThread(thread, 9, out start, IntPtr.Size, IntPtr.Zero) != 0)
        start = IntPtr.Zero;
    CloseHandle(thread);
    return start.ToInt64();
}
'@
$process = Get-Process -Id <pid>
$pools = $process.Modules | Where-Object { 'ntdll.dll', 'combase.dll' -contains $_.ModuleName }
$process.TotalProcessorTime.Ticks
Get-CimInstance Win32_PerfRawData_PerfProc_Thread -Filter 'IDProcess=<pid>' | ForEach-Object {
    $start = [Win.Api]::Start($_.IDThread)
    $pool = $pools | Where-Object {
        $first = $_.BaseAddress.ToInt64()
        $start -ge $first -and $start -lt $first + $_.ModuleMemorySize
    }
    '{0} {1} {2}' -f $_.IDThread, $_.ContextSwitchesPersec, [int][bool]$pool
}
"#;

/// The raw performance counters of every thread, which are totals, and the process's time.
#[cfg(windows)]
pub fn activity(pid: u32) -> Activity {
    let output = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &LOOK.replace("<pid>", &pid.to_string()),
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    let ticks = lines.next().and_then(|line| line.trim().parse::<u64>().ok());
    let ticks =
        ticks.unwrap_or_else(|| panic!("no look: {}", String::from_utf8_lossy(&output.stderr)));
    let thread = |line: &str| {
        let mut numbers = line.split_whitespace().map(|word| word.parse::<u64>().unwrap());
        let mut next = || numbers.next().unwrap();
        let (id, switches, is_pool) = (next(), next(), next() == 1);
        let maker = if is_pool { Maker::System } else { Maker::Ferrum };
        (u32::try_from(id).unwrap(), (maker, switches))
    };
    let threads: BTreeMap<_, _> = lines.map(thread).collect();
    assert!(!threads.is_empty(), "the counters have no process {pid}");
    Activity { threads, cpu: Duration::from_nanos(ticks * 100) }
}
