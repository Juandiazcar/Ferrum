//! Images and the text around them (FR-TERM-012, FR-TERM-013): where they go, where the cursor
//! goes, and what scrolling, erasing, resizing and the alternate screen do to them.

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{
    Attrs, DEFAULT_IMAGE_BYTES, Event, EventSink, ImageRoom, MAX_IMAGES, MAX_PLACEMENTS, Pause,
    Placement, Size, Terminal,
};

const COLS: u16 = 10;
const ROWS: u16 = 5;

#[derive(Default)]
struct Replies(String);

impl EventSink for Replies {
    fn event(&mut self, event: Event<'_>) {
        if let Event::Reply(bytes) = event {
            self.0.push_str(&bytes.escape_ascii().to_string());
        }
    }
}

fn terminal_with(history: usize) -> Terminal<Replies> {
    let config = ScrollbackConfig::new(history, 1_024).unwrap();
    let mut term =
        Terminal::new(Size::new(COLS, ROWS), Scrollback::new(config), Replies::default());
    term.set_image_room(&ImageRoom::new(DEFAULT_IMAGE_BYTES));
    term.set_cell_size((10, 12));
    term
}

fn terminal() -> Terminal<Replies> {
    terminal_with(100)
}

fn replies(term: &mut Terminal<Replies>, bytes: &str) -> String {
    term.sink_mut().0.clear();
    term.parse(bytes.as_bytes());
    std::mem::take(&mut term.sink_mut().0)
}

/// A sixel image of `cols` by `rows` cells of 10 x 12 pixels.
fn sixel(cols: usize, rows: usize) -> String {
    let bands = vec![format!("!{}~", cols * 10); rows * 2];
    format!("\x1bP7;0q#1{}\x1b\\", bands.join("-"))
}

fn cursor(term: &Terminal<Replies>) -> (usize, usize) {
    (term.cursor().y, term.cursor().x)
}

/// `(row on the screen, rows, rows cut off the top)` of every image.
fn rows(term: &Terminal<Replies>) -> Vec<(i64, u16, u16)> {
    let first = i64::try_from(term.screen_line(0)).unwrap();
    let row = |p: &Placement| (i64::try_from(p.line).unwrap() - first, p.rows, p.skip.1);
    term.image_placements().iter().map(row).collect()
}

/// Which cells show an image, a row a line.
fn cells(term: &Terminal<Replies>) -> Vec<String> {
    let grid = term.grid();
    let mark = |cell: &ferrum_vt::Cell| if cell.attrs().contains(Attrs::IMAGE) { '#' } else { '.' };
    (0..grid.lines()).map(|y| grid.row(y).unwrap().cells().iter().map(mark).collect()).collect()
}

#[test]
fn a_sixel_image_covers_its_cells_and_leaves_the_cursor_on_its_last_row() {
    let mut term = terminal();
    term.parse(format!("ab{}c", sixel(3, 2)).as_bytes());
    assert_eq!(rows(&term), [(0, 2, 0)]);
    assert_eq!(cells(&term)[..3], ["..###.....", "...##.....", ".........."], "c wrote over it");
    assert_eq!(cursor(&term), (1, 3));
    let image = &term.image_placements()[0];
    assert_eq!((image.col, image.cols, image.size, image.cell), (2, 3, (30, 24), (10, 12)));
}

#[test]
fn a_final_new_line_in_sixel_data_puts_the_cursor_under_the_image() {
    let mut term = terminal();
    term.parse(b"\x1bP7q~-~-\x1b\\x");
    assert_eq!((cursor(&term), rows(&term)), ((1, 1), vec![(0, 1, 0)]));
}

#[test]
fn an_image_at_the_bottom_scrolls_the_screen_and_the_history_keeps_it() {
    let mut term = terminal();
    term.parse(format!("\x1b[5;1H{}", sixel(1, 7)).as_bytes());
    assert_eq!(rows(&term), [(-2, 7, 0)]);
    assert_eq!(cells(&term), ["#........."; 5]);
    term.parse(b"\r\n\r\n");
    assert_eq!(rows(&term), [(-4, 7, 0)], "its line did not change");
}

