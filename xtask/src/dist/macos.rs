//! `Ferrum.app` and its disk image (`docs/11` §3): one for each architecture, signed ad hoc unless
//! `FERRUM_SIGN_IDENTITY` names a Developer ID (`docs/release/signing.md`).

use std::path::Path;

use anyhow::{Context, Result};

use super::{Build, MARKER, PROGRAMS, WORK, arg, icon, must, put_legal, write};
use crate::tools;

const ENTITLEMENTS: &str = "packaging/macos/ferrum.entitlements";

pub(super) fn pack(build: &Build) -> Result<()> {
    let image = Path::new(WORK).join("dmg");
    let app = image.join("Ferrum.app");
    let contents = app.join("Contents");
    let resources = contents.join("Resources");
    build.put_programs(&contents.join("MacOS"))?;
    put_legal(build, &resources)?;
    write(&resources.join(MARKER), "dmg\n")?;
    icon::icns(&Path::new(WORK).join("ferrum.iconset"), &resources.join("ferrum.icns"))?;
    let info = std::fs::read_to_string("packaging/macos/Info.plist")?;
    write(&contents.join("Info.plist"), &plist(&info, &build.version))?;
    sign(&app)?;
    super::archive::tar_gz(&app, &build.package("update.tar.gz"))?;
    link_applications(&image)?;
    let dmg = build.package("dmg");
    must(&[
        "hdiutil",
        "create",
        "-quiet",
        "-ov",
        "-fs",
        "HFS+",
        "-format",
        "ULFO",
        "-volname",
        "Ferrum",
        "-srcfolder",
        arg(&image)?,
        arg(&dmg)?,
    ])?;
    match std::env::var("FERRUM_SIGN_IDENTITY") {
        Ok(identity) => must(&["codesign", "--timestamp", "--sign", &identity, arg(&dmg)?]),
        Err(_) => Ok(()),
    }
}

/// `Info.plist` of `version`: the build number may only hold digits and points.
fn plist(template: &str, version: &str) -> String {
    let digits = version.split('-').next().unwrap_or(version);
    template.replace("{{version}}", version).replace("{{digits}}", digits)
}

/// Signs the programs, then the application, and checks the result.
fn sign(app: &Path) -> Result<()> {
    let identity = std::env::var("FERRUM_SIGN_IDENTITY").ok();
    let mut command = vec!["codesign", "--force", "--sign", identity.as_deref().unwrap_or("-")];
    if identity.is_some() {
        // What notarization asks for.
        command.extend(["--timestamp", "--options", "runtime", "--entitlements", ENTITLEMENTS]);
    }
    let programs = PROGRAMS.map(|program| app.join("Contents/MacOS").join(program));
    // The main program is signed with the application.
    for path in programs.iter().skip(1).map(AsRef::as_ref).chain([app]) {
        let mut command = command.clone();
        command.push(arg(path)?);
        must(&command)?;
    }
    must(&["codesign", "--verify", "--strict", "--deep", arg(app)?])
}

/// The folder to drop the application on.
fn link_applications(image: &Path) -> Result<()> {
    let link = image.join("Applications");
    let linked = tools::run(&["ln", "-s", "/Applications", arg(&link)?], &[])?;
    linked.then_some(()).context("the link to Applications could not be made")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_number_has_no_suffix() {
        assert_eq!(plist("{{version}} {{digits}}", "1.2.3-rc.1"), "1.2.3-rc.1 1.2.3");
    }

    /// Without it nothing fails and every start from Finder takes longer: `ferrum` starts over.
    #[test]
    fn the_application_sets_the_heap_mode_of_adr_0031() {
        let info: String =
            include_str!("../../../packaging/macos/Info.plist").split_whitespace().collect();
        let set = "<key>LSEnvironment</key><dict><key>MallocSpaceEfficient</key><string>1</string></dict>";
        assert!(info.contains(set), "{info}");
    }
}
