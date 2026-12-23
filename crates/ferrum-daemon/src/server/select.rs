//! A client's selection of a session (protocol 1.4, WP-11, `crate::selection`): `SelectStable` starts,
//! extends and ends it, the frames carry the cells to paint. The points name stable lines of the
//! numbering the client last got (`ScreenTop`); while the lines are renumbered (a resize
//! asked for and not applied to its end) and for the points of an older numbering, it does
//! nothing, so a selection never names other lines than those the user saw.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ferrum_proto::{
    CLIPBOARD_MINOR, DaemonMessage, SelectAction, SelectionKind, SessionId, StablePoint,
};
use ferrum_vt::{Point, Selection};

use super::Daemon;
use crate::client::Client;
use crate::encode::Term;
use crate::selection::{LongLine, Selected, Walk, point_in};
use crate::session::guarded;
use crate::view::View;
use crate::worker::{Job, WalkJob};

/// What a session failed while a client selected in it reports.
const FAILED_IN_SELECT: &str = "internal error while selecting text";

impl Daemon {
    /// A client changes its selection of session `id`; the cells to paint follow the next frame.
    pub(super) fn select(&mut self, client: u64, id: SessionId, action: SelectAction) {
        let Some(session) = self.sessions.get(&id) else { return };
        let Some(view) = self.clients.get_mut(&client).and_then(|c| c.views.get_mut(&id)) else {
            return;
        };
        if action == SelectAction::Clear {
            view.end_selection();
            return self.schedule_frame(id);
        }
        let seen = view.screen_top.map(|(numbering, _)| numbering);
        let is_current = seen == Some(session.numbering) && !session.is_renumbering();
        let Some(term) = session.term.as_deref().filter(|_| is_current) else { return };
        let word_chars = &self.config.settings.terminal.word_characters;
        let numbering = session.numbering;
        let Some(walk) = guarded(|| change(view, (term, numbering), action, word_chars)) else {
            return self.fail_session(id, FAILED_IN_SELECT);
        };
        if let Some(walk) = walk {
            self.submit_walk((client, id), walk);
        }
        self.schedule_frame(id);
    }

    /// The worker looks for the logical line under `at`.
    fn submit_walk(
        &mut self,
        (client, id): (u64, SessionId),
        (at, cancel): (Point, Arc<AtomicBool>),
    ) {
        let Some(term) = self.sessions.get(&id).and_then(|s| s.term.as_deref()) else { return };
        let Some(source) = guarded(|| term.copy_source()) else {
            return self.fail_session(id, FAILED_IN_SELECT);
        };
        let job = WalkJob { client, session: id, source, at, cancel };
        self.submit(Job::Walk(Box::new(job)));
    }

    /// The worker found a logical line: it starts the selection or extends it, then the drag
    /// that went on meanwhile is caught up with. A walk that no view waits for is ignored.
    pub(super) fn walked(
        &mut self,
        (client, id): (u64, SessionId),
        line: Option<Selection>,
        cancel: &Arc<AtomicBool>,
    ) {
        let Some(term) = self.sessions.get(&id).and_then(|s| s.term.as_deref()) else { return };
        let Some(c) = self.clients.get_mut(&client) else { return };
        let Some(view) = c.views.get_mut(&id) else { return };
        if !view.walk.as_ref().is_some_and(|walk| walk.job.is(cancel)) {
            return;
        }
        let word_chars = &self.config.settings.terminal.word_characters;
        let Some(next) = guarded(|| end_walk(view, term, line, word_chars)) else {
            return self.fail_session(id, FAILED_IN_SELECT);
        };
        match next {
            Some(at) => self.submit_walk((client, id), (at, Arc::clone(cancel))),
            None => c.copies.resolve(cancel, view.selection),
        }
        self.schedule_frame(id);
    }

    /// Ends every selection of session `id`.
    pub(super) fn end_selections(&mut self, id: SessionId) {
        for client in self.clients.values_mut() {
            if let Some(view) = client.views.get_mut(&id) {
                view.end_selection();
            }
        }
    }

    /// The lines of session `id` were renumbered (a reflow, or a new terminal): no selection and
    /// no line number a client has names a line any more. The next frame carries the new top.
    pub(super) fn renumbered(&mut self, id: SessionId) {
        if let Some(session) = self.sessions.get_mut(&id) {
            session.numbering = session.numbering.wrapping_add(1);
        }
        self.end_selections(id);
        for client in self.clients.values_mut() {
            if let Some(view) = client.views.get_mut(&id) {
                view.screen_top = None;
            }
        }
    }
}

/// Applies `action` to the view's selection; a point of another numbering than `numbering`
/// changes nothing. Returns the walk to start, if the line there is too long to walk here.
fn change(
    view: &mut View,
    (term, numbering): (&Term, u32),
    action: SelectAction,
    word_chars: &str,
) -> Option<(Point, Arc<AtomicBool>)> {
    let known = |point: StablePoint| (point.numbering == numbering).then(|| point_in(term, point));
    match action {
        SelectAction::Start { point, kind } => {
            let at = known(point)?;
            view.end_selection();
            match Selected::start(term, at, kind, word_chars) {
                Ok(selected) => view.selection = Some(selected),
                Err(LongLine) => return Some(begin_walk(view, at)),
            }
            None
        }
        SelectAction::Extend(point) => {
            let at = known(point)?;
            if let Some(walk) = &mut view.walk {
                walk.next = Some(at);
                return None;
            }
            extend(view, term, at, word_chars).err().map(|LongLine| begin_walk(view, at))
        }
        // Cleared by the caller.
        _ => None,
    }
}

fn begin_walk(view: &mut View, at: Point) -> (Point, Arc<AtomicBool>) {
    let walk = view.walk.insert(Walk::new(at));
    (at, walk.job.flag())
}

/// Extends the selection to `at`, or starts one there.
fn extend(view: &mut View, term: &Term, at: Point, word_chars: &str) -> Result<(), LongLine> {
    if let Some(selected) = &mut view.selection {
        return selected.extend(term, at, word_chars);
    }
    view.selection = Some(Selected::start(term, at, SelectionKind::Simple, word_chars)?);
    Ok(())
}

/// The walk of `view` found `line`. Returns where to walk next, if the drag went on to another
/// long line.
fn end_walk(
    view: &mut View,
    term: &Term,
    line: Option<Selection>,
    word_chars: &str,
) -> Option<Point> {
    let walk = view.walk.as_mut()?;
    let next = walk.next.take();
    if let Some(line) = line {
        match &mut view.selection {
            Some(selected) => selected.extend_over(walk.at, &line),
            None => view.selection = Some(Selected::of(term, line)),
        }
        if let (Some(at), Some(selected)) = (next, &mut view.selection)
            && selected.extend(term, at, word_chars) == Err(LongLine)
        {
            walk.at = at;
            return Some(at);
        }
    }
    view.walk = None;
    None
}

/// Sends `view`'s selection when it differs from what the client has (protocol 1.4).
pub(super) fn send_selection(client: &mut Client, term: &Term, id: SessionId, view: &mut View) {
    if !client.speaks(CLIPBOARD_MINOR) {
        return;
    }
    let span = view.selection.and_then(|selected| selected.span(term));
    if span.is_none() {
        view.selection = None; // ended with its screen
    }
    if span != view.sent_selection {
        view.sent_selection = span;
        client.send(&DaemonMessage::Selection { session_id: id, span });
    }
}