#[test]
fn an_image_is_forgotten_when_its_last_line_leaves_the_history() {
    let mut term = terminal_with(2);
    term.parse(sixel(1, 2).as_bytes());
    let key = term.image_placements()[0].image;
    term.parse("\r\n".repeat(6).as_bytes());
    term.retain_images(|_| true);
    assert!(term.has_image(key), "its last row is the oldest one kept");
    term.parse(b"\r\n");
    term.retain_images(|_| true);
    assert!(!term.has_image(key));
    assert_eq!(term.image_placements(), []);
}

#[test]
fn sixel_display_mode_neither_scrolls_nor_moves_the_cursor() {
    let mut term = terminal();
    term.parse(format!("\x1b[?80h\x1b[4;4H{}", sixel(2, 9)).as_bytes());
    assert_eq!((cursor(&term), rows(&term)), ((3, 3), vec![(0, 5, 0)]));
    assert_eq!(replies(&mut term, "\x1b[?80$p"), "\\x1b[?80;1$y");
}

#[test]
fn transparent_pixels_keep_the_text_only_when_the_program_says_so() {
    let mut term = terminal();
    term.parse(b"abc\r\x1bP7;1q!10~\x1b\\");
    assert!(term.dump().contains("|abc"));
    term.parse(b"\r\x1bP7;0q!10~\x1b\\");
    assert!(term.dump().contains("| bc"));
}

#[test]
fn text_and_erases_remove_the_part_of_an_image_they_touch() {
    let mut term = terminal();
    term.parse(format!("{}\x1b[1;2Hx\x1b[2;3H\x1b[K", sixel(4, 2)).as_bytes());
    assert_eq!(cells(&term)[..2], ["#.##......", "##........"]);
}

#[test]
fn a_new_image_replaces_the_ones_it_covers() {
    let mut term = terminal();
    for _ in 0..50 {
        term.parse(format!("\x1b[H{}", sixel(3, 2)).as_bytes());
    }
    assert_eq!(term.image_placements().len(), 1);
}

#[test]
fn what_was_erased_of_an_image_does_not_come_back_with_a_new_one() {
    // Another place in its list for each: a new image does not hide the old one.
    for (mode, erase) in [("0", "\x1b[1K\x1b[K"), ("1", "\x1b[1K\x1b[K"), ("1", "\x1b[4X")] {
        let mut term = terminal();
        let erased = format!("\r{erase}\n").repeat(3);
        term.parse(format!("{}\x1b[H{erased}\x1b[H", sixel(4, 3)).as_bytes());
        term.parse(sixel(2, 2).replace("P7;0q", &format!("P7;{mode}q")).as_bytes());
        assert_eq!(cells(&term)[..3], ["##........", "##........", ".........."]);
        let covers = |p: &Placement| p.line < 2 && p.col < 2;
        assert_eq!(term.image_placements().iter().filter(|p| covers(p)).count(), 1, "{erase:?}");
    }
}

#[test]
fn a_new_image_covers_a_part_of_an_old_one() {
    let mut term = terminal();
    term.parse(format!("{}\x1b[2;2H{}", sixel(4, 3), sixel(2, 1)).as_bytes());
    let area = |p: &Placement| (p.line, p.rows, p.col, p.cols, p.skip);
    let mut areas: Vec<_> = term.image_placements().iter().map(area).collect();
    areas.sort_unstable();
    let around = [(0, 1, 0, 4, (0, 0)), (1, 1, 0, 1, (0, 1)), (1, 1, 1, 2, (0, 0))];
    assert_eq!(areas[..3], around);
    assert_eq!(areas[3..], [(1, 1, 3, 1, (3, 1)), (2, 1, 0, 4, (0, 2))]);
    // Through a transparent one the old one shows.
    let mut term = terminal();
    term.parse(format!("{}\x1b[2;2H\x1bP7;1q!20~\x1b\\", sixel(4, 3)).as_bytes());
    assert_eq!(term.image_placements().len(), 2);
}

