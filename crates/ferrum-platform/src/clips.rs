//! Pasted images (`FR-UI-011`, `docs/09` §5): a clipboard image is saved as
//! `<clips dir>/<timestamp>.png`, owner-only (`docs/10` §4: image clips live in the per-user
//! runtime directory with 0600 permissions), and its path is pasted. Clips are removed once
//! older than [`CLIP_MAX_AGE`], and those in the runtime directory also when the daemon starts and
//! exits.
//!
//! Only a regular file named like a clip (digits, an optional `-` and digits, `.png`) that starts
//! with the mark Ferrum writes in its clips (a PNG text chunk) is ever removed, so a clips
//! directory the user chose may hold other files safely. What cannot be read is kept.

use std::fs::File;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::clipboard::Image;
use crate::private_fs::{create_private_dir, create_private_file};

/// The clips directory inside the runtime directory (`docs/09` §5: `runtime_dir/clips`).
pub const CLIPS_DIR: &str = "clips";
/// How long a clip is kept (`docs/09` §5: "auto-cleaned after 24 h").
pub const CLIP_MAX_AGE: Duration = Duration::from_hours(24);
/// When a clip that could not be read or removed (a program holds it open on Windows, a disk
/// error) is tried again. Reason: soon enough for a file that must go within the day, and one
/// wake-up an hour, only while such a clip is left.
const REMOVE_RETRY: Duration = Duration::from_hours(1);
/// The extension of a clip.
const EXTENSION: &str = "png";
/// Names tried for clips saved in the same millisecond. Reason: two pastes cannot land in the
/// same millisecond more than a few times; past this the save fails instead of looping.
const MAX_SAME_MILLISECOND: u32 = 16;
/// The keyword and text of the PNG text chunk that marks a file as a clip.
const MARK: (&str, &str) = ("Ferrum", "clip");
/// The mark as it is in the file: the length of the chunk's data, its type, the data.
const MARK_CHUNK: &[u8] = b"\x00\x00\x00\x0btEXtFerrum\x00clip";
/// Where the mark starts: after the PNG signature (8 bytes) and the header chunk (25).
const MARK_OFFSET: usize = 33;
/// The checksum (CRC-32 of its type and data) that ends the mark's chunk.
const MARK_CRC: [u8; 4] = [0x55, 0x61, 0x32, 0x76];
/// The PNG signature and the length and type of the header chunk that must follow it.
const PNG_START: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR";
/// Bytes of a PNG chunk besides its data: length, type and checksum.
const CHUNK_EXTRA: usize = 12;
/// Bytes per RGBA pixel.
const RGBA_BYTES: usize = 4;
/// Most pixels of a pasted image. Reason: the limit of `docs/10` §3 item 8 (64 MP) against images
/// that are small as a file and huge once decoded, for whatever program is given the clip.
pub const MAX_CLIP_PIXELS: u64 = 64_000_000;

/// Saves `image` as a PNG in `dir` (created owner-only), named after `now` in milliseconds since
/// the Unix epoch; returns its path.
///
/// # Errors
/// The directory or the file could not be created or written, or the image is malformed or has
/// more than [`MAX_CLIP_PIXELS`].
pub fn save(dir: &Path, image: &Image, now: SystemTime) -> io::Result<PathBuf> {
    let pixels = image.width.saturating_mul(image.height);
    if pixels.saturating_mul(RGBA_BYTES) != image.rgba.len() {
        return Err(invalid("the image size does not match"));
    }
    if u64::try_from(pixels).map_or(true, |pixels| pixels > MAX_CLIP_PIXELS) {
        return Err(invalid("the image is too large"));
    }
    create(dir, now, |file| encode(io::BufWriter::new(file), image))
}

/// Saves `png`, a PNG file another program put on the clipboard, as [`save`] does: its bytes with
/// Ferrum's mark inserted. It is not decoded (`docs/03` §2: a decoded screenshot can be larger
/// than the whole memory budget), only its size and its chunks are checked.
///
/// # Errors
/// As [`save`]; `png` is malformed when it is not a whole PNG file.
pub fn save_png(dir: &Path, png: &[u8], now: SystemTime) -> io::Result<PathBuf> {
    let (header, rest) = split_png(png).ok_or_else(|| invalid("not a usable PNG image"))?;
    create(dir, now, |mut file| {
        for part in [header, MARK_CHUNK, &MARK_CRC, rest] {
            file.write_all(part)?;
        }
        Ok(())
    })
}

