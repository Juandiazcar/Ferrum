//! `docs/user/compat.md` lists every sequence of xterm that is not implemented (`docs/05` §9): these
//! are, and they have no answer and change nothing.

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{Event, EventSink, Size, Terminal};

const COMPAT: &str = include_str!("../../../docs/user/compat.md");

/// How the page names a sequence, and one of its forms.
const IGNORED: &[(&str, &str)] = &[
    // Requests: a program that sends one waits for the answer.
    ("`CSI Ps x`", "\x1b[x\x1b[1x"),
    ("`CSI 11 t`", "\x1b[11t"),
    ("`13`", "\x1b[13t\x1b[13;2t"),
    ("`15`", "\x1b[15t"),
    ("`19 t`", "\x1b[19t"),
    ("`CSI 20 t`", "\x1b[20t"),
    ("`CSI 21 t`", "\x1b[21t"),
    ("`CSI ? 15 n`", "\x1b[?15n"),
    ("`25`", "\x1b[?25n"),
    ("`26`", "\x1b[?26n"),
    ("`53`", "\x1b[?53n"),
    ("`55`", "\x1b[?55n"),
    ("`56`", "\x1b[?56n"),
    ("`62`", "\x1b[?62n"),
    ("`63`", "\x1b[?63;1n"),
    ("`75`", "\x1b[?75n"),
    ("`85 n`", "\x1b[?85n"),
    ("`CSI ? 996 n`", "\x1b[?996n"),
    ("`CSI ... * y`", "\x1b[1;1;1;1;1;1*y"),
    ("`CSI Ps $ w`", "\x1b[1$w\x1b[2$w"),
    ("`CSI Ps $ u`", "\x1b[1$u"),
    ("`CSI Ps ' |`", "\x1b[1'|"),
    ("`CSI # |`", "\x1b[1;1;1;1#|"),
    ("`CSI # R`", "\x1b[#R"),
    ("`CSI ? Ps m`", "\x1b[?4m"),
    ("`CSI > Ps t`", "\x1b[>1t"),
    ("`DCS + Q`", "\x1bP+Q6d61\x1b\\"),
    ("`ESC Z`", "\x1bZ"),
    // Settings.
    ("`CSI 1 t` to `9 t`", "\x1b[1t\x1b[2t\x1b[3;0;0t\x1b[4;9;9t\x1b[8;9;9t\x1b[9;1t"),
    ("`CSI Ps t` from 24 on", "\x1b[24t\x1b[36t"),
    ("`CSI 22/23 t`", "\x1b[22t\x1b[23t"),
    ("`CSI Ps ; Ps \" p`", "\x1b[61;1\"p"),
    ("`ESC SP F`", "\x1b F"),
    ("`G`", "\x1b G"),
    ("`L`", "\x1b L"),
    ("`M`", "\x1b M"),
    ("`N`", "\x1b N"),
    ("`ESC # 3`", "\x1b#3"),
    ("`# 4`", "\x1b#4"),
    ("`# 5`", "\x1b#5"),
    ("`# 6`", "\x1b#6"),
    ("`ESC % @`", "\x1b%@"),
    ("`ESC % G`", "\x1b%G"),
    ("`ESC -`", "\x1b-A"),
    ("`ESC .`", "\x1b.A"),
    ("`ESC /`", "\x1b/A"),
    ("`ESC |`", "\x1b|"),
    ("`ESC }`", "\x1b}"),
    ("`ESC ~`", "\x1b~"),
    ("`ESC 6`", "\x1b6"),
    ("`ESC 9`", "\x1b9"),
    ("`ESC F`", "\x1bF"),
    ("`ESC V`", "\x1bV"),
    ("`ESC W`", "\x1bW"),
    ("`ESC l`", "\x1bl"),
    ("`ESC m`", "\x1bm"),
    ("`CSI Ps SP @`", "\x1b[1 @"),
    ("`CSI Ps SP A`", "\x1b[1 A"),
    ("`CSI Ps ' }`", "\x1b[1'}"),
    ("`CSI Ps ' ~`", "\x1b[1'~"),
    ("`CSI ? 5 W`", "\x1b[?5W"),
    ("`CSI # {`", "\x1b[#{"),
    ("`CSI # }`", "\x1b[#}"),
    ("`CSI # P`", "\x1b[#P"),
    ("`CSI # Q`", "\x1b[#Q"),
    ("`CSI ? Ps s`", "\x1b[?1s"),
    ("`CSI ? Ps r`", "\x1b[?1r"),
    ("`CSI > Ps s`", "\x1b[>1s"),
    ("`CSI > Ps T`", "\x1b[>1T"),
    ("`CSI > Ps p`", "\x1b[>1p"),
    ("`CSI Ps i`", "\x1b[5i\x1b[?5i"),
    ("`CSI Ps ' z`", "\x1b[1'z"),
    ("`CSI Ps ' {`", "\x1b[1'{"),
    ("`CSI ... ' w`", "\x1b[1;1;1;1'w"),
    ("`CSI Ps $ |`", "\x1b[80$|"),
    ("`CSI Ps * |`", "\x1b[24*|"),
    ("`CSI Ps * x`", "\x1b[2*x"),
    ("`CSI Ps $ }`", "\x1b[1$}"),
    ("`CSI Ps $ ~`", "\x1b[1$~"),
    ("`CSI Ps q`", "\x1b[1q"),
    ("`CSI Ps SP t`", "\x1b[1 t"),
    ("`CSI Ps SP u`", "\x1b[1 u"),
    ("`DCS Ps | `", "\x1bP0;1|17/17\x1b\\"),
    ("`OSC 3`", "\x1b]3;A=b\x07"),
    ("`13` to `19`", "\x1b]13;?\x07\x1b]14;?\x07\x1b]15;?\x07\x1b]17;?\x07\x1b]19;?\x07"),
    ("`22`", "\x1b]22;hand\x07"),
    ("`50`", "\x1b]50;?\x07"),
    ("`CSI ? Ps $ p`", "\x1b[?2;4;8;45;66;67;1001;1034;1039;2031h"),
    ("ANSI 2 and 12", "\x1b[2;12h"),
];

#[derive(Default)]
struct Log(Vec<String>);

impl EventSink for Log {
    fn event(&mut self, event: Event<'_>) {
        self.0.push(format!("{event:?}"));
    }
}

#[test]
fn what_is_ignored_is_in_the_user_documentation() {
    let config = Scrollback::new(ScrollbackConfig::default());
    let mut term = Terminal::new(Size::new(20, 4), config, Log::default());
    term.parse(b"x");
    let state = |term: &Terminal<Log>| {
        let rows: Vec<String> = (0..4).map(|y| format!("{:?}", term.grid().row(y))).collect();
        (format!("{rows:?} {:?}", term.cursor()), term.sink().0.clone())
    };
    let before = state(&term);
    // A `|` in a table's cell is escaped.
    let names = IGNORED.iter().map(|(name, _)| name.replace('|', "\\|"));
    let missing: Vec<String> = names.filter(|name| !COMPAT.contains(name.as_str())).collect();
    for (name, bytes) in IGNORED {
        term.parse(bytes.as_bytes());
        assert_eq!(state(&term), before, "{name}");
    }
    assert_eq!(missing, Vec::<String>::new(), "not in docs/user/compat.md");
}