/// The cells that placements hanging on cells cover, a row a line: how many of them do.
fn covered(term: &Terminal<Replies>) -> Vec<String> {
    let first = term.screen_line(0);
    let count = |line: u64, col: u16| {
        let covers = |p: &&Placement| {
            (p.line..p.line + u64::from(p.rows)).contains(&line)
                && (p.col..p.col + p.cols).contains(&col)
        };
        term.image_placements().iter().filter(covers).count()
    };
    let row = |line| (0..COLS).map(|col| count(line, col).to_string()).collect();
    (first..first + u64::from(ROWS)).map(row).collect()
}

/// `image`, which keeps what is under its transparent parts.
fn transparent(image: &str) -> String {
    image.replace("P7;0q", "P7;1q")
}

#[test]
fn a_transparent_image_takes_from_the_ones_below_only_the_cells_without_them() {
    let mut term = terminal();
    // The first and the last of 30 cells are written over: the other 28 still show.
    term.parse(format!("{}\x1b[Ha\x1b[3;10Hb\x1b[H", sixel(10, 3)).as_bytes());
    term.parse(transparent(&sixel(10, 3)).as_bytes());
    let zero = "0000000000";
    assert_eq!(covered(&term), ["1222222222", "2222222222", "2222222221", zero, zero]);
    // Holes of several shapes, and an image that covers a part of them.
    let mut term = terminal();
    term.parse(sixel(10, 4).as_bytes());
    term.parse(b"\x1b[1;3H\x1b[2X\x1b[2;3H\x1b[2X\x1b[2;7H\x1b[X\x1b[4;1H\x1b[K\x1b[1;2H");
    term.parse(transparent(&sixel(8, 4)).as_bytes());
    assert_eq!(covered(&term), ["1211222221", "1211221221", "1222222221", "1111111111", zero]);
    let skips = |p: &Placement| (p.image != 1 || p.skip.0 == p.col).then_some(());
    assert!(term.image_placements().iter().all(|p| skips(p).is_some()));
}

#[test]
fn an_image_under_too_many_holes_stays_whole() {
    let scrollback = Scrollback::new(ScrollbackConfig::new(100, 1_024).unwrap());
    let mut term = Terminal::new(Size::new(80, 40), scrollback, Replies::default());
    term.set_image_room(&ImageRoom::new(DEFAULT_IMAGE_BYTES));
    term.set_cell_size((10, 12));
    let holes = |rows: std::ops::Range<usize>| -> String {
        let hole = |row: usize, col: usize| format!("\x1b[{};{}H ", row + 1, 2 * col + 1 + row % 2);
        rows.flat_map(|row| (0..40).map(move |col| hole(row, col))).collect()
    };
    let show = |term: &mut Terminal<Replies>, rows: usize| {
        term.parse(format!("\x1b[2J\x1b[?80h{}{}", sixel(80, 30), holes(0..rows)).as_bytes());
        term.parse(transparent(&sixel(80, 30)).as_bytes());
        let newest = term.image_placements().last().unwrap().image;
        let is_old = |p: &&Placement| p.image != newest;
        let old: Vec<_> = term.image_placements().iter().filter(is_old).cloned().collect();
        let cells: usize = old.iter().map(|p| usize::from(p.rows) * usize::from(p.cols)).sum();
        (old.len(), cells)
    };
    assert_eq!(show(&mut term, 2), (2 * 40 + 1, 80 * 30 - 2 * 40), "cut");
    assert_eq!(show(&mut term, 30), (1, 80 * 30), "not lost");
}