fn invalid(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// The PNG file `png` in two parts, the signature with the header chunk and the rest up to its
/// end chunk; `None` when a chunk is cut short or the image has no pixels or too many.
fn split_png(png: &[u8]) -> Option<(&[u8], &[u8])> {
    let sizes = png.strip_prefix(PNG_START)?;
    let (width, height) = (be_u32(sizes)?, be_u32(sizes.get(4..)?)?);
    let pixels = u64::from(width).checked_mul(u64::from(height))?;
    if pixels == 0 || pixels > MAX_CLIP_PIXELS {
        return None;
    }
    let (header, rest) = png.split_at_checked(MARK_OFFSET)?;
    let mut end = 0;
    loop {
        let chunk = rest.get(end..)?;
        end += usize::try_from(be_u32(chunk)?).ok()?.checked_add(CHUNK_EXTRA)?;
        let whole = rest.get(..end)?;
        if chunk.get(4..8)? == b"IEND" {
            return Some((header, whole));
        }
    }
}

/// The big-endian number at the start of `bytes`.
fn be_u32(bytes: &[u8]) -> Option<u32> {
    bytes.first_chunk().map(|bytes| u32::from_be_bytes(*bytes))
}

/// Creates a clip in `dir`, named after `now`, and has `write` fill it.
fn create(
    dir: &Path,
    now: SystemTime,
    write: impl FnOnce(File) -> io::Result<()>,
) -> io::Result<PathBuf> {
    match create_private_dir(dir) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    let (path, file) = new_file(dir, now)?;
    if let Err(error) = write(file) {
        let _removed = std::fs::remove_file(&path); // a partial clip is not kept
        return Err(error);
    }
    Ok(path)
}

/// A new file in `dir` with the first free name of the millisecond `now`.
fn new_file(dir: &Path, now: SystemTime) -> io::Result<(PathBuf, File)> {
    let millis = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    for attempt in 0..MAX_SAME_MILLISECOND {
        let name = if attempt == 0 {
            format!("{millis}.{EXTENSION}")
        } else {
            format!("{millis}-{attempt}.{EXTENSION}")
        };
        let path = dir.join(name);
        match create_private_file(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "too many clips in one millisecond"))
}

fn encode(mut out: impl io::Write, image: &Image) -> io::Result<()> {
    let width = u32::try_from(image.width).map_err(io::Error::other)?;
    let height = u32::try_from(image.height).map_err(io::Error::other)?;
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let (keyword, text) = MARK;
    encoder.add_text_chunk(keyword.into(), text.into()).map_err(io::Error::other)?;
    let mut writer = encoder.write_header().map_err(io::Error::other)?;
    writer.write_image_data(&image.rgba).map_err(io::Error::other)?;
    writer.finish().map_err(io::Error::other)?;
    out.flush()
}

/// Whether `name` is the name of a clip.
fn is_clip(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(EXTENSION).and_then(|s| s.strip_suffix('.')) else {
        return false;
    };
    let (millis, count) = stem.split_once('-').unwrap_or((stem, "0"));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    digits(millis) && digits(count)
}

/// When the clip at `path` was saved; `None` for anything that is not surely a clip: not a regular
/// file (a link is not followed), too short or without the mark. A clip dated after `now` (the
/// clock was set back) is dated `now`: how old it is nobody knows, and it must not stay until
/// the clock is there again.
fn saved_at(path: &Path, now: SystemTime) -> io::Result<Option<SystemTime>> {
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.is_file() {
        return Ok(None);
    }
    let mut head = [0; MARK_OFFSET + MARK_CHUNK.len()];
    match File::open(path)?.read_exact(&mut head) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        read => read?,
    }
    if !head.ends_with(MARK_CHUNK) {
        return Ok(None);
    }
    let saved = metadata.modified()?;
    if saved > now {
        File::options().write(true).open(path)?.set_modified(now)?;
    }
    Ok(Some(saved.min(now)))
}

