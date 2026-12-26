//! `docs/user/compat.md` lists every sequence of xterm that is not implemented (`docs/05` §9), as
//! `ctlseqs` of xterm patch 413 has them. A row that names this file is one of those below: what it
//! lists is sent here, and has no answer and changes nothing.

use std::collections::BTreeSet;

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{Event, EventSink, Size, Terminal};

const COMPAT: &str = include_str!("../../../docs/user/compat.md");
/// How the page names this file.
const HERE: &str = "`tests/ignored.rs`";

/// How a row of the page starts, and what it lists: the name there and the bytes. The first of a
/// range has those in between.
type Listed = (&'static str, &'static [(&'static str, &'static str)]);

const IGNORED: &[Listed] = &[
    (
        "Title and icon reports",
        &[
            ("CSI 21 t", "\x1b[21t"),
            ("CSI 20 t", "\x1b[20t"),
            ("CSI 22 t", "\x1b[22t\x1b[22;0t\x1b[22;1t\x1b[22;2t"),
            ("23 t", "\x1b[23t\x1b[23;0t\x1b[23;1t\x1b[23;2t"),
            ("CSI # S", "\x1b[#S"),
        ],
    ),
    (
        "Window reports",
        &[
            ("CSI 11 t", "\x1b[11t"),
            ("13", "\x1b[13t\x1b[13;2t"),
            ("15", "\x1b[15t"),
            ("19 t", "\x1b[19t"),
        ],
    ),
    (
        "Window changes",
        &[
            (
                "CSI 1 t",
                "\x1b[1t\x1b[2t\x1b[3;0;0t\x1b[4;9;9t\x1b[5t\x1b[6t\x1b[7t\x1b[8;9;9t\x1b[9;1t",
            ),
            ("10 t", "\x1b[10;1t"),
            ("CSI Ps t", "\x1b[24t\x1b[36t"),
            ("CSI Ps $ |", "\x1b[80$|"),
            ("CSI Ps * |", "\x1b[24*|"),
        ],
    ),
    ("Terminal parameters", &[("CSI Ps x", "\x1b[x\x1b[1x"), ("ESC Z", "\x1bZ")]),
    (
        "Status of the printer",
        &[
            ("CSI ? 15 n", "\x1b[?15n"),
            ("25", "\x1b[?25n"),
            ("26", "\x1b[?26n"),
            ("53", "\x1b[?53n"),
            ("55", "\x1b[?55n"),
            ("56", "\x1b[?56n"),
            ("62", "\x1b[?62n"),
            ("63", "\x1b[?63;1n"),
            ("75", "\x1b[?75n"),
            ("85 n", "\x1b[?85n"),
            ("CSI ? 996 n", "\x1b[?996n"),
        ],
    ),
    (
        "Reports of the screen",
        &[
            ("CSI ... * y", "\x1b[1;1;1;1;1;1*y"),
            ("CSI Ps # y", "\x1b[1#y"),
            ("CSI Ps $ w", "\x1b[1$w\x1b[2$w"),
            ("DCS Ps $ t", "\x1bP2$t3/9\x1b\\"),
            ("CSI Ps $ u", "\x1b[1$u"),
            ("CSI \" v", "\x1b[\"v"),
            ("CSI # |", "\x1b[1;1;1;1#|"),
            ("CSI # R", "\x1b[#R"),
        ],
    ),
    (
        "Reports of options",
        &[
            ("CSI ? Ps m", "\x1b[?4m"),
            ("CSI > Ps g", "\x1b[>4g"),
            ("CSI ? e", "\x1b[?e"),
            ("CSI & u", "\x1b[&u"),
            ("DCS + Q", "\x1bP+Q6d61\x1b\\"),
            ("OSC 60", "\x1b]60\x07"),
            ("61", "\x1b]61;allowColorOps\x07"),
            ("62", "\x1b]62;allowColorOps\x07"),
        ],
    ),
    (
        "The locator",
        &[
            ("CSI Ps ' z", "\x1b[1'z"),
            ("CSI Ps ' {", "\x1b[1'{"),
            ("CSI ... ' w", "\x1b[1;1;1;1'w"),
            ("CSI Ps ' |", "\x1b[1'|"),
        ],
    ),
    (
        "Conformance level",
        &[
            ("CSI Ps ; Ps \" p", "\x1b[61;1\"p"),
            ("ESC SP F", "\x1b F"),
            ("G", "\x1b G"),
            ("L", "\x1b L"),
            ("M", "\x1b M"),
            ("N", "\x1b N"),
        ],
    ),
    (
        "Lines of double",
        &[("ESC # 3", "\x1b#3"), ("# 4", "\x1b#4"), ("# 5", "\x1b#5"), ("# 6", "\x1b#6")],
    ),
    (
        "Character sets besides",
        &[
            (
                "ESC (",
                "\
            \x1b(C\x1b(5\x1b(H\x1b(7\x1b(K\x1b(Q\x1b(9\x1b(R\x1b(f\x1b(Y\x1b(Z\x1b(4\x1b(\">\
            \x1b(%2\x1b(%6\x1b(%=\x1b(=\x1b(`\x1b(E\x1b(6\x1b(<\x1b(>\x1b(\"4\x1b(\"?\x1b(%0\
            \x1b(%5\x1b(&4\x1b(I\x1b(J\x1b(%3\x1b(&5",
            ),
            (
                "ESC )",
                "\
            \x1b)C\x1b)5\x1b)H\x1b)7\x1b)K\x1b)Q\x1b)9\x1b)R\x1b)f\x1b)Y\x1b)Z\x1b)4\x1b)\">\
            \x1b)%2\x1b)%6\x1b)%=\x1b)=\x1b)`\x1b)E\x1b)6\x1b)<\x1b)>\x1b)\"4\x1b)\"?\x1b)%0\
            \x1b)%5\x1b)&4\x1b)I\x1b)J\x1b)%3\x1b)&5",
            ),
            (
                "ESC *",
                "\
            \x1b*C\x1b*5\x1b*H\x1b*7\x1b*K\x1b*Q\x1b*9\x1b*R\x1b*f\x1b*Y\x1b*Z\x1b*4\x1b*\">\
            \x1b*%2\x1b*%6\x1b*%=\x1b*=\x1b*`\x1b*E\x1b*6\x1b*<\x1b*>\x1b*\"4\x1b*\"?\x1b*%0\
            \x1b*%5\x1b*&4\x1b*I\x1b*J\x1b*%3\x1b*&5",
            ),
            (
                "ESC +",
                "\
            \x1b+C\x1b+5\x1b+H\x1b+7\x1b+K\x1b+Q\x1b+9\x1b+R\x1b+f\x1b+Y\x1b+Z\x1b+4\x1b+\">\
            \x1b+%2\x1b+%6\x1b+%=\x1b+=\x1b+`\x1b+E\x1b+6\x1b+<\x1b+>\x1b+\"4\x1b+\"?\x1b+%0\
            \x1b+%5\x1b+&4\x1b+I\x1b+J\x1b+%3\x1b+&5",
            ),
            ("ESC -", "\x1b-A\x1b-B\x1b-F\x1b-H\x1b-L\x1b-M"),
            ("ESC .", "\x1b.A\x1b.B\x1b.F\x1b.H\x1b.L\x1b.M"),
            ("ESC /", "\x1b/A\x1b/B\x1b/F\x1b/H\x1b/L\x1b/M"),
            ("ESC |", "\x1b|"),
            ("ESC }", "\x1b}"),
            ("ESC ~", "\x1b~"),
            ("DCS Ps ! u", "\x1bP1!uA\x1b\\"),
            ("ESC % @", "\x1b%@"),
            ("ESC % G", "\x1b%G"),
        ],
    ),
    (
        "Columns",
        &[
            ("ESC 6", "\x1b6"),
            ("ESC 9", "\x1b9"),
            ("CSI Ps SP @", "\x1b[1 @"),
            ("CSI Ps SP A", "\x1b[1 A"),
            ("CSI Ps ' }", "\x1b[1'}"),
            ("CSI Ps ' ~", "\x1b[1'~"),
            ("CSI ? 5 W", "\x1b[?5W"),
        ],
    ),
    (
        "`ESC F`",
        &[
            ("ESC F", "\x1bF"),
            ("ESC V", "\x1bV"),
            ("ESC W", "\x1bW"),
            ("ESC l", "\x1bl"),
            ("ESC m", "\x1bm"),
        ],
    ),
    (
        "Stacks of styles",
        &[
            ("CSI # {", "\x1b[#{"),
            ("CSI # }", "\x1b[#}"),
            ("CSI # p", "\x1b[#p"),
            ("CSI # q", "\x1b[#q"),
            ("CSI # P", "\x1b[#P"),
            ("CSI # Q", "\x1b[#Q"),
            ("CSI ? Ps s", "\x1b[?1s"),
            ("CSI ? Ps r", "\x1b[?1r"),
        ],
    ),
    (
        "Other options of xterm",
        &[
            ("CSI > Ps e", "\x1b[>1e"),
            ("CSI > Ps f", "\x1b[>4;1f"),
            ("CSI > Ps n", "\x1b[>1n"),
            ("CSI > Ps p", "\x1b[>1p"),
            ("CSI > Ps s", "\x1b[>1s"),
            ("CSI > Ps t", "\x1b[>1t"),
            ("CSI > Ps T", "\x1b[>1T"),
            ("CSI 7 SP q", "\x1b[7 q"),
            ("CSI Ps SP t", "\x1b[1 t"),
            ("CSI Ps SP u", "\x1b[1 u"),
            ("CSI Ps * x", "\x1b[2*x"),
            ("CSI Ps $ }", "\x1b[1$}"),
            ("CSI Ps $ ~", "\x1b[1$~"),
            ("CSI ... , |", "\x1b[1;2;3,|"),
            ("CSI ... , }", "\x1b[1;2;3,}"),
            ("CSI Ps q", "\x1b[1q"),
            ("CSI Ps ^", "\x1b[1^"),
        ],
    ),
    (
        "Printing",
        &[
            ("CSI Ps i", "\x1b[i\x1b[5i"),
            ("CSI ? Ps i", "\x1b[?5i"),
            ("DCS Ps |", "\x1bP0;1|17/17\x1b\\"),
            ("DCS + p", "\x1bP+p787465726d\x1b\\"),
        ],
    ),
    (
        "The other modes",
        &[("2", "\x1b[2h\x1b[2l"), ("12", "\x1b[12h\x1b[12l"), ("CSI ? Ps $ p", PRIVATE_MODES)],
    ),
    (
        "Fonts, frames",
        &[
            ("10", "\x1b[10;11;12;13;14;15;16;17;18;19m"),
            ("20", "\x1b[20m"),
            ("26", "\x1b[26m"),
            ("50", "\x1b[50;51m"),
            ("52", "\x1b[52m"),
            ("54", "\x1b[54m"),
            ("60", "\x1b[60;61;62;63;64m"),
            ("65", "\x1b[65m"),
            ("73", "\x1b[73;74m"),
            ("75", "\x1b[75m"),
        ],
    ),
    (
        "X properties",
        &[
            ("OSC 3", "\x1b]3;A=b\x07"),
            ("5", "\x1b]5;0;?\x07"),
            ("6", "\x1b]6;0;1\x07"),
            (
                "13",
                "\x1b]13;?\x07\x1b]14;?\x07\x1b]15;?\x07\x1b]16;?\x07\x1b]17;?\x07\x1b]18;?\x07",
            ),
            ("19", "\x1b]19;?\x07"),
            ("22", "\x1b]22;hand\x07"),
            ("46", "\x1b]46;a.log\x07"),
            ("50", "\x1b]50;?\x07"),
            ("105", "\x1b]105\x07"),
            ("106", "\x1b]106;0;1\x07"),
            ("113", "\x1b]113\x07\x1b]114\x07\x1b]115\x07\x1b]116\x07\x1b]117\x07\x1b]118\x07"),
            ("119", "\x1b]119\x07"),
        ],
    ),
    (
        "Other names for the title",
        &[
            ("OSC 21", "\x1b]21;a\x07"),
            ("OSC I", "\x1b]I;a\x07"),
            ("OSC l", "\x1b]l;a\x07"),
            ("OSC L", "\x1b]L;a\x07"),
        ],
    ),
    ("The start of highlight", &[("CSI Ps ; Ps ; Ps ; Ps ; Ps T", "\x1b[1;2;1;1;3T")]),
    (
        "Rectangles",
        &[
            ("CSI ... $ v", "\x1b[1;1;1;3;1;2;1;1$v"),
            ("CSI ... $ x", "\x1b[69;1;1;2;2$x"),
            ("CSI ... $ z", "\x1b[1;1;2;2$z"),
            ("CSI ... $ {", "\x1b[1;1;2;2${"),
            ("CSI ... $ r", "\x1b[1;1;2;2;1$r"),
            ("CSI ... $ t", "\x1b[1;1;2;2;1$t"),
        ],
    ),
    (
        "ReGIS",
        &[
            ("DCS Ps p", "\x1bP0pS(E)\x1b\\"),
            ("CSI ? 38 h", "\x1b[?38h"),
            ("CSI ? 2 l", "\x1b[?2l"),
        ],
    ),
];