#[test]
fn clearing_the_screen_removes_its_images_and_clearing_the_history_the_rest() {
    let mut term = terminal();
    term.parse(format!("{}{}", sixel(1, 1), "\r\n".repeat(6)).as_bytes());
    term.parse(format!("{}\x1b[2J", sixel(1, 1)).as_bytes());
    assert_eq!(rows(&term), [(-2, 1, 0)]);
    term.parse(b"\x1b[3J");
    assert_eq!(rows(&term), []);
    term.parse(format!("{}\x1bc", sixel(1, 1)).as_bytes());
    assert_eq!(rows(&term), []);
}

#[test]
fn the_alternate_screen_has_images_of_its_own() {
    let mut term = terminal();
    term.parse(sixel(1, 1).as_bytes());
    let first = term.image_placements().to_vec();
    term.parse(format!("\x1b[?1049h{}", sixel(2, 8)).as_bytes());
    assert_eq!(rows(&term), [(0, 5, 3)], "no history: what scrolled off the top is lost");
    term.resize(Size::new(COLS, 3)).unwrap();
    assert_eq!(rows(&term), [(0, 5, 3)]);
    term.parse(b"\x1b[?1049l");
    assert_eq!(term.image_placements(), first);
}

#[test]
fn a_scroll_region_moves_and_cuts_the_images_inside() {
    let mut term = terminal();
    term.parse(format!("\x1b[2;4r\x1b[2;1H{}\x1b[4;1H\n", sixel(2, 2)).as_bytes());
    assert_eq!(rows(&term), [(1, 1, 1)]);
    assert_eq!(
        cells(&term),
        ["..........", "##........", "..........", "..........", ".........."]
    );
    term.parse(b"\x1b[2;1H\x1b[L\x1b[2L");
    assert_eq!(rows(&term), [], "pushed past the bottom margin");
}

#[test]
fn a_reflow_moves_images_with_their_text_and_cuts_them_at_the_new_edge() {
    let mut term = terminal();
    term.parse("0123456789abcdef\r\n".repeat(4).as_bytes());
    term.parse(format!("ab{}\r\nend", sixel(6, 2)).as_bytes());
    let pushed = term.scrollback().pushed_lines();
    assert_eq!(term.image_placements()[0].line, 8);
    term.resize(Size::new(5, ROWS)).unwrap();
    // Every line above takes four rows now instead of two, and new numbers.
    assert_eq!(term.image_placements()[0].line, pushed + 16);
    assert_eq!(cells(&term)[2..], ["..###", "..###", "....."]);
    assert!(term.dump().contains("02 |ab   |\n03 |     |\n04 |end"), "{}", term.dump());
    term.resize(Size::new(COLS, ROWS)).unwrap();
    assert_eq!(cells(&term)[2..], ["..###.....", "..###.....", ".........."]);
}

#[test]
fn an_interrupted_reflow_keeps_images_on_their_rows() {
    let mut term = terminal_with(5_000);
    let marked = |term: &Terminal<Replies>| {
        let line = term.image_placements()[0].line - term.scrollback().dropped_lines();
        let mut cursor = ferrum_scrollback::LineCursor::new();
        let line = usize::try_from(line).unwrap();
        term.scrollback().read_line(line, &mut cursor).unwrap().unwrap().text.clone()
    };
    term.parse("0123456789abcdef\r\n".repeat(2_000).as_bytes());
    term.parse(format!("mark{}\r\n", sixel(1, 1)).as_bytes());
    term.parse("0123456789abcdef\r\n".repeat(10).as_bytes());
    assert_eq!(marked(&term), "mark ");
    let mut asked = 0;
    let stop = &mut || {
        asked += 1;
        asked == 2
    };
    term.resize_until(Size::new(8, ROWS), stop).unwrap();
    assert_eq!(marked(&term), "mark ");
    term.reflow_until(&mut || false).unwrap();
    assert_eq!(marked(&term), "mark ");
}

