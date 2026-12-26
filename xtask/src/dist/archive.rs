//! `.tar.gz` files that are the same whoever makes them: sorted, owned by no one, dated by the
//! commit.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use flate2::Compression;
use flate2::write::GzEncoder;
use tar::{Builder, EntryType, Header};

/// Writes the folder `dir` with all it holds to the `.tar.gz` `to`, inside one folder of its name.
pub(super) fn tar_gz(dir: &Path, to: &Path) -> Result<()> {
    let date = crate::tools::capture(&["git", "log", "-1", "--format=%ct"])?.trim().parse()?;
    let file = File::create(to).with_context(|| format!("no {}", to.display()))?;
    let mut builder = Builder::new(GzEncoder::new(file, Compression::best()));
    let top = Path::new(dir.file_name().context("a folder without a name")?);
    add(&mut builder, (dir, top), date)?;
    builder.into_inner()?.finish()?.sync_all()?;
    Ok(())
}

fn add(
    builder: &mut Builder<impl io::Write>,
    (path, name): (&Path, &Path),
    date: u64,
) -> Result<()> {
    let mut header = Header::new_gnu();
    header.set_mtime(date);
    if !path.is_dir() {
        header.set_entry_type(EntryType::Regular);
        header.set_mode(if is_program(path)? { 0o755 } else { 0o644 });
        header.set_size(path.metadata()?.len());
        return Ok(builder.append_data(&mut header, name, File::open(path)?)?);
    }
    header.set_entry_type(EntryType::Directory);
    header.set_mode(0o755);
    header.set_size(0);
    builder.append_data(&mut header, name, io::empty())?;
    let entries = std::fs::read_dir(path)?.map(|entry| Ok(entry?.path()));
    let mut entries: Vec<PathBuf> = entries.collect::<io::Result<_>>()?;
    entries.sort();
    entries.iter().try_for_each(|entry| {
        let name = name.join(entry.file_name().context("an entry without a name")?);
        add(builder, (entry, &name), date)
    })
}

#[cfg(unix)]
fn is_program(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::PermissionsExt as _;
    Ok(path.metadata()?.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
#[allow(clippy::unnecessary_wraps, reason = "as on Unix")]
fn is_program(path: &Path) -> io::Result<bool> {
    Ok(path.extension().is_some_and(|extension| extension == "exe"))
}
