//! The license texts of the crates inside the programs (`docs/10` §6): their licenses ask for the
//! notice in every copy. Read from the sources cargo built from, for the target that is packed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use cargo_metadata::{DependencyKind, Metadata, MetadataCommand, Package, PackageId, TargetKind};

/// The packages whose programs are shipped.
const SHIPPED: [&str; 2] = ["ferrum-app", "ferrum-daemon"];
/// How the names of the files with a license start, in lower case.
const FILES: [&str; 6] = ["license", "licence", "copying", "copyright", "notice", "unlicense"];
/// Folders of a crate that are not in the programs.
const NOT_BUILT: [&str; 4] = ["tests", "test", "examples", "benches"];
const RULE: &str =
    "\n================================================================================\n";

/// The texts for the programs built for `target`, each one once, after the names of its crates.
pub(super) fn collect(target: &str) -> Result<String> {
    let metadata = MetadataCommand::new()
        .other_options(["--locked".to_owned(), format!("--filter-platform={target}")])
        .exec()?;
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut without = Vec::new();
    for package in linked(&metadata)? {
        let name = format!("{} {}", package.name, package.version);
        let dir = package.manifest_path.parent().context("a manifest without a folder")?;
        let found = files(dir.as_std_path())?;
        if found.is_empty() {
            without.extend(missing(package)?);
        }
        for text in found {
            texts.entry(text).or_default().push(name.clone());
        }
    }
    let mit = std::fs::read_to_string("LICENSE-MIT")?;
    render(&texts, &without, &mit)
}

/// `cargo xtask dist licenses`: writes them to `dist/`, for a package built by others (AUR).
pub(crate) fn run() -> Result<bool> {
    super::enter_root()?;
    let path = Path::new(super::DIST).join(super::CRATE_LICENSES);
    super::write(&path, &collect(&super::host()?)?)?;
    Ok(true)
}

fn render(texts: &BTreeMap<String, Vec<String>>, without: &[String], mit: &str) -> Result<String> {
    let mut out = String::from(
        "The licenses of the Rust crates in Ferrum's programs. Those of the Rust standard library \
         are MIT\nand Apache-2.0 (https://github.com/rust-lang/rust/blob/main/COPYRIGHT). Where one offers a \
         choice (zstd: BSD or GPL),\nFerrum takes the permissive license.\n",
    );
    if !without.is_empty() {
        let (_, terms) = mit.split_once("Permission is").context("LICENSE-MIT has no terms")?;
        write!(
            out,
            "{RULE}These crates are published without a license text. The terms of the MIT license, \
             which each of\nthem allows, are:\n\n{}\n\nPermission is{terms}",
            without.join("\n")
        )?;
    }
    for (text, crates) in texts {
        write!(out, "{RULE}{}\n\n{text}\n", crates.join(", "))?;
    }
    Ok(out)
}

/// The crates of others whose code is in the programs.
fn linked(metadata: &Metadata) -> Result<Vec<&Package>> {
    let resolve = metadata.resolve.as_ref().context("no resolved dependencies")?;
    let nodes: BTreeMap<&PackageId, _> =
        resolve.nodes.iter().map(|node| (&node.id, node)).collect();
    let packages: BTreeMap<&PackageId, _> =
        metadata.packages.iter().map(|package| (&package.id, package)).collect();
    let is_shipped = |package: &&Package| SHIPPED.contains(&package.name.as_str());
    let mut left: Vec<&PackageId> =
        metadata.packages.iter().filter(is_shipped).map(|package| &package.id).collect();
    let mut seen = BTreeSet::new();
    let mut linked = Vec::new();
    while let Some(id) = left.pop() {
        let package = *packages.get(id).context("an unknown package")?;
        // A procedural macro runs in the compiler.
        if !seen.insert(id) || package.targets.iter().any(|t| t.is_kind(TargetKind::ProcMacro)) {
            continue;
        }
        let node = nodes.get(id).context("a package that is not resolved")?;
        let normal = node
            .deps
            .iter()
            .filter(|dep| dep.dep_kinds.iter().any(|kind| kind.kind == DependencyKind::Normal));
        left.extend(normal.map(|dep| &dep.pkg));
        if package.source.is_some() {
            linked.push(package);
        }
    }
    linked.sort_by_key(|package| (&package.name, &package.version));
    Ok(linked)
}

/// The license texts in the folder of a crate and those in it, where code of others is.
fn files(dir: &Path) -> Result<Vec<String>> {
    let mut texts = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if !NOT_BUILT.iter().any(|name| entry.file_name() == *name) {
                texts.extend(files(&path)?);
            }
            continue;
        }
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let name = name.to_lowercase();
        let is_code = path.extension().is_some_and(|extension| extension == "rs");
        if !is_code && FILES.iter().any(|start| name.starts_with(start)) {
            let bytes = std::fs::read(&path)?;
            texts.push(String::from_utf8_lossy(&bytes).replace("\r\n", "\n").trim().to_owned());
        }
    }
    Ok(texts)
}

/// The line of a crate without a text; none for the Boost license, which asks for no notice in
/// programs.
fn missing(package: &Package) -> Result<Option<String>> {
    let license = package.license.as_deref().unwrap_or_default();
    let is_free = |name: &str| license.split([' ', '/', '(', ')']).any(|part| part == name);
    if is_free("BSL-1.0") {
        return Ok(None);
    }
    ensure!(
        is_free("MIT"),
        "{} has no license text and is not under MIT: add its text",
        package.name
    );
    let authors = match package.authors.as_slice() {
        [] => format!("the {} authors", package.name),
        authors => authors.join(", "),
    };
    let (name, version) = (&package.name, &package.version);
    Ok(Some(format!("{name} {version} ({license}), Copyright (c) {authors}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_programs_carry_the_notices_of_what_they_link() {
        crate::dist::enter_root().unwrap();
        let text = collect(&crate::dist::host().unwrap()).unwrap();
        for name in ["ring ", "rustls ", "winit ", "toml ", "Permission is hereby granted"] {
            assert!(text.contains(name), "{name}");
        }
        for name in ["serde_derive ", "criterion ", "ferrum-app "] {
            assert!(!text.contains(name), "{name} is not in them");
        }
        assert!(text.contains("fiat-crypto"), "code of others inside a crate");
        if cfg!(target_os = "macos") {
            assert!(text.contains("Microsoft Corporation, Daan Leijen"), "mimalloc, in C");
            assert!(text.contains(", Copyright (c) Mads Marquart"), "a crate without a text");
        }
    }
}
