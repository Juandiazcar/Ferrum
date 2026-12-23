//! The connection to the X server (`x11rb`, in Rust alone: no `libxcb`), whose events drive the
//! two state machines. The owner's window lives as long as the connection. Requests wait for the
//! server only (as every X11 program does), never for another program.

use std::io;
use std::os::fd::AsFd as _;
use std::time::Instant;

use x11rb::connection::Connection as _;
use x11rb::cookie::Cookie;
use x11rb::errors::{ConnectionError, ReplyError, ReplyOrIdError};
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask, PropMode,
    Property as State, PropertyNotifyEvent, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::fetch::{Answer, Fetches};
use super::owner::{Owner, Request};
use super::{Atom, Atoms, Follow, Property, Server, Value, Window};
use crate::clipboard::format::Format;
use crate::clipboard::linux::Backend;
use crate::clipboard::{Board, Clipboard, Content, Finished, Images};
use crate::ipc::Watch;

/// The server's clock is not known: "now" (ICCCM §2.1).
const CURRENT_TIME: u32 = 0;
/// The name of the property where answers to Ferrum's reads are put.
const TRANSFER: &str = "FERRUM_CLIPBOARD";

/// The clipboard of an X11 display.
pub(in crate::clipboard) struct X11 {
    link: Link,
    atoms: Atoms,
    owner: Owner,
    fetches: Fetches,
    finished: Vec<Finished>,
}

/// The connection and Ferrum's window on it.
struct Link {
    connection: RustConnection,
    root: Window,
    /// The window that owns the selections.
    window: Window,
    /// The property where owners put their answers.
    transfer: Atom,
    /// The server's time of the last change of `window`'s property ([`X11::server_time`]).
    time: Option<u32>,
    is_broken: bool,
}

impl X11 {
    /// Connects to `DISPLAY`.
    pub(in crate::clipboard) fn connect() -> io::Result<Self> {
        let (connection, screen) = RustConnection::connect(None).map_err(io::Error::other)?;
        let screen = connection.setup().roots.get(screen);
        let root = screen.ok_or_else(|| io::Error::other("no such X screen"))?.root;
        let atoms = atoms(&connection).map_err(io::Error::other)?;
        let transfer = atoms.transfer;
        let mut link = Link { connection, root, window: 0, transfer, time: None, is_broken: false };
        link.window = link.open_window().ok_or_else(|| io::Error::other("no X window"))?;
        let (owner, fetches, finished) = (Owner::default(), Fetches::default(), Vec::new());
        Ok(Self { link, atoms, owner, fetches, finished })
    }

    /// Serves every event that arrived.
    fn serve(&mut self) {
        while let Some(event) = self.link.next_event() {
            self.event(event);
        }
    }

    /// Sends the requests made. While the server takes no more, `x11rb` reads its events
    /// meanwhile, and `watch` does not tell of those: they are served too, until none is left.
    fn send(&mut self) {
        loop {
            let flushed = self.link.connection.flush();
            self.link.note(flushed);
            let Some(event) = self.link.next_event() else { return };
            self.event(event);
            self.serve();
        }
    }

    fn event(&mut self, event: Event) {
        let now = Instant::now();
        let server = (&mut self.link, &self.atoms);
        match event {
            Event::SelectionRequest(asked) => {
                let request = Request {
                    requestor: asked.requestor,
                    selection: asked.selection,
                    target: asked.target,
                    property: asked.property,
                    time: asked.time,
                };
                self.owner.request(server, &request, now);
            }
            Event::SelectionClear(lost) => {
                if let Some(board) = self.atoms.board(lost.selection) {
                    self.owner.lose(board);
                }
            }
            Event::SelectionNotify(given) => {
                let (window, target, property) = (given.requestor, given.target, given.property);
                let answer = Answer { window, target, property };
                self.finished.extend(self.fetches.answered(server, answer));
            }
            Event::PropertyNotify(changed) => self.changed(changed, now),
            // A requestor that is gone: its transfer ends by its deadline.
            Event::Error(error) => tracing::debug!(kind = ?error.error_kind, "an X11 error"),
            _ => {}
        }
    }

