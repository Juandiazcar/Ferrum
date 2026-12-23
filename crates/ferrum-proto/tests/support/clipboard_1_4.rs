//! The messages protocol 1.4 adds (the selection and the clipboard), for the golden bytes of
//! `golden.rs`.

use ferrum_proto::{
    CellRef, CellWidth, ClientMessage, ClipboardRequest, ClipboardTarget, DaemonMessage, Point,
    RowBlock, RowRegion, SelectAction, SelectionKind, SelectionShape, SelectionSpan, SessionId,
    StablePoint, Style, Text,
};

const SESSION: SessionId = SessionId(7);

fn span() -> SelectionSpan {
    SelectionSpan {
        start: Point { line: -3, col: 4 },
        end: Point { line: 2, col: 79 },
        shape: SelectionShape::Linear,
    }
}

/// A row soft-wrapped into the next one.
fn wrapped() -> RowBlock {
    let cell = CellRef { text: "u", width: CellWidth::Single, style: Style::default() };
    let mut block = RowBlock::new();
    block.push_wrapped_row(0, 1, [cell]).unwrap();
    block
}

/// The client messages of 1.4.
pub(crate) fn client() -> Vec<(&'static str, ClientMessage)> {
    use ClientMessage as M;
    let point = StablePoint { numbering: 2, line: 70_000, col: 9 };
    let start = SelectAction::Start { point, kind: SelectionKind::Word };
    let select = |action| M::SelectStable { session_id: SESSION, action };
    vec![
        ("copy_selection", M::CopySelection { session_id: SESSION, request: 8 }),
        (
            "clipboard_reply",
            M::ClipboardReply { session_id: SESSION, request: 3, text: Text::new("hi") },
        ),
        ("select_stable_start", select(start)),
        ("select_stable_extend", select(SelectAction::Extend(point))),
        ("select_stable_clear", select(SelectAction::Clear)),
    ]
}

/// The daemon messages of 1.4.
pub(crate) fn daemon() -> Vec<(&'static str, DaemonMessage)> {
    use DaemonMessage as M;
    let store =
        ClipboardRequest::Store { target: ClipboardTarget::Clipboard, text: Text::new("x") };
    vec![
        ("selection", M::Selection { session_id: SESSION, span: Some(span()) }),
        ("selection_none", M::Selection { session_id: SESSION, span: None }),
        (
            "selection_text",
            M::SelectionText { request: 8, text: Text::new("ls -la"), is_truncated: false },
        ),
        ("clipboard_store", M::Clipboard { session_id: SESSION, request: store }),
        (
            "wrapped_row",
            M::Rows { session_id: SESSION, region: RowRegion::Screen, rows: wrapped() },
        ),
        ("screen_top", M::ScreenTop { session_id: SESSION, numbering: 2, line: 70_000 }),
    ]
}

/// The selection shapes.
pub(crate) fn shapes() -> Vec<(&'static str, SelectionShape)> {
    vec![("linear", SelectionShape::Linear), ("block", SelectionShape::Block)]
}

/// The clipboard targets.
pub(crate) fn targets() -> Vec<(&'static str, ClipboardTarget)> {
    vec![("clipboard", ClipboardTarget::Clipboard), ("primary", ClipboardTarget::Primary)]
}

/// The clipboard requests.
pub(crate) fn requests() -> Vec<(&'static str, ClipboardRequest)> {
    let store = ClipboardRequest::Store { target: ClipboardTarget::Primary, text: Text::new("p") };
    let load = ClipboardRequest::Load { request: 3, target: ClipboardTarget::Clipboard };
    vec![("store", store), ("load", load)]
}