#[test]
fn images_off_means_ignored_and_not_announced() {
    let mut term = terminal();
    assert_eq!(replies(&mut term, "\x1b[c"), "\\x1b[?62;4;22c");
    assert_eq!(replies(&mut term, "\x1b[?1;1S\x1b[?2;1S"), "\\x1b[?1;0;256S\\x1b[?2;0;100;60S");
    assert_eq!(
        replies(&mut term, "\x1b[?1;3;16S\x1b[?2;9S\x1b[?3;1S"),
        "\\x1b[?1;3;0S\\x1b[?2;2;0S\\x1b[?3;1;0S"
    );
    assert_eq!(replies(&mut term, "\x1b[14t\x1b[16t"), "\\x1b[4;60;100t\\x1b[6;12;10t");
    term.set_image_room(&ImageRoom::new(0));
    assert_eq!(replies(&mut term, "\x1b[c\x1b[?1;1S"), "\\x1b[?62;22c");
    assert_eq!(term.parse_step(sixel(1, 1).as_bytes()).1, None);
    assert_eq!((term.image_version(), cursor(&term)), (0, (0, 0)));
}

#[test]
fn the_owner_decodes_the_image_before_what_follows_it() {
    let mut term = terminal();
    let bytes = format!("{}tail", sixel(1, 1));
    let (used, pause) = term.parse_step(bytes.as_bytes());
    assert_eq!((used, pause), (bytes.len() - 5, Some(Pause::Image)));
    let job = term.take_image_job().unwrap();
    assert!(term.take_image_job().is_none());
    let (key, picture) = term.image_decoded(job.run()).unwrap();
    assert!(term.has_image(key));
    assert!(picture.pixels.len() <= DEFAULT_IMAGE_BYTES);
    assert!(term.image_decoded(Err(ferrum_vt::ImageError::Abandoned)).is_none());
    term.retain_images(|_| false);
    assert_eq!(term.image_placements(), []);
    term.parse(b"\\tail");
    assert!(term.dump().contains("tail"));
}

#[test]
fn a_cancelled_or_broken_sixel_string_shows_nothing() {
    let mut term = terminal();
    term.parse(b"\x1bP7q~~\x18a\x1bPq\x1b\\b\x1bPq!99999~\x1b\\c");
    assert_eq!(term.image_placements(), []);
    assert!(term.dump().contains("|abc"));
}

#[test]
fn the_number_of_images_is_bounded() {
    let mut term = terminal_with(5_000);
    term.parse(format!("{}\r\n", sixel(1, 1)).repeat(2 * MAX_IMAGES).as_bytes());
    assert_eq!(term.image_placements().len(), MAX_IMAGES);
    const { assert!(MAX_IMAGES <= MAX_PLACEMENTS) };
}

#[test]
fn the_oldest_place_of_an_image_goes_first_whatever_is_above_it() {
    let mut term = terminal();
    term.parse(b"\x1b_Ga=t,i=1,q=2,s=1,v=1;AAAA/w==\x1b\\");
    let place = |id: usize, z: i32| format!("\x1b_Ga=p,i=1,q=2,C=1,p={id},z={z}\x1b\\");
    let all: String = (1..=MAX_PLACEMENTS).map(|id| place(id, 5)).collect();
    // The newest one is the lowest.
    term.parse(format!("\x1b[1;1H{}\x1b[2;1H{}", place(5_000, 9), all).as_bytes());
    let zs = |term: &Terminal<Replies>| -> Vec<i32> {
        term.image_placements().iter().map(|p| p.z).collect()
    };
    assert_eq!(zs(&term), [5; MAX_PLACEMENTS], "the first one was the oldest");
    term.parse(format!("{}{}", place(6_000, -1), place(6_001, 7)).as_bytes());
    let zs = zs(&term);
    assert_eq!((zs.len(), zs[0], zs[zs.len() - 1]), (MAX_PLACEMENTS, -1, 7));
}
