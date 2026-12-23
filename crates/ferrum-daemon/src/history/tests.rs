use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_testkit::temp::TempDir;
use ferrum_vt::Size;

use super::*;
use crate::session::sink::Sink;

fn term(size: Size) -> Box<Term> {
    let scrollback = Scrollback::new(ScrollbackConfig::default());
    Box::new(Terminal::new(size, scrollback, Sink::default()))
}

fn clean(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    // Byte by byte: a sequence cut between two reads is the same sequence.
    let mut cleaner = Cleaner::default();
    for byte in bytes {
        cleaner.clean(&[*byte], &mut out);
    }
    out
}

/// The lines of the history as `(text, style words of each scalar)`.
fn lines(term: &Term) -> Vec<(String, Vec<Style>, bool)> {
    let history = term.scrollback().snapshot();
    let mut cursor = LineCursor::default();
    (0..history.len())
        .map(|index| {
            let line = history.read_line(index, &mut cursor).unwrap().unwrap();
            let style = |id| history.styles().get(id).unwrap();
            let styles = line.runs.iter().flat_map(|run| {
                std::iter::repeat_n(style(run.style), usize::try_from(run.len).unwrap())
            });
            let wrapped = line.flags.contains(LineFlags::WRAPPED);
            (line.text.clone(), styles.collect(), wrapped)
        })
        .collect()
}

fn dump(term: &Term, path: PathBuf) {
    let mut dump = Dump::of(term, path);
    while !dump.advance().unwrap() {}
}

fn replay(size: Size, path: PathBuf) -> Box<Term> {
    let mut replay = Replay::new(SessionId(1), term(size), path);
    while !replay.advance(&mut ChunkSealer::new()).unwrap() {}
    replay.term
}

#[test]
fn history_and_screen_come_back_as_history() {
    let dir = TempDir::new("history").unwrap();
    let mut from = term(Size::new(20, 5));
    let mut text = String::from(
        "\x1b[1;4:3;38;5;3mcolor\x1b[0m plain \x1b[48;2;1;2;3mrgb\x1b[0m\r\n\
         a line that is wider than twenty columns, wide 漢字 too\r\n\r\n",
    );
    for index in 0..3_000 {
        let _written = write!(text, "line {index}\r\n");
    }
    text.push_str("last");
    from.parse(text.as_bytes());
    let path = dir.join("1.vt");
    dump(&from, path.clone());

    let back = replay(Size::new(20, 5), path);
    let (old, new) = (lines(&from), lines(&back));
    assert_eq!(new[..old.len()], old, "text, styles and wraps are the same");
    let tail: Vec<&str> = new[old.len()..].iter().map(|(text, ..)| text.as_str()).collect();
    assert_eq!(tail, ["line 2996", "line 2997", "line 2998", "line 2999", "last"]);
    assert!((0..5).all(|y| back.grid().row(y).unwrap().used_len() == 0), "an empty screen");
    assert_eq!((back.cursor().x, back.cursor().y), (0, 0));
}

#[test]
fn a_full_screen_program_leaves_only_the_history() {
    let dir = TempDir::new("history-alt").unwrap();
    let mut from = term(Size::new(10, 2));
    from.parse(b"one\r\ntwo\r\nthree\x1b[?1049hEDITOR");
    dump(&from, dir.join("1.vt"));
    assert_eq!(std::fs::read_to_string(dir.join("1.vt")).unwrap(), "one\n");
}

/// The last line is wrapped, on either side of the screen's edge: the new shell must not start on
/// its last row, nor in its color.
#[test]
fn a_wrapped_last_line_is_not_lost_to_the_new_shell() {
    let dir = TempDir::new("history-wrap").unwrap();
    // The screen: a line as wide as it, that goes on.
    let mut from = term(Size::new(10, 2));
    from.parse(b"one\r\n\x1b[31m0123456789abc\x1b[2;1H\x1b[K");
    assert!(from.grid().row(0).unwrap().is_wrapped());
    let path = dir.join("1.vt");
    dump(&from, path.clone());
    let kept = |back: &Term| lines(back).into_iter().map(|line| line.0).collect::<Vec<_>>();
    assert_eq!(kept(&replay(Size::new(10, 2), path)), ["one", "0123456789"]);
    // The history, with a full-screen program over the screen.
    let mut from = term(Size::new(10, 2));
    from.parse(b"\x1b[31m0123456789abcdefghijABCDE\x1b[?1049h");
    let path = dir.join("2.vt");
    dump(&from, path.clone());
    assert!(std::fs::read_to_string(&path).unwrap().ends_with("\u{1b}[0m\n"));
    let back = replay(Size::new(10, 2), path);
    assert_eq!(kept(&back).concat(), "0123456789");
    assert_eq!(back.grid().row(0).unwrap().used_len(), 0, "an empty screen");
}

