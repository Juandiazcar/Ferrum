//! Pasted images (`FR-UI-011`, `docs/09` §5): a clipboard image is saved as
//! `<clips dir>/<timestamp>.png`, owner-only (`docs/10` §4: image clips live in the per-user
//! runtime directory with 0600 permissions), and its path is pasted. Clips are removed once
//! older than [`CLIP_MAX_AGE`] and when the daemon exits.
//!
//! Only files named like a clip (digits, an optional `-` and digits, `.png`) are ever removed,
//! so a clips directory the user chose may hold other files safely.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::clipboard::Image;
use crate::private_fs::{create_private_dir, create_private_file};

/// The clips directory inside the runtime directory (`docs/09` §5: `runtime_dir/clips`).
pub const CLIPS_DIR: &str = "clips";
/// How long a clip is kept (`docs/09` §5: "auto-cleaned after 24 h").
pub const CLIP_MAX_AGE: Duration = Duration::from_hours(24);
/// The extension of a clip.
const EXTENSION: &str = "png";
/// Names tried for clips saved in the same millisecond. Reason: two pastes cannot land in the
/// same millisecond more than a few times; past this the save fails instead of looping.
const MAX_SAME_MILLISECOND: u32 = 16;
/// Bytes per RGBA pixel.
const RGBA_BYTES: usize = 4;

/// Saves `image` as a PNG in `dir` (created owner-only), named after `now` in milliseconds since
/// the Unix epoch; returns its path.
///
/// # Errors
/// The directory or the file could not be created or written, or the image is malformed.
pub fn save(dir: &Path, image: &Image, now: SystemTime) -> io::Result<PathBuf> {
    if image.width.saturating_mul(image.height).saturating_mul(RGBA_BYTES) != image.rgba.len() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the image size does not match"));
    }
    match create_private_dir(dir) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    let millis = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    for attempt in 0..MAX_SAME_MILLISECOND {
        let name = if attempt == 0 {
            format!("{millis}.{EXTENSION}")
        } else {
            format!("{millis}-{attempt}.{EXTENSION}")
        };
        let path = dir.join(name);
        match create_private_file(&path) {
            Ok(file) => {
                if let Err(error) = encode(io::BufWriter::new(file), image) {
                    let _removed = std::fs::remove_file(&path); // a partial clip is not kept
                    return Err(error);
                }
                return Ok(path);
            }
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

/// Removes the clips of `dir` saved at least `max_age` before `now` (all of them with a zero
/// age); returns when the oldest clip kept is due, if any is kept.
pub fn remove_old(dir: &Path, now: SystemTime, max_age: Duration) -> Option<SystemTime> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut next: Option<SystemTime> = None;
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        if !name.to_str().is_some_and(is_clip) {
            continue;
        }
        let saved = entry.metadata().and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH);
        let due = saved.checked_add(max_age).unwrap_or(now);
        if due <= now {
            if let Err(error) = std::fs::remove_file(entry.path()) {
                tracing::warn!(kind = ?error.kind(), "an old clip could not be removed");
            }
        } else {
            next = Some(next.map_or(due, |next| next.min(due)));
        }
    }
    next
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
}
