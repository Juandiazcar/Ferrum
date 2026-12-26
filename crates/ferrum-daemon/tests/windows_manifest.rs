//! `ferrumd.exe` has the application manifest (`docs/11` §4): it opens the long paths of sessions
//! and clips. `ferrum-app`'s test of the same name checks what the manifest asks for.
#![cfg(windows)]

#[test]
fn ferrumd_has_the_manifest() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_ferrumd")).unwrap();
    let asked = b">true</longPathAware>";
    assert!(program.windows(asked.len()).any(|bytes| bytes == asked));
}
