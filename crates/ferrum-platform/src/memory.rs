//! Process memory: returning freed heap memory to the OS (`docs/03` §3 rule 7, NFR-MEM-03), and
//! reading a process's memory with the metric of `docs/03` §1 for the status bar's live memory
//! (`FR-UI-005`, `docs/11`: PSS on Linux, `phys_footprint` on macOS, Private Working Set on
//! Windows).
//!
//! After large operations the allocator keeps freed pages; an idle daemon gives them back.
//! Each OS uses its allocator's own call (ADR 0016): `malloc_trim(0)` for glibc on Linux,
//! `mi_collect(true)` for `mimalloc` on macOS, and `HeapCompact` for the process heap the system
//! allocator uses on Windows. [`ReleaseTimer`] tells the caller's event loop when.
//! `use_compact_system_heap` sets how the system's own allocator does it on macOS (ADR 0031).

#![allow(unsafe_code, reason = "docs/05 §4: allocator and process-memory calls, each with SAFETY")]

use std::io;
use std::time::{Duration, Instant};

/// Least time between two returns of what large operations freed (`docs/03` §3 rule 7), and the
/// most that a return waits for work that goes on: a call walks the allocator's heaps.
const RELEASE_INTERVAL: Duration = Duration::from_secs(30);
/// Least time between any return and the one after a session closed: rule 7 limits every
/// `malloc_trim`, and no other call.
const CLOSE_INTERVAL: Duration =
    if cfg!(target_os = "linux") { RELEASE_INTERVAL } else { Duration::ZERO };
/// How long after the last large operation, or the first closed session, memory goes back: longer
/// than the pauses within one (a burst of output, a drag that resizes).
const QUIET: Duration = Duration::from_secs(1);

/// When an event loop gives freed memory back: once after large work, and nothing is armed until
/// the next, so an idle process has no wake-ups (`NFR-PERF-06`).
#[derive(Debug, Default)]
pub struct ReleaseTimer {
    has_worked: bool,
    has_closed: bool,
    /// When the first large operation since the last return ended.
    working_since: Option<Instant>,
    work_due: Option<Instant>,
    close_due: Option<Instant>,
    released: Option<Instant>,
}

impl ReleaseTimer {
    /// A large operation ended, at the time the loop next asks [`start`](Self::start): for work
    /// that must not stop for a clock.
    pub fn work_ended(&mut self) {
        self.has_worked = true;
    }

    /// A session closed, at the time the loop next asks [`start`](Self::start).
    pub fn session_closed(&mut self) {
        self.has_closed = true;
    }

    /// A large operation ended at `now`: what it freed goes back once the work pauses, and after
    /// `RELEASE_INTERVAL` also when it does not.
    pub fn worked(&mut self, now: Instant) {
        let latest = *self.working_since.get_or_insert(now) + RELEASE_INTERVAL;
        self.work_due = self.after(RELEASE_INTERVAL, latest.min(now + QUIET));
    }

    /// `quiet`, or later when `interval` has not passed since the last release.
    fn after(&self, interval: Duration, quiet: Instant) -> Option<Instant> {
        self.released.map(|at| at + interval).into_iter().chain([quiet]).max()
    }

    /// When memory is to be given back; `None` when nothing was freed since the last time.
    pub fn deadline(&self) -> Option<Instant> {
        self.work_due.into_iter().chain(self.close_due).min()
    }

    /// Whether memory is to be given back at `now`, which it is then taken to be.
    pub fn take_due(&mut self, now: Instant) -> bool {
        let is_due = self.start(now);
        if is_due {
            self.finish(now);
        }
        is_due
    }

    /// Whether memory is to be given back at `now`. Until [`finish`](Self::finish) says that it
    /// was, it is due again after `QUIET`.
    pub fn start(&mut self, now: Instant) -> bool {
        if std::mem::take(&mut self.has_worked) {
            self.worked(now);
        }
        if std::mem::take(&mut self.has_closed) && self.close_due.is_none() {
            self.close_due = self.after(CLOSE_INTERVAL, now + QUIET);
        }
        let is_due = self.deadline().is_some_and(|at| at <= now);
        if is_due {
            (self.work_due, self.close_due) = (None, Some(now + QUIET));
        }
        is_due
    }