/// The modes of xterm that DECRQM answers with 0, set and then reset.
const PRIVATE_MODES: &str = "\
    \x1b[?2;4;8;10;13;14;18;19;30;35;38;41;42;43;44;45;46;66;67;69;95;1001;1005;1010;\
    1011;1014;1015;1016;1020;1021;1022;1023;1034;1035;1036;1037;1039;1040;1041;1042;\
    1043;1044;1045;1046;1050;1051;1052;1053;1060;1061;2001;2002;2003;2005;2006;2031h\
    \x1b[?2;4;8;10;13;14;18;19;30;35;38;41;42;43;44;45;46;66;67;69;95;1001;1005;1010;\
    1011;1014;1015;1016;1020;1021;1022;1023;1034;1035;1036;1037;1039;1040;1041;1042;\
    1043;1044;1045;1046;1050;1051;1052;1053;1060;1061;2001;2002;2003;2005;2006;2031l";

#[derive(Default)]
struct Log(Vec<String>);

impl EventSink for Log {
    fn event(&mut self, event: Event<'_>) {
        self.0.push(format!("{event:?}"));
    }
}

/// Nothing of it is as at the start: text, a style, a tab stop, margins, character sets, colors.
const BEFORE: &[u8] = b"\x1b]2;title\x07\x1b]4;1;#123456\x07\x1b[2;3r\x1b[2;4H\x1bH\x1b)0\x1b*A\
    \x1b[1;31mab\x1b[1;7Hcd\x1b[4 q\x1b[>1u\x1b[2;8H";
