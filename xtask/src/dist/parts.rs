//! What the programs are made of (`docs/03` §6: a `cargo bloat`-style report): the largest crates
//! in the code of each program, beside an earlier revision's. Informational: only the sizes of the
//! whole programs have a limit.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::out;
use crate::tools::{Tool, is_installed};

const BLOAT: Tool = Tool {
    name: "cargo-bloat",
    probe: &["cargo", "bloat", "--version"],
    install: "cargo install --locked cargo-bloat@0.12.1",
};
/// The programs with a limit, and their packages.
const PROGRAMS: [(&str, &str); 2] = [("ferrum", "ferrum-app"), ("ferrumd", "ferrum-daemon")];
/// `cargo bloat` keeps the symbols of the workspace's profile only.
const KEEP_SYMBOLS: &str = "profile.release.package.ferrum-daemon.strip=\"none\"";
/// How many crates are named; the others are one line.
const LARGEST: usize = 10;

/// The report of `cargo bloat`.
#[derive(Deserialize)]
struct Bloat {
    crates: Vec<Part>,
}

#[derive(Deserialize)]
struct Part {
    name: String,
    size: u64,
}

type Sizes = BTreeMap<String, u64>;

/// Prints the parts of the programs in the checkouts `before` and `now`, built in `scratch`.
pub(super) fn report(before: &Path, now: &Path, scratch: &Path) -> Result<()> {
    if !is_installed(&BLOAT) {
        out::info(&format!("the parts of the programs were not measured: {}", BLOAT.install));
        return Ok(());
    }
    for (program, package) in PROGRAMS {
        let before = parts(before, &scratch.join("before"), (program, package))?;
        let now = parts(now, &scratch.join("now"), (program, package))?;
        out::info(&format!("{program}: bytes of code by crate, as cargo bloat attributes them"));
        for line in table(&before, &now) {
            out::info(&line);
        }
    }
    Ok(())
}

/// The bytes of code of each crate in the `program` of the checkout `root`.
fn parts(root: &Path, target: &Path, (program, package): (&str, &str)) -> Result<Sizes> {
    let output = Command::new("cargo")
        .current_dir(root)
        .args(["bloat", "--release", "--locked", "--crates", "-n", "0"])
        .args(["--message-format", "json", "--config", KEEP_SYMBOLS])
        .args(["-p", package, "--bin", program, "--target-dir"])
        .arg(target)
        .stderr(std::process::Stdio::inherit())
        .output()
        .context("cargo bloat did not start")?;
    ensure!(output.status.success(), "cargo bloat failed for {program}");
    let bloat: Bloat = serde_json::from_slice(&output.stdout).context("not cargo bloat's JSON")?;
    Ok(bloat.crates.into_iter().map(|part| (part.name, part.size)).collect())
}

/// The largest crates of `now`, then all the others, each beside its size `before`.
fn table(before: &Sizes, now: &Sizes) -> Vec<String> {
    let mut largest: Vec<(&str, u64)> = now.iter().map(|(name, &size)| (&**name, size)).collect();
    largest.sort_by_key(|&(_, size)| std::cmp::Reverse(size));
    largest.truncate(LARGEST);
    let mut rest = (before.values().sum::<u64>(), now.values().sum::<u64>());
    let mut lines = Vec::with_capacity(LARGEST + 1);
    for (name, now) in largest {
        let before = before.get(name).copied().unwrap_or(0);
        rest = (rest.0 - before, rest.1 - now);
        lines.push(line(name, before, now));
    }
    lines.push(line("all others", rest.0, rest.1));
    lines
}

fn line(name: &str, before: u64, now: u64) -> String {
    let sign = if now < before { '-' } else { '+' };
    format!("  {name}: {before} -> {now}, {sign}{}", now.abs_diff(before))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_crates_and_the_rest_make_the_whole() {
        let mut before: Sizes = (1..=12).map(|n| (format!("c{n:02}"), n * 100)).collect();
        let mut now = before.clone();
        now.insert("c12".into(), 1_150);
        now.insert("new".into(), 5_000);
        before.insert("gone".into(), 40);
        let lines = table(&before, &now);
        assert_eq!(lines.len(), LARGEST + 1);
        assert_eq!(lines[0], "  new: 0 -> 5000, +5000");
        assert_eq!(lines[1], "  c12: 1200 -> 1150, -50");
        assert_eq!(lines[LARGEST], "  all others: 640 -> 600, -40", "c01 to c03, and one gone");
    }
}