    /// Memory was given back at `now`.
    pub fn finish(&mut self, now: Instant) {
        (self.working_since, self.work_due, self.close_due) = (None, None, None);
        self.released = Some(now);
    }
}

/// Gives freed heap memory back to the OS.
pub trait MemoryRelease: Send {
    /// Releases what the allocator can; never fails (a call that frees nothing is harmless).
    fn release(&self);
}

/// The allocator of this process (ADR 0016).
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemMemory;

impl MemoryRelease for SystemMemory {
    fn release(&self) {
        release_free_memory();
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn release_free_memory() {
    // SAFETY: `malloc_trim` only walks glibc's own arenas; 0 keeps no extra padding. Its result
    // (whether memory was released) needs no handling.
    let _released = unsafe { libc::malloc_trim(0) };
}

#[cfg(target_os = "macos")]
fn release_free_memory() {
    // SAFETY: `mi_collect` only walks mimalloc's own heaps; `true` also returns abandoned pages.
    unsafe { libmimalloc_sys::mi_collect(true) };
}

/// The environment variable that sets the mode of macOS's allocator (ADR 0031).
#[cfg(target_os = "macos")]
pub(crate) const SYSTEM_HEAP_SETTING: &str = "MallocSpaceEfficient";

/// Has macOS's allocator, which `AppKit` uses (the Rust code has its own, ADR 0016), offer the
/// pages it frees to the system: without it an active window counts 4 to 5 MB of free memory
/// (ADR 0031).
///
/// The allocator reads its settings only when a process starts, so this process starts over, as the
/// same program with the same id and environment, and `mark` before its own arguments. The caller
/// gives in `is_marked` whether `mark` was there: such a start never starts over, whatever became
/// of the setting. `mark` must not reach another program that calls this.
///
/// A process that ever had a second thread is left as it is, with its environment: changing that is
/// safe on one thread only. For the start of `main`, whose process then has just one.
#[cfg(target_os = "macos")]
pub fn use_compact_system_heap(mark: &str, is_marked: bool) {
    use std::os::unix::process::CommandExt as _;
    const SETTING: &str = SYSTEM_HEAP_SETTING;
    unsafe extern "C" {
        /// `pthread.h`: not 0 once the process has made a thread, one of `libdispatch` included.
        safe fn pthread_is_threaded_np() -> std::ffi::c_int;
    }
    if pthread_is_threaded_np() != 0 {
        return;
    }
    // The setting is for this process alone: the programs it starts must not inherit it.
    let remove = || {
        // SAFETY: nothing else reads or writes the environment meanwhile: this thread is the only
        // one (checked above), and nothing between the check and here makes another.
        unsafe { std::env::remove_var(SETTING) };
    };
    let is_set = std::env::var_os(SETTING).is_some();
    if is_set {
        remove();
    }
    if is_set || is_marked {
        return;
    }
    // Without the path of the program there is nothing to start: only the memory stays higher.
    let Ok(program) = std::env::current_exe() else { return };
    let mut args = std::env::args_os();
    let mut command = std::process::Command::new(program);
    command.arg0(args.next().unwrap_or_default()).arg(mark).args(args);
    // Set here and not on `command`, which would drop repeated and malformed variables.
    // SAFETY: as in `remove`.
    unsafe { std::env::set_var(SETTING, "1") };
    // Returns only when it could not start over: the window then only takes more memory.
    let _error = crate::launch::become_program(command);
    remove();
}

#[cfg(windows)]
fn release_free_memory() {
    use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapCompact};
    // SAFETY: the process heap handle is valid for the life of the process; compacting it only
    // coalesces and decommits free blocks. The returned size needs no handling.
    let _largest = unsafe { HeapCompact(GetProcessHeap(), 0) };
}

/// Smallest block that glibc maps apart from its heap: the largest value with which nine closed
/// sessions give back 70 % (`AC-MEM-03`, ADR 0016). Sealed chunks of history take about 38 KB.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const APART_BYTES: libc::c_int = 32 * 1_024;

/// Has the allocator give a large block back to the OS as soon as it is freed, so that the memory
/// of a closed session waits for no `malloc_trim` (`docs/03` §3 rule 7). glibc maps blocks from
/// 128 KiB by default, and raises that limit by itself. The other systems need nothing: their
/// release has no limit. For the start of a process, before it allocates much.
pub fn map_large_blocks_apart() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: `mallopt` asks nothing of its caller (glibc 2.39, `malloc/malloc.c`): it sets the
    // allocator up if nothing has, takes the lock of the main arena, merges the free small blocks
    // there and stores the number. No block in use is touched.
    if unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, APART_BYTES) } == 0 {
        tracing::warn!("glibc refused the mmap threshold; freed memory goes back later");
    }
}

