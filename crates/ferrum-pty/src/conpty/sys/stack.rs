//! How much of its stack a thread has used, for the tests that hold a small one to a bound.

#![allow(unsafe_code, reason = "docs/05 §4 and ADR 0026: Windows calls, each with SAFETY")]

use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, VirtualQuery,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits;

/// The most bytes of its stack the current thread has used until now, in whole pages: Windows
/// commits a page when it is first touched and keeps it.
pub(in crate::conpty) fn most_used() -> usize {
    let (mut low, mut high) = (0, 0);
    // SAFETY: both pointers are to live locals.
    unsafe { GetCurrentThreadStackLimits(&raw mut low, &raw mut high) };
    let mut at = low;
    while at < high {
        let mut region = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: the address is only looked up, never read; the buffer is a live local of the
        // size given.
        let written = unsafe {
            VirtualQuery(
                std::ptr::without_provenance(at),
                &raw mut region,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        assert!(written > 0 && region.RegionSize > 0, "the stack could not be read");
        if region.State == MEM_COMMIT && region.Protect & PAGE_GUARD == 0 {
            return high - at;
        }
        at += region.RegionSize;
    }
    0
}