    /// A property changed: Ferrum's own, one a requestor took or one an owner put.
    fn changed(&mut self, changed: PropertyNotifyEvent, now: Instant) {
        let (window, property) = (changed.window, changed.atom);
        if window == self.link.window {
            self.link.time = Some(changed.time);
        } else if changed.state == State::DELETE {
            self.owner.taken(&mut self.link, (window, property), now);
        } else if property == self.atoms.transfer {
            self.finished.extend(self.fetches.part((&mut self.link, &self.atoms), window));
        }
    }

    /// The server's time, which taking a selection needs (ICCCM §2.1): told with the change of a
    /// property that nothing is appended to.
    fn server_time(&mut self) -> Result<u32, ReplyError> {
        let (window, atom) = (self.link.window, self.atoms.transfer);
        let string = self.atoms.target(Format::Latin1);
        let connection = &self.link.connection;
        connection.change_property8(PropMode::APPEND, window, atom, string, &[])?.check()?;
        self.serve();
        Ok(self.link.time.take().unwrap_or(CURRENT_TIME))
    }

    /// Takes `selection`; whether Ferrum owns it then, and since when.
    fn take(&mut self, selection: Atom) -> Result<Option<u32>, ReplyError> {
        let since = self.server_time()?;
        let (connection, window) = (&self.link.connection, self.link.window);
        connection.set_selection_owner(window, selection, since)?.check()?;
        let owner = connection.get_selection_owner(selection)?.reply()?.owner;
        Ok((owner == window).then_some(since))
    }
}

impl Clipboard for X11 {
    fn read(&mut self, token: u64, board: Board, images: Images) -> Option<Content> {
        self.serve(); // another program may have taken it
        if let Some(text) = self.owner.text(board) {
            return Some(Content::Text(text.to_owned()));
        }
        let to = (token, self.atoms.selection(board));
        self.fetches.start((&mut self.link, &self.atoms), to, images, Instant::now())
    }

    fn write(&mut self, board: Board, text: &str) -> bool {
        match self.take(self.atoms.selection(board)) {
            Ok(Some(since)) => {
                self.owner.hold(board, text, since);
                true
            }
            Ok(None) => {
                tracing::warn!("another program took the clipboard");
                false
            }
            Err(error) => {
                tracing::warn!(%error, "the clipboard could not be written");
                self.link.is_broken |= matches!(error, ReplyError::ConnectionError(_));
                false
            }
        }
    }

    fn watch(&self) -> Option<Watch<'_>> {
        Some(self.link.connection.stream().as_fd())
    }

    fn deadline(&self) -> Option<Instant> {
        self.fetches.deadline().into_iter().chain(self.owner.deadline()).min()
    }

    fn advance(&mut self) -> Vec<Finished> {
        let now = Instant::now();
        self.serve();
        self.finished.extend(self.fetches.expire(&mut self.link, now));
        self.owner.expire(&mut self.link, now);
        self.send();
        if self.link.is_broken {
            self.finished.extend(self.fetches.fail());
        }
        std::mem::take(&mut self.finished)
    }
}

impl Backend for X11 {
    fn is_broken(&self) -> bool {
        self.link.is_broken
    }
}

impl Link {
    fn next_event(&mut self) -> Option<Event> {
        let event = self.connection.poll_for_event();
        self.note(event).flatten()
    }

    /// The value of `result`; an error of the connection ends it. A request's own errors arrive
    /// as events.
    fn note<T>(&mut self, result: Result<T, ConnectionError>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                if !self.is_broken {
                    tracing::warn!(%error, "the connection to the X server is lost");
                }
                self.is_broken = true;
                None
            }
        }
    }

    fn create_window(&self) -> Result<Window, ReplyOrIdError> {
        let window = self.connection.generate_id()?;
        let events = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        let (parent, class) = (self.root, WindowClass::INPUT_ONLY);
        // Never mapped: it only carries properties and events.
        let _sent =
            self.connection.create_window(0, window, parent, 0, 0, 1, 1, 0, class, 0, &events)?;
        Ok(window)
    }
}