/// The memory of process `pid` in bytes with the metric of `docs/03` §1: `Pss` of
/// `/proc/<pid>/smaps_rollup` on Linux, `ri_phys_footprint` of `proc_pid_rusage` on macOS, the
/// private working set on Windows (`K32GetProcessMemoryInfo`, or PDH's `Working Set - Private`
/// on builds before 20348). The process must belong to the current user. It reads a small file
/// or makes system calls (a PDH query on older Windows), so callers keep it off the UI thread
/// (`docs/05` §5).
///
/// # Errors
/// The OS error, or [`io::ErrorKind::InvalidData`] for an unreadable `smaps_rollup`, or
/// [`io::ErrorKind::NotFound`] when PDH lists no such process.
pub fn process_memory(pid: u32) -> io::Result<u64> {
    process_memory_impl(pid)
}

/// Bytes in a KiB (`smaps_rollup` prints kB, which are KiB).
#[cfg(target_os = "linux")]
const KIB: u64 = 1_024;

#[cfg(target_os = "linux")]
fn process_memory_impl(pid: u32) -> io::Result<u64> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))?;
    let kib = text
        .lines()
        .find_map(|line| line.strip_prefix("Pss:"))
        .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no Pss in smaps_rollup"))?;
    Ok(kib.saturating_mul(KIB))
}

#[cfg(target_os = "macos")]
fn process_memory_impl(pid: u32) -> io::Result<u64> {
    let pid = libc::c_int::try_from(pid).map_err(|_| io::Error::other("pid out of range"))?;
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: `info` is a writable `rusage_info_v2`, the structure `RUSAGE_INFO_V2` asks the
    // kernel to fill; the pointer is valid for the whole call.
    let result =
        unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, info.as_mut_ptr().cast()) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: zero-initialized plain integers, filled by the successful call above.
    Ok(unsafe { info.assume_init() }.ri_phys_footprint)
}

#[cfg(windows)]
fn process_memory_impl(pid: u32) -> io::Result<u64> {
    match ex2_private_working_set(pid)? {
        Some(bytes) => Ok(bytes),
        None => pdh::private_working_set(pid),
    }
}

/// The `PrivateWorkingSetSize` of `PROCESS_MEMORY_COUNTERS_EX2`, or `None` on Windows builds
/// before 20348, which fill less (`cb`) or leave the field 0.
#[cfg(windows)]
fn ex2_private_working_set(pid: u32) -> io::Result<Option<u64>> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: plain call; a null result is checked below.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new process handle owned by nobody else.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let size = u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS_EX2>())
        .map_err(|_| io::Error::other("counter size"))?;
    let mut counters = std::mem::MaybeUninit::<PROCESS_MEMORY_COUNTERS_EX2>::zeroed();
    // SAFETY: `counters` is a writable `PROCESS_MEMORY_COUNTERS_EX2` of `size` bytes; the
    // function writes at most `cb` bytes into it; `process` stays open for the call.
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            process.as_raw_handle(),
            counters.as_mut_ptr().cast::<PROCESS_MEMORY_COUNTERS>(),
            size,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: zero-initialized plain integers, filled by the successful call above.
    let counters = unsafe { counters.assume_init() };
    if counters.cb < size || counters.PrivateWorkingSetSize == 0 {
        return Ok(None);
    }
    Ok(Some(u64::try_from(counters.PrivateWorkingSetSize).unwrap_or(u64::MAX)))
}

/// The private working set through PDH (`docs/11` §4), for Windows builds whose
/// `PROCESS_MEMORY_COUNTERS_EX2` lacks it. PDH names `Process` instances by image name (with
/// `#n` suffixes), so the instance of `pid` is the one whose `ID Process` counter is `pid`.
#[cfg(windows)]
mod pdh {
    use std::io;
    use windows_sys::Win32::System::Performance::{
        PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_HCOUNTER,
        PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
        PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    };

