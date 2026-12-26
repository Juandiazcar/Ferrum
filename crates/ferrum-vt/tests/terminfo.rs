//! `xterm-ferrum` (`FR-TERM-001`) says only what the terminal does.

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_testkit::terminfo;
use ferrum_vt::{Event, EventSink, Mode, Size, Terminal};

#[derive(Default)]
struct Replies(Vec<u8>);

impl EventSink for Replies {
    fn event(&mut self, event: Event<'_>) {
        if let Event::Reply(bytes) = event {
            self.0.extend_from_slice(bytes);
        }
    }
}

fn terminal() -> Terminal<Replies> {
    let history = Scrollback::new(ScrollbackConfig::default());
    Terminal::new(Size::new(20, 4), history, Replies::default())
}

/// `\E[?6;1c` as the start, the middle's bytes and the end a pattern of the entry allows.
fn fits(answer: &[u8], (start, middle, end): (&str, &str, &str)) -> bool {
    let rest = answer.strip_prefix(start.as_bytes()).and_then(|a| a.strip_suffix(end.as_bytes()));
    rest.is_some_and(|rest| !rest.is_empty() && rest.iter().all(|b| middle.as_bytes().contains(b)))
}

#[test]
fn the_answers_are_the_ones_the_entry_expects() {
    let caps = terminfo::strings();
    let answer = |question: &str| {
        let mut term = terminal();
        term.parse(&caps[question]);
        term.sink().0.clone()
    };
    assert_eq!(caps["u8"], b"\x1b[?%[;0123456789]c");
    assert!(fits(&answer("u9"), ("\x1b[?", ";0123456789", "c")), "{:?}", answer("u9"));
    let pattern = String::from_utf8(caps["rv"].clone()).unwrap().replace("\\[", "[");
    assert_eq!(answer("RV"), pattern.as_bytes());
    assert_eq!(caps["xr"], b"\x1bP>\\|Ferrum [0-9A-Za-z.+-]+\x1b\\\\");
    let version = answer("XR");
    let middle = &version[..version.len() - 2]; // the string terminator
    let middle = String::from_utf8(middle.to_vec()).unwrap().to_lowercase();
    let allowed = "0123456789abcdefghijklmnopqrstuvwxyz.+-";
    assert!(fits(middle.as_bytes(), ("\x1bp>|ferrum ", allowed, "")), "{version:?}");
}

#[test]
fn every_mode_it_sets_is_one_the_terminal_has() {
    let caps = terminfo::strings();
    let pairs = [
        ("smcup", "rmcup"),
        ("smkx", "rmkx"),
        ("smir", "rmir"),
        ("rmam", "smam"),
        ("BE", "BD"),
        ("fe", "fd"),
        ("civis", "cnorm"),
    ];
    for (set, reset) in pairs {
        let mut term = terminal();
        term.parse(&caps[set]);
        assert_ne!(term.modes(), Mode::default(), "{set}");
        term.parse(&caps[reset]);
        assert_eq!(term.modes(), Mode::default(), "{reset}");
    }
    assert_eq!(
        (&caps["smcup"][..], &caps["rmcup"][..]),
        (&b"\x1b[?1049h"[..], &b"\x1b[?1049l"[..])
    );
}

/// Margins at the sides, blinking text, printing, memory lock and the meta mode. The entry of
/// another terminal (`use`) would bring what each system says of it.
#[test]
fn what_the_terminal_does_not_do_is_left_out() {
    let caps = terminfo::strings();
    for name in [
        "use", "smglr", "smglp", "smgrp", "smgl", "smgr", "mgc", "blink", "mc0", "mc4", "mc5",
        "mc5i", "meml", "memu", "km", "smm", "rmm",
    ] {
        assert!(!caps.contains_key(name), "{name}");
    }
    let attributes = String::from_utf8(caps["sgr"].clone()).unwrap();
    assert!(!attributes.contains("%p4"), "sgr's fourth is blink: {attributes:?}");
}
