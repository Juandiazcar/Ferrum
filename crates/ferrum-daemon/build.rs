//! `ferrumd` never loads windowing or graphics libraries (`docs/02` §1). On macOS the frameworks
//! `ferrum-platform` links for the UI (the clipboard's `AppKit`, the window presenter's
//! `QuartzCore` and `IOSurface`) would be loaded by the daemon too, as every linked dylib is,
//! though it calls none of them: the linker drops the dylibs no symbol of `ferrumd` uses. Only
//! `ferrumd` gets the flag; the UI looks Objective-C classes up by name at run time, which a
//! linker cannot see.
//!
//! On Windows `ferrumd.exe` gets the application manifest (`docs/11` §4: long paths), as
//! `ferrum.exe` does in `ferrum-app`'s build script.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos") {
        println!("cargo::rustc-link-arg-bin=ferrumd=-Wl,-dead_strip_dylibs");
    }
    println!("cargo::rerun-if-changed=build.rs");
    let is = |name: &str, value: &str| std::env::var(name).is_ok_and(|found| found == value);
    if is("CARGO_CFG_TARGET_OS", "windows") && is("CARGO_CFG_TARGET_ENV", "msvc") {
        let manifest =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/windows/ferrum.manifest");
        println!("cargo::rerun-if-changed={manifest}");
        println!("cargo::rustc-link-arg-bin=ferrumd=/MANIFEST:EMBED");
        println!("cargo::rustc-link-arg-bin=ferrumd=/MANIFESTINPUT:{manifest}");
    }
}