/// What shows a change that has not shown yet: each character set (two by a single shift), the tab
/// stops, a full line, a scroll in the margins, and how the terminal answers.
const AFTER: [&[u8]; 6] = [
    b"",
    b"q#\xc3\xa9\x0eq#\x0fq\x1bnq#\x1boq#\x0f\x1bNq#\x1bOq#",
    b"\r\t1\t2\t3",
    b"\r0123456789012345678901234567890123456789012\x08\x085",
    b"\n\n\n4",
    b"\x1b[?25$p\x1b[?996$p\x1b[c\x1b[6n\x1bP$qm\x1b\\",
];

/// All that can be told of a terminal that was sent `bytes`.
fn state_after(bytes: &str) -> String {
    let history = Scrollback::new(ScrollbackConfig::default());
    let mut term = Terminal::new(Size::new(40, 8), history, Log::default());
    term.parse(BEFORE);
    term.parse(bytes.as_bytes());
    let states = AFTER.map(|more| {
        term.parse(more);
        format!(
            "{} {:?} {:?} {} {:?} {:?} {:?}\n",
            term.dump(),
            term.title(),
            term.cwd(),
            term.keyboard_flags().bits(),
            term.cursor_style(),
            (0..=255).map(|index| term.palette().entry(index)).collect::<Vec<_>>(),
            term.sink().0,
        )
    });
    states.concat()
}

