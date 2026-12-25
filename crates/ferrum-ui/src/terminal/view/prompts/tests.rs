//! Prompt navigation in one view: one question at a time, one prompt per press.

use ferrum_proto::Modes;

use super::super::tests::{TOP, view};
use super::*;

/// The number of the question in `out`, and the line it is about.
fn asked(out: &[Action]) -> Option<(u64, u64)> {
    out.iter().find_map(|action| match action {
        Action::ListPrompts { request, line, .. } => Some((*request, *line)),
        _ => None,
    })
}

/// The daemon's answer about `line`, with prompts at `lines`.
fn answer(
    view: &mut TerminalView,
    (request, line): (u64, u64),
    lines: &[u64],
) -> (Jumped, Vec<Action>) {
    let list = PromptList {
        request,
        numbering: 0,
        first_line: 0,
        previous: lines.iter().copied().rfind(|prompt| *prompt < line),
        next: lines.iter().copied().find(|prompt| *prompt > line),
        lines,
    };
    let mut out = Vec::new();
    let jumped = view.prompts_listed(&list, &mut out);
    (jumped, out)
}

fn press(view: &mut TerminalView, toward: Toward) -> Vec<Action> {
    let mut out = Vec::new();
    view.jump_prompt(toward, &mut out);
    out
}

fn first_line(view: &TerminalView) -> u64 {
    view.view_start().unwrap().1
}

const PROMPTS: [u64; 4] = [5, 40, 90, TOP + 3];

#[test]
fn jumps_put_the_prompt_on_the_first_row_and_come_back_to_the_live_screen() {
    let (mut view, _) = view(Modes::default());
    for expected in [90, 40, 5, 5] {
        let question = asked(&press(&mut view, Toward::Older)).unwrap();
        assert_eq!(question.1, first_line(&view));
        assert_eq!(answer(&mut view, question, &PROMPTS).0, Jumped::Shown);
        assert_eq!(first_line(&view), expected);
    }
    for expected in [40, 90, TOP, TOP] {
        let question = asked(&press(&mut view, Toward::Newer)).unwrap();
        let _jumped = answer(&mut view, question, &PROMPTS);
        assert_eq!(first_line(&view), expected, "a prompt on the live screen: the live screen");
    }
}

/// A held key: the presses made while a question is out are done one after the other.
#[test]
fn presses_wait_for_the_answer_and_none_is_lost() {
    let (mut view, _) = view(Modes::default());
    let mut question = asked(&press(&mut view, Toward::Older)).unwrap();
    for _ in 0..3 {
        assert_eq!(press(&mut view, Toward::Older).len(), 0, "one question at a time");
    }
    assert_eq!(press(&mut view, Toward::Newer).len(), 0, "takes one of them back");
    for expected in [90, 40] {
        let (_, out) = answer(&mut view, question, &PROMPTS);
        assert_eq!(first_line(&view), expected);
        question = asked(&out).unwrap();
    }
    let (_, out) = answer(&mut view, question, &PROMPTS);
    assert_eq!((first_line(&view), asked(&out)), (5, None), "three presses, three prompts");
}

#[test]
fn a_session_with_no_prompts_says_so_and_the_scrollbar_does_not() {
    let (mut view, _) = view(Modes::default());
    let question = asked(&press(&mut view, Toward::Older)).unwrap();
    assert_eq!(answer(&mut view, question, &[]), (Jumped::NoPrompts, vec![]));
    let mut out = Vec::new();
    view.ask_prompts(&mut out); // for the marks only
    assert_eq!(answer(&mut view, asked(&out).unwrap(), &[]).0, Jumped::Shown);
}

/// A new screen (a resize renumbers the lines) forgets the question: its answer is ignored and
/// the next press asks again.
#[test]
fn an_answer_about_an_older_screen_is_ignored() {
    let (mut view, _) = view(Modes::default());
    let question = asked(&press(&mut view, Toward::Older)).unwrap();
    view.forget_prompts();
    assert_eq!(answer(&mut view, question, &PROMPTS), (Jumped::Ignored, vec![]));
    let question = asked(&press(&mut view, Toward::Older)).unwrap();
    view.select.top = Some((1, TOP));
    assert_eq!(answer(&mut view, question, &PROMPTS), (Jumped::Ignored, vec![]));
    assert_eq!(first_line(&view), TOP);
}

#[test]
fn the_alternate_screen_does_not_scroll_to_a_prompt() {
    let (mut view, _) = view(Modes::ALT_SCREEN);
    let question = asked(&press(&mut view, Toward::Older)).unwrap();
    let (_, out) = answer(&mut view, question, &PROMPTS);
    assert_eq!((first_line(&view), out.len()), (TOP, 0));
}
