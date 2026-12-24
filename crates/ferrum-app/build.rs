//! Embeds the application manifest in `ferrum.exe` (`docs/11` §4: Per-Monitor-v2 DPI awareness and
//! long paths). The linker of MSVC does it itself, so no resource compiler is needed;
//! `ferrum-daemon` has the same lines for `ferrumd.exe`.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let is = |name: &str, value: &str| std::env::var(name).is_ok_and(|found| found == value);
    if is("CARGO_CFG_TARGET_OS", "windows") && is("CARGO_CFG_TARGET_ENV", "msvc") {
        let manifest =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/windows/ferrum.manifest");
        println!("cargo::rerun-if-changed={manifest}");
        println!("cargo::rustc-link-arg-bin=ferrum=/MANIFEST:EMBED");
        println!("cargo::rustc-link-arg-bin=ferrum=/MANIFESTINPUT:{manifest}");
    }
}
