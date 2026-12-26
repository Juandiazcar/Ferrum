//! The application manifest of Windows (`docs/11` §4): what it asks for, and that the program has it.

const MANIFEST: &str = include_str!("../../../packaging/windows/ferrum.manifest");
const DPI: &str = ">PerMonitorV2</dpiAwareness>";
const LONG_PATHS: &str = ">true</longPathAware>";

#[test]
fn the_manifest_asks_for_per_monitor_dpi_and_long_paths() {
    assert!(MANIFEST.contains(DPI));
    assert!(MANIFEST.contains(LONG_PATHS));
}

#[cfg(windows)]
#[test]
fn ferrum_has_the_manifest() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_ferrum")).unwrap();
    for asked in [DPI, LONG_PATHS] {
        assert!(program.windows(asked.len()).any(|bytes| bytes == asked.as_bytes()), "{asked}");
    }
}