#[test]
fn what_is_ignored_has_no_answer_and_changes_nothing() {
    let untouched = state_after("");
    for (row, sequences) in IGNORED {
        for (name, bytes) in *sequences {
            assert_eq!(state_after(bytes), untouched, "{row}: {name}");
        }
    }
}

/// The test above can only fail if it sees each kind of change.
#[test]
fn a_change_of_any_kind_is_seen() {
    let untouched = state_after("");
    let changes = [
        "\x1b(0",
        "\x1b)B",
        "\x1b*0",
        "\x1b+0",
        "\x1bH",
        "\x1b[3g",
        "\x1b[r",
        "\x1b[4h",
        "\x1b[?1h",
        "\x1b[3m",
        "\x1b[T",
        "\x1b]2;a\x07",
        "\x1b]4;7;#000000\x07",
        "\x1b[c",
        "\x1b[2 q",
        "\x1b[<u",
        "\x1b[C",
    ];
    for change in changes {
        assert_ne!(state_after(change), untouched, "{change:?}");
    }
}

/// The cells of `line`, a row of a table, its `|` unescaped.
fn cells(line: &str) -> Vec<String> {
    line.replace("\\|", "\0").split('|').map(|cell| cell.trim().replace('\0', "|")).collect()
}

/// The page and this file list the same, row by row.
#[test]
fn what_is_ignored_is_in_the_user_documentation() {
    let (_, rows) = COMPAT.split_once("### Not implemented").unwrap();
    let citing: Vec<Vec<String>> =
        rows.lines().filter(|row| row.contains(HERE)).map(cells).collect();
    assert_eq!(citing.len(), IGNORED.len(), "rows that name this file");
    for (row, sequences) in IGNORED {
        let found = citing.iter().find(|cells| cells[1].starts_with(row));
        let listed = found.unwrap_or_else(|| panic!("no row {row}"));
        // Every other piece between two backticks is a name.
        let named: BTreeSet<&str> = listed[1].split('`').skip(1).step_by(2).collect();
        let sent: BTreeSet<&str> = sequences.iter().map(|(name, _)| *name).collect();
        assert_eq!(named, sent, "{row}");
    }
}

/// `CSI 14 ; 2 t` asks for the size with the frame of the window, which the terminal does not know.
#[test]
fn the_size_of_the_window_is_that_of_its_text() {
    assert_eq!(state_after("\x1b[14;2t"), state_after("\x1b[14t"));
    assert_ne!(state_after("\x1b[14t"), state_after(""));
}