impl Server for Link {
    fn open_window(&mut self) -> Option<Window> {
        match self.create_window() {
            Ok(window) => Some(window),
            Err(error) => {
                tracing::warn!(%error, "no X window for the clipboard");
                self.is_broken = true;
                None
            }
        }
    }

    fn close_window(&mut self, window: Window) {
        let sent = self.connection.destroy_window(window).map(drop);
        self.note(sent);
    }

    fn ask(&mut self, window: Window, selection: Atom, target: Atom) {
        let to = self.transfer;
        let sent = self
            .connection
            .convert_selection(window, selection, target, to, CURRENT_TIME)
            .map(drop);
        self.note(sent);
    }

    fn property(&mut self, window: Window, property: Atom, limit: usize) -> Property {
        let words = u32::try_from(limit.div_ceil(4)).unwrap_or(u32::MAX);
        let asked = self.connection.get_property(false, window, property, 0u32, 0, words);
        match asked.map_err(ReplyError::from).and_then(Cookie::reply) {
            Ok(reply) if reply.type_ == 0 => Property::Absent,
            Ok(reply) if reply.bytes_after > 0 || reply.value.len() > limit => Property::TooLong,
            Ok(reply) => Property::Value(reply.type_, reply.value),
            Err(ReplyError::ConnectionError(error)) => {
                self.note::<()>(Err(error));
                Property::Absent
            }
            Err(ReplyError::X11Error(_)) => Property::Absent, // the window is gone
        }
    }

    fn delete(&mut self, window: Window, property: Atom) {
        let sent = self.connection.delete_property(window, property).map(drop);
        self.note(sent);
    }

    fn put(&mut self, (window, property): (Window, Atom), kind: Atom, value: Value<'_>) {
        let (mode, connection) = (PropMode::REPLACE, &self.connection);
        let sent = match value {
            Value::Bytes(bytes) => connection.change_property8(mode, window, property, kind, bytes),
            Value::Words(words) => {
                connection.change_property32(mode, window, property, kind, words)
            }
        };
        let sent = sent.map(drop);
        self.note(sent);
    }

    fn follow(&mut self, window: Window, follow: Follow) {
        let events = match follow {
            Follow::Start => EventMask::PROPERTY_CHANGE,
            Follow::Stop => EventMask::NO_EVENT,
        };
        let wanted = ChangeWindowAttributesAux::new().event_mask(events);
        let sent = self.connection.change_window_attributes(window, &wanted).map(drop);
        self.note(sent);
    }

    fn answer(&mut self, request: &Request, property: Atom) {
        let notify = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property,
        };
        let to = request.requestor;
        let sent = self.connection.send_event(false, to, EventMask::NO_EVENT, notify).map(drop);
        self.note(sent);
    }
}

/// The atoms of the protocol, asked for together.
fn atoms(connection: &RustConnection) -> Result<Atoms, ReplyError> {
    let ask = |name: &str| connection.intern_atom(false, name.as_bytes());
    let names = ["CLIPBOARD", "TARGETS", "MULTIPLE", "TIMESTAMP", "INCR", "ATOM_PAIR", TRANSFER];
    let cookies = names.map(ask);
    let formats = Format::ALL.map(|format| ask(format.name()));
    let mut found = [0; 7];
    for (atom, cookie) in found.iter_mut().zip(cookies) {
        *atom = cookie?.reply()?.atom;
    }
    let mut known = [0; Format::ALL.len()];
    for (atom, cookie) in known.iter_mut().zip(formats) {
        *atom = cookie?.reply()?.atom;
    }
    let [clipboard, targets, multiple, timestamp, incr, atom_pair, transfer] = found;
    let (primary, atom, integer) =
        (AtomEnum::PRIMARY.into(), AtomEnum::ATOM.into(), AtomEnum::INTEGER.into());
    Ok(Atoms {
        clipboard,
        primary,
        targets,
        multiple,
        timestamp,
        incr,
        atom,
        atom_pair,
        integer,
        transfer,
        formats: known,
    })
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
