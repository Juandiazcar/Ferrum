//! The Linux clipboard on a real display server (`docs/14` Q-50): two connections, as two
//! programs, copy and paste through it, both on this one thread, each served only by its events.
//! It is the X server of `DISPLAY` (CI: Xvfb), or the Wayland compositor of `WAYLAND_DISPLAY` when
//! there is one; without either the tests are skipped. `docs/manual-verification.md` MV-11-3 and
//! MV-11-9 cover other programs.

#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code: a failure is a failed test")]

use std::time::{Duration, Instant};

use ferrum_platform::clipboard::{Board, Clipboard, Content, Images, SystemClipboard};
use ferrum_platform::ipc::{Until, Waker, wait};

/// A failure deadline, never a pause.
const DEADLINE: Duration = Duration::from_secs(30);
/// Over the size sent whole (64 KiB) by several parts, and not a multiple of it.
const LONG: usize = 1_000_003;

fn has_display() -> bool {
    ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|name| std::env::var_os(name).is_some())
}

/// Serves `owner` and `reader` until the read of `token` is finished.
fn finish(owner: &mut SystemClipboard, reader: &mut SystemClipboard, token: u64) -> Content {
    let (waker, end) = (Waker::new().unwrap(), Instant::now() + DEADLINE);
    loop {
        assert_eq!(owner.advance().pop(), None);
        if let Some((finished, content)) = reader.advance().pop() {
            assert_eq!(finished, token);
            return content;
        }
        assert!(Instant::now() < end, "the read never finished");
        let watches = [owner.watch(), reader.watch(), None];
        let deadline = [owner.deadline(), reader.deadline()].into_iter().flatten().min();
        wait(&waker, Until { watches, deadline: deadline.or(Some(end)) }).unwrap();
    }
}

fn paste(owner: &mut SystemClipboard, reader: &mut SystemClipboard, board: Board) -> Content {
    match reader.read(7, board, Images::Accepted) {
        Some(content) => content,
        None => finish(owner, reader, 7),
    }
}

/// One test: the selections are one for the whole display.
#[test]
fn two_programs_copy_and_paste_on_both_selections() {
    if !has_display() {
        return;
    }
    let (mut one, mut two) = (SystemClipboard::default(), SystemClipboard::default());
    assert!(one.write(Board::Clipboard, "copied añ€"));
    assert!(one.write(Board::Primary, "selected"));
    let text = |text: &str| Content::Text(text.to_owned());
    assert_eq!(paste(&mut one, &mut two, Board::Clipboard), text("copied añ€"));
    assert_eq!(paste(&mut one, &mut two, Board::Primary), text("selected"));
    let long: String = ('a'..='z').cycle().take(LONG).collect();
    assert!(one.write(Board::Clipboard, &long));
    assert!(paste(&mut one, &mut two, Board::Clipboard) == text(&long), "every part, in order");
    assert_eq!((one.deadline(), two.deadline()), (None, None), "no timer at rest");
    // The second takes one selection from the first; each reads its own without asking anyone.
    assert!(two.write(Board::Clipboard, "newer"));
    assert_eq!(paste(&mut two, &mut one, Board::Clipboard), text("newer"));
    let own = two.read(8, Board::Clipboard, Images::Refused);
    assert_eq!(own, Some(text("newer")));
    assert_eq!(paste(&mut one, &mut two, Board::Primary), text("selected"));
    // An owner that does not answer: the read fails in time.
    assert_eq!(two.read(9, Board::Primary, Images::Refused), None);
    let start = Instant::now();
    let mut idle = SystemClipboard::default();
    assert_eq!(finish(&mut idle, &mut two, 9), Content::Failed);
    assert!(start.elapsed() < DEADLINE / 2);
}
