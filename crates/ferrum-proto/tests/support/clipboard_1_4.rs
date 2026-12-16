//! The messages protocol 1.4 adds (the selection and the clipboard), for the golden bytes of
//! `golden.rs`.

use ferrum_proto::{
    ClientMessage, ClipboardRequest, ClipboardTarget, DaemonMessage, Point, SelectionShape,
    SelectionSpan, SessionId, Text,
};

const SESSION: SessionId = SessionId(7);

fn span() -> SelectionSpan {
    SelectionSpan {
        start: Point { line: -3, col: 4 },
        end: Point { line: 2, col: 79 },
        shape: SelectionShape::Linear,
    }
}

/// The client messages of 1.4.
pub(crate) fn client() -> Vec<(&'static str, ClientMessage)> {
    use ClientMessage as M;
    vec![
        ("copy_selection", M::CopySelection { session_id: SESSION, request: 8 }),
        ("clipboard_reply", M::ClipboardReply { session_id: SESSION, text: Text::new("hi") }),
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
    vec![("store", store), ("load", ClipboardRequest::Load { target: ClipboardTarget::Clipboard })]
}