/// Removes the clips of `dir` saved at least `max_age` before `now` (all of them with a zero
/// age); returns when to look again, if any is left: when the oldest one kept is due, or in
/// an hour when one could not be read or removed.
pub fn remove_old(dir: &Path, now: SystemTime, max_age: Duration) -> Option<SystemTime> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut next: Option<SystemTime> = None;
    for entry in entries.filter_map(Result::ok) {
        if !entry.file_name().to_str().is_some_and(is_clip) {
            continue;
        }
        let due = match remove_if_due(&entry.path(), now, max_age) {
            Ok(due) => due,
            Err(error) if error.kind() == io::ErrorKind::NotFound => None, // gone meanwhile
            Err(error) => {
                tracing::warn!(kind = ?error.kind(), "an old clip could not be removed");
                now.checked_add(REMOVE_RETRY)
            }
        };
        next = next.into_iter().chain(due).min();
    }
    next
}

/// Removes the file at `path` if it is a clip saved at least `max_age` before `now`; when it is
/// due, if it is one that is not yet.
fn remove_if_due(
    path: &Path,
    now: SystemTime,
    max_age: Duration,
) -> io::Result<Option<SystemTime>> {
    let Some(saved) = saved_at(path, now)? else { return Ok(None) };
    let due = saved.checked_add(max_age).unwrap_or(now);
    if due > now {
        return Ok(Some(due));
    }
    std::fs::remove_file(path)?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ferrum-clips-{label}-{}", std::process::id()));
        let _stale = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn an_image_is_saved_as_a_png_named_after_the_time() {
        let dir = temp("save");
        let image = Image { width: 2, height: 1, rgba: vec![255, 0, 0, 255, 0, 0, 255, 255] };
        let at = UNIX_EPOCH + Duration::from_millis(1_700_000_000_123);
        let first = save(&dir, &image, at).unwrap();
        let second = save(&dir, &image, at).unwrap();
        assert_eq!(first.file_name().unwrap(), "1700000000123.png");
        assert_eq!(second.file_name().unwrap(), "1700000000123-1.png");
        let bytes = std::fs::read(&first).unwrap();
        assert_eq!(bytes.get(1..4), Some(&b"PNG"[..]));
        let decoder = png::Decoder::new(io::Cursor::new(bytes));
        let info = decoder.read_info().unwrap().info().clone();
        assert_eq!((info.width, info.height), (2, 1));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&first).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let bad = Image { width: 3, height: 3, rgba: vec![0; 4] };
        assert!(save(&dir, &bad, at).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A PNG of `width` by `height` as another program writes it (without the mark).
    fn foreign_png(width: u32, height: u32) -> Vec<u8> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Rgba);
        let pixels = vec![7; usize::try_from(width * height).unwrap() * RGBA_BYTES];
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
        png
    }

    /// Another program's PNG becomes a clip: marked (so it is swept), still a valid PNG (the
    /// decoder checks the mark's checksum), what follows its end dropped.
    #[test]
    fn a_png_of_another_program_is_saved_marked() {
        let dir = temp("foreign-save");
        let mut png = foreign_png(3, 2);
        png.extend_from_slice(b"trailing");
        let clip = save_png(&dir, &png, SystemTime::now()).unwrap();
        let bytes = std::fs::read(&clip).unwrap();
        assert_eq!(bytes.len(), png.len() - 8 + MARK_CHUNK.len() + MARK_CRC.len());
        let mut reader = png::Decoder::new(io::Cursor::new(bytes)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        assert_eq!(pixels, [7; 24]);
        let text = &reader.info().uncompressed_latin1_text;
        assert_eq!((text[0].keyword.as_str(), text[0].text.as_str()), MARK);
        assert_eq!(remove_old(&dir, SystemTime::now(), Duration::ZERO), None);
        assert!(!clip.exists(), "known as a clip");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_broken_or_huge_png_is_refused() {
        let png = foreign_png(3, 2);
        assert!(split_png(&png).is_some());
        assert!((0..png.len()).all(|end| split_png(&png[..end]).is_none()), "cut anywhere");
        let sized = |width: u32, height: u32| {
            let mut png = png.clone();
            png[16..20].copy_from_slice(&width.to_be_bytes());
            png[20..24].copy_from_slice(&height.to_be_bytes());
            split_png(&png).is_some()
        };
        assert!(sized(8_000, 8_000), "64 MP");
        assert!(!sized(8_000, 8_001) && !sized(u32::MAX, u32::MAX) && !sized(0, 5));
        let mut long = png.clone();
        long[33..37].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(split_png(&long).is_none(), "a chunk longer than the file");
    }

    /// A clips directory the user chose may hold their own files under a clip's name: only a
    /// regular file that carries Ferrum's mark is ever removed.
    #[test]
    fn a_file_ferrum_did_not_write_is_never_removed() {
        let dir = temp("foreign");
        let image = Image { width: 1, height: 1, rgba: vec![0; 4] };
        let clip = save(&dir, &image, SystemTime::now()).unwrap();
        let foreign = ["1.png", "2.png", "3.png"].map(|name| dir.join(name));
        std::fs::write(&foreign[0], foreign_png(1, 1)).unwrap(); // a PNG of another program
        std::fs::write(&foreign[1], b"short").unwrap();
        std::fs::write(&foreign[2], b"").unwrap();
        std::fs::create_dir(dir.join("4.png")).unwrap();
        #[cfg(unix)]
        {
            let kept = dir.join("a copy of a clip.png"); // marked, but not named like a clip
            std::fs::copy(&clip, &kept).unwrap();
            std::os::unix::fs::symlink(&kept, dir.join("5.png")).unwrap();
        }
        let now = SystemTime::now() + CLIP_MAX_AGE * 2;
        assert_eq!(remove_old(&dir, now, CLIP_MAX_AGE), None);
        assert!(!clip.exists(), "the clip itself is due");
        assert!(foreign.iter().all(|path| path.exists()) && dir.join("4.png").exists());
        #[cfg(unix)]
        assert!(dir.join("5.png").exists(), "a link is not a clip");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_clips_are_removed_and_the_next_expiry_is_told() {
        let dir = temp("remove");
        let image = Image { width: 1, height: 1, rgba: vec![0; 4] };
        let clip = save(&dir, &image, SystemTime::now()).unwrap();
        std::fs::write(dir.join("notes.png"), b"x").unwrap();
        std::fs::write(dir.join("12a.png"), b"x").unwrap();
        let now = SystemTime::now();
        let next = remove_old(&dir, now, CLIP_MAX_AGE).unwrap();
        assert!(clip.exists() && next > now, "a new clip is kept until its day ends");
        assert_eq!(remove_old(&dir, now, Duration::ZERO), None);
        assert!(!clip.exists());
        assert!(dir.join("notes.png").exists() && dir.join("12a.png").exists());
        assert!(is_clip("1-2.png") && !is_clip(".png") && !is_clip("1-.png") && !is_clip("1.PNG"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn clip_of(dir: &Path, saved: SystemTime) -> PathBuf {
        let clip = save(dir, &Image { width: 1, height: 1, rgba: vec![0; 4] }, saved).unwrap();
        let file = File::options().write(true).open(&clip).unwrap();
        file.set_modified(saved).unwrap();
        clip
    }

    /// The clock was set back: clips are dated in the future. None is removed as if it were old,
    /// and none is kept for longer than a day from now.
    #[test]
    fn a_clip_from_the_future_is_kept_a_day_and_no_longer() {
        let dir = temp("future");
        let now = SystemTime::now();
        let hours = |count| Duration::from_hours(count);
        let clips = [hours(1), hours(24 * 3_650)].map(|ahead| clip_of(&dir, now + ahead));
        let next = remove_old(&dir, now, CLIP_MAX_AGE).unwrap();
        assert!(clips.iter().all(|clip| clip.exists()), "maybe saved just now");
        assert!(next <= now + CLIP_MAX_AGE);
        assert_eq!(remove_old(&dir, next, CLIP_MAX_AGE), None);
        assert!(!clips.iter().any(|clip| clip.exists()));
        let clip = clip_of(&dir, now + hours(1));
        assert_eq!(remove_old(&dir, now, Duration::ZERO), None);
        assert!(!clip.exists(), "the daemon's exit removes every clip");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A deletion that failed is asked for again, not forgotten.
    #[cfg(unix)]
    #[test]
    fn a_clip_that_could_not_be_removed_is_tried_again() {
        use std::os::unix::fs::PermissionsExt;
        if rustix::process::geteuid().is_root() {
            return; // root removes it anyway
        }
        let dir = temp("retry");
        let now = SystemTime::now();
        let clip = clip_of(&dir, now - CLIP_MAX_AGE);
        let allow = |mode| {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        allow(0o500);
        let next = remove_old(&dir, now, CLIP_MAX_AGE).expect("it is still there");
        assert!(clip.exists() && next > now && next <= now + Duration::from_hours(1));
        allow(0o700);
        assert_eq!(remove_old(&dir, next, CLIP_MAX_AGE), None);
        assert!(!clip.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