#[test]
fn only_text_and_colors_of_a_file_reach_the_terminal() {
    let kept = "ol\u{e9} \u{a9} 漢 \x1b[1;38:2::1:2:3mx\x1b[m";
    assert_eq!(clean(kept.as_bytes()), kept.as_bytes());
    for (hostile, left) in [
        ("a\x1b]52;c;aGk=\x07b", "a]52;c;aGk=b"),
        ("a\x1b[2Jb\x1b[6nc", "aJbnc"),
        ("a\x1b[?1049hb", "a?1049hb"),
        ("a\x1bP+q\x1b\\b", "aP+q\\b"),
        ("a\u{9b}6nb\u{9d}0;t\u{9c}", "a6nb0;t"),
        ("a\r\t\x08\x00\x7fb\x1b\x1b[31mc", "ab\x1b[31mc"),
        ("a\nb", "a\r\nb"),
    ] {
        assert_eq!(clean(hostile.as_bytes()), left.as_bytes(), "{hostile:?}");
    }
    let endless = [b"\x1b[".as_slice(), &[b'1'; 10_000]].concat();
    let mut cleaner = Cleaner::default();
    cleaner.clean(&endless, &mut Vec::new());
    assert!(cleaner.sgr.len() <= MAX_SGR_BYTES);
}

/// Images are not part of an export: neither their sequences nor the marks of their cells.
#[test]
fn an_image_is_left_out_of_an_export() {
    let dir = TempDir::new("history-image").unwrap();
    let mut from = term(Size::new(20, 5));
    from.set_image_room(&ferrum_vt::ImageRoom::new(256 * 1_024));
    from.set_cell_size((10, 20));
    let image = "\x1bPq#1!30~-!30~-!30~-!30~\x1b\\";
    let output = format!("before\r\n{image}\r\nbetween\r\n{image}\r\nafter");
    let mut rest = output.as_bytes();
    while !rest.is_empty() {
        let (used, _) = from.parse_step(rest);
        rest = &rest[used..];
        if let Some(mut job) = from.take_image_job() {
            from.image_decoded(std::iter::repeat_with(|| job.step()).flatten().next().unwrap());
        }
    }
    assert_eq!((from.image_placements().len(), from.scrollback().len()), (2, 2));
    let path = dir.join("1.vt");
    dump(&from, path.clone());
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(clean(text.as_bytes()), text.replace('\n', "\r\n").as_bytes(), "text and SGR only");
    let back = replay(Size::new(20, 5), path);
    let is_marked = |style: &Style| CellStyle::from_style(style).attrs.contains(Attrs::IMAGE);
    let lines = lines(&back);
    assert!(!lines.iter().any(|line| line.1.iter().any(is_marked)));
    let words: Vec<_> = lines.iter().map(|line| line.0.trim()).filter(|t| !t.is_empty()).collect();
    assert_eq!(words, ["before", "between", "after"]);
}

/// The sequence of an image in an archive, whole or cut, is text: it decodes and keeps nothing.
#[test]
fn an_import_shows_no_image() {
    let dir = TempDir::new("history-hostile").unwrap();
    for (name, sequence) in [
        ("sixel", "\x1bPq!30~\x1b\\"),
        ("kitty", "\x1b_Ga=T,f=24,s=1,v=1;AAAA\x1b\\"),
        ("iterm", "\x1b]1337;File=inline=1:AAAA\x07"),
        ("c1", "\u{90}q!30~\u{9c}"),
        ("cut", "\x1b_Ga=T,f=24,s=1,v=1,m=1;AA"),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, format!("before {sequence}\nafter\n")).unwrap();
        let mut lent = term(Size::new(40, 5));
        lent.set_image_room(&ferrum_vt::ImageRoom::new(256 * 1_024));
        lent.set_cell_size((10, 20));
        let mut replay = Replay::new(SessionId(1), lent, path);
        while !replay.advance(&mut ChunkSealer::new()).unwrap() {}
        assert!(replay.term.take_image_job().is_none(), "{name}");
        assert_eq!(replay.term.image_version(), 0, "{name}: there never was one");
        assert_eq!(lines(&replay.term)[1].0, "after", "{name}");
    }
}