    /// The pid of every `Process` instance (English path: `PdhAddEnglishCounterW` also resolves
    /// it on localized Windows).
    const ID_PROCESS: &str = r"\Process(*)\ID Process";
    /// The private working set of every `Process` instance, in bytes.
    const WORKING_SET_PRIVATE: &str = r"\Process(*)\Working Set - Private";
    /// PDH's success status (`ERROR_SUCCESS`).
    const PDH_OK: u32 = 0;

    /// An open real-time PDH query, closed on drop.
    struct Query(PDH_HQUERY);

    impl Drop for Query {
        fn drop(&mut self) {
            // SAFETY: `self.0` is a query opened by `PdhOpenQueryW` and closed only here. A
            // failed close leaves nothing to undo.
            let _status = unsafe { PdhCloseQuery(self.0) };
        }
    }

    pub(super) fn private_working_set(pid: u32) -> io::Result<u64> {
        let query = open()?;
        let ids = add_counter(&query, ID_PROCESS)?;
        let private = add_counter(&query, WORKING_SET_PRIVATE)?;
        // SAFETY: `query` is open; both counters belong to it.
        check(unsafe { PdhCollectQueryData(query.0) })?;
        let ids = values(ids)?;
        let private = values(private)?;
        // One collection of one object: both arrays list the same instances in the same order.
        if ids.len() != private.len() {
            return Err(io::Error::other("PDH instance lists differ"));
        }
        let index = ids
            .iter()
            .position(|id| *id == Some(i64::from(pid)))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no PDH instance for pid"))?;
        private
            .get(index)
            .copied()
            .flatten()
            .and_then(|bytes| u64::try_from(bytes).ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no PDH value for pid"))
    }

    fn open() -> io::Result<Query> {
        let mut query: PDH_HQUERY = std::ptr::null_mut();
        // SAFETY: a null data source asks for real-time data; `query` is a writable handle slot.
        check(unsafe { PdhOpenQueryW(std::ptr::null(), 0, &raw mut query) })?;
        Ok(Query(query))
    }

    fn add_counter(query: &Query, path: &str) -> io::Result<PDH_HCOUNTER> {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut counter: PDH_HCOUNTER = std::ptr::null_mut();
        // SAFETY: `query` is open, `wide` is a NUL-terminated UTF-16 path that outlives the call,
        // and `counter` is a writable handle slot.
        check(unsafe { PdhAddEnglishCounterW(query.0, wide.as_ptr(), 0, &raw mut counter) })?;
        Ok(counter)
    }

    /// The value of each instance of a collected wildcard counter (`None` where PDH has none).
    fn values(counter: PDH_HCOUNTER) -> io::Result<Vec<Option<i64>>> {
        let (mut bytes, mut count) = (0_u32, 0_u32);
        // SAFETY: a null buffer with size 0 only asks for the needed size and item count.
        let status = unsafe {
            let null = std::ptr::null_mut();
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_LARGE,
                &raw mut bytes,
                &raw mut count,
                null,
            )
        };
        if status != PDH_MORE_DATA {
            return Err(pdh_error(status));
        }
        let item = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let slots = usize::try_from(bytes).map_err(io::Error::other)?.div_ceil(item);
        // Items first, then their names: a buffer of items keeps the alignment PDH needs.
        let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); slots];
        // SAFETY: `buffer` is writable for at least `bytes` bytes and aligned for the items.
        check(unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_LARGE,
                &raw mut bytes,
                &raw mut count,
                buffer.as_mut_ptr(),
            )
        })?;
        buffer.truncate(usize::try_from(count).map_err(io::Error::other)?);
        Ok(buffer.iter().map(large_value).collect())
    }

    fn large_value(item: &PDH_FMT_COUNTERVALUE_ITEM_W) -> Option<i64> {
        let value = &item.FmtValue;
        // SAFETY: `PDH_FMT_LARGE` asked PDH to fill the `largeValue` member; the buffer was zeroed, so it is
        // initialized even where the status is not valid.
        (value.CStatus == PDH_CSTATUS_VALID_DATA).then_some(unsafe { value.Anonymous.largeValue })
    }

    fn check(status: u32) -> io::Result<()> {
        if status == PDH_OK { Ok(()) } else { Err(pdh_error(status)) }
    }

    fn pdh_error(status: u32) -> io::Error {
        io::Error::other(format!("PDH status {status:#010x}"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The two readings are taken moments apart while other tests allocate.
        const TOLERANCE_DIVISOR: u64 = 4;

        #[test]
        fn pdh_reads_this_process_like_the_ex2_counters() {
            let own = std::process::id();
            let pdh = private_working_set(own).unwrap();
            assert!(pdh > 0);
            if let Some(ex2) = super::super::ex2_private_working_set(own).unwrap() {
                assert!(pdh.abs_diff(ex2) <= pdh.max(ex2) / TOLERANCE_DIVISOR, "{pdh} vs {ex2}");
            }
            assert_eq!(private_working_set(u32::MAX).unwrap_err().kind(), io::ErrorKind::NotFound);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_has_memory_and_a_missing_one_has_none() {
        let own = process_memory(std::process::id()).unwrap();
        let mut touched = vec![1_u8; 8 << 20];
        touched.iter_mut().step_by(4_096).for_each(|byte| *byte = 2);
        let after = process_memory(std::process::id()).unwrap();
        assert!(own > 0 && after > own, "{own} -> {after}");
        assert!(touched.len() > 1);
        assert!(process_memory(u32::MAX).is_err());
    }

    #[test]
    fn memory_goes_back_once_after_the_work_and_never_at_rest() {
        let start = Instant::now(); // a fake clock
        let mut timer = ReleaseTimer::default();
        assert_eq!(timer.deadline(), None);
        timer.worked(start);
        timer.worked(start + QUIET / 2);
        assert!(!timer.take_due(start + QUIET), "the work went on");
        let first = timer.deadline().unwrap();
        assert_eq!(first, start + QUIET / 2 + QUIET);
        assert!(timer.take_due(first));
        assert_eq!(timer.deadline(), None, "nothing armed at rest");
        timer.worked(first);
        assert_eq!(timer.deadline(), Some(first + RELEASE_INTERVAL), "not twice in an interval");
    }

    /// Whatever the pauses of work that never ends, memory goes back at about every interval.
    #[test]
    fn work_that_goes_on_does_not_put_the_release_off() {
        for pause in [20, 500, 900, 5_000, 20_000] {
            let (start, mut timer) = (Instant::now(), ReleaseTimer::default());
            let mut releases = 0;
            for step in 0..3_600_000 / pause {
                let now = start + Duration::from_millis(step * pause);
                releases += u32::from(timer.take_due(now));
                timer.worked(now);
            }
            assert!((60..=120).contains(&releases), "{releases} in an hour, every {pause} ms");
        }
    }

    #[test]
    fn a_closed_session_waits_for_no_work_and_no_other_session() {
        let start = Instant::now(); // a fake clock
        let mut timer = ReleaseTimer::default();
        timer.worked(start);
        timer.session_closed();
        assert!(!timer.start(start));
        timer.worked(start + QUIET / 2);
        timer.session_closed();
        assert!(!timer.start(start + QUIET / 2));
        assert!(timer.start(start + QUIET));
        assert_eq!(timer.deadline(), Some(start + QUIET * 2), "one that failed is tried again");
        timer.finish(start + QUIET);
        assert_eq!(timer.deadline(), None, "one release for all");
        timer.session_closed();
        assert!(!timer.start(start + QUIET));
        let next = timer.deadline().unwrap() - start;
        assert_eq!(next, QUIET + CLOSE_INTERVAL.max(QUIET));
    }

    /// `AC-MEM-03` without `malloc_trim`: small blocks that stay between the large ones, as those
    /// of the other sessions do, do not keep the large ones.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn freed_large_blocks_go_back_at_once() {
        const BLOCKS: usize = 1_600; // of the size of a sealed chunk
        map_large_blocks_apart();
        let own = || process_memory(std::process::id()).unwrap();
        let before = own();
        let (large, small): (Vec<_>, Vec<_>) =
            (0..BLOCKS).map(|_| (vec![1_u8; 38_000], vec![1_u8; 1_000])).unzip();
        let full = own();
        drop(large);
        let (share, back) = (full - before, full.saturating_sub(own()));
        assert!(back * 10 >= share * 9, "{back} of {share} bytes, {} small blocks", small.len());
    }

    #[test]
    fn releasing_memory_is_harmless() {
        let freed = vec![0_u8; 1 << 20];
        drop(freed);
        SystemMemory.release();
        SystemMemory.release();
    }
}
