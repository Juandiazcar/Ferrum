//! The connection to the compositor. Its descriptor and the pipes of the transfers are in one
//! `epoll` set, whose own descriptor is what the thread waits for. Opening the connection, a read
//! and a write wait for the compositor (as the X11 ones for their server); no call waits for
//! another program.

use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use std::time::Instant;

use rustix::event::epoll::EventFlags;
use wayland_client::backend::{ObjectId, WaylandError};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, DispatchError, EventQueue};

use super::offers::Offers;
use super::pipes::Pipes;
use super::protocol::{Device, Offer, device};
use super::waiting::{Pipe, Waiting};
use crate::clipboard::format::{Format, Formats};
use crate::clipboard::linux::Backend;
use crate::clipboard::{Board, Clipboard, Content, Finished, Images};
use crate::ipc::Watch;

/// The MIME types a text is offered as: Wayland's, X11's (through `XWayland`) and the plain one.
const OFFERED: [Format; 3] = [Format::PlainUtf8, Format::Utf8, Format::Plain];

/// A text Ferrum offers on a board, until its source is cancelled.
struct Held {
    source: ObjectId,
    board: Board,
    text: Arc<str>,
}

/// What the compositor's events change.
#[derive(Default)]
pub(super) struct State {
    pub(super) offers: Offers<ObjectId, Box<dyn Offer>>,
    /// The seat's clipboard is gone.
    pub(super) is_finished: bool,
    /// The newest of a board is the one on it.
    held: Vec<Held>,
    /// Pipes programs want a text of Ferrum's written to.
    asked: Vec<(OwnedFd, Arc<str>)>,
}

impl State {
    /// `board` holds the offer `key` now.
    pub(super) fn select(&mut self, board: Board, key: Option<&ObjectId>) {
        self.offers.select(board, key).iter().for_each(|offer| offer.destroy());
    }

    /// A program asks for the text of `source` as `mime`.
    pub(super) fn asked(&mut self, source: &ObjectId, mime: &str, pipe: OwnedFd) {
        let held = self.held.iter().find(|held| held.source == *source);
        if let Some(held) = held.filter(|_| Format::named(mime).is_some()) {
            self.asked.push((pipe, Arc::clone(&held.text)));
        }
    }

    /// Another source took the place of `source`.
    pub(super) fn lose(&mut self, source: &ObjectId) {
        self.held.retain(|held| held.source != *source);
    }

    fn text(&self, board: Board) -> Option<&str> {
        self.held.iter().rev().find(|held| held.board == board).map(|held| &*held.text)
    }
}

/// The clipboard of a Wayland compositor with a data-control protocol.
pub(in crate::clipboard) struct Wayland {
    queue: EventQueue<State>,
    connection: Connection,
    device: Box<dyn Device>,
    state: State,
    pipes: Pipes<Pipe, Pipe>,
    /// The connection's descriptor and the pipes'.
    waiting: Waiting,
    is_broken: bool,
}

impl Wayland {
    /// Connects to the compositor of `WAYLAND_DISPLAY`.
    pub(in crate::clipboard) fn connect() -> io::Result<Self> {
        let connection = Connection::connect_to_env().map_err(io::Error::other)?;
        let (globals, mut queue) =
            registry_queue_init::<State>(&connection).map_err(io::Error::other)?;
        let handle = queue.handle();
        let seat: WlSeat = globals.bind(&handle, 1..=1, ()).map_err(io::Error::other)?;
        let device = device(&globals, &handle, &seat)
            .ok_or_else(|| io::Error::other("the compositor has no data-control protocol"))?;
        let mut state = State::default();
        // What the boards hold now is told at once.
        queue.roundtrip(&mut state).map_err(io::Error::other)?;
        let waiting = Waiting::new(connection.backend().poll_fd())?;
        let (pipes, is_broken) = (Pipes::default(), false);
        Ok(Self { queue, connection, device, state, pipes, waiting, is_broken })
    }

    /// Handles every event that arrived, then starts the transfers they ask for.
    fn serve(&mut self) {
        let dispatched = self.dispatch();
        self.handle(dispatched);
    }

    /// [`Self::serve`] once the compositor did what was asked and told what changed before: a read
    /// right after another program copied does not ask for what that replaced.
    fn settle(&mut self) {
        let settled = self.queue.roundtrip(&mut self.state).and_then(|_| self.dispatch());
        self.handle(settled);
    }

    fn handle(&mut self, dispatched: Result<(), DispatchError>) {
        if let Err(error) = dispatched {
            if !self.is_broken {
                tracing::warn!(%error, "the connection to the compositor is lost");
            }
            self.is_broken = true;
        }
        self.is_broken |= self.state.is_finished;
        for (pipe, text) in std::mem::take(&mut self.state.asked) {
            if let Err(error) = self.send(pipe, text) {
                tracing::debug!(kind = ?error.kind(), "a program could not be given the clipboard");
            }
        }
    }

    fn dispatch(&mut self) -> Result<(), DispatchError> {
        loop {
            self.queue.dispatch_pending(&mut self.state)?;
            self.flush()?;
            let Some(guard) = self.queue.prepare_read() else { continue };
            let read = match guard.read() {
                Ok(read) => read,
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => 0,
                Err(error) => return Err(error.into()),
            };
            if read == 0 && self.queue.dispatch_pending(&mut self.state)? == 0 {
                return Ok(());
            }
        }
    }

    /// Sends the requests made; what a full socket does not take goes with the next flush.
    fn flush(&self) -> Result<(), WaylandError> {
        match self.connection.flush() {
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            result => result,
        }
    }

    /// Writes `text` to `pipe` without blocking.
    fn send(&mut self, pipe: OwnedFd, text: Arc<str>) -> io::Result<()> {
        let pipe = self.waiting.pipe(pipe, EventFlags::OUT)?;
        self.pipes.write(pipe, text, Instant::now());
        Ok(())
    }

    /// Asks the owner of `board` to write it to a pipe, read for `token`; the content at once
    /// when there is nothing to wait for.
    fn receive(
        &mut self,
        token: u64,
        board: Board,
        wanted: Formats,
    ) -> io::Result<Option<Content>> {
        let Some((offer, format)) = self.state.offers.best(board, wanted) else {
            return Ok(Some(Content::Empty));
        };
        if !self.pipes.can_read() {
            return Err(io::Error::other("too many reads wait for their owners"));
        }
        let (reader, writer) = io::pipe()?;
        // The other end stays as programs expect it, blocking: only this end's flag is set.
        let reader = self.waiting.pipe(reader.into(), EventFlags::IN)?;
        offer.receive(format.name(), writer.as_fd());
        self.flush().map_err(io::Error::other)?;
        self.pipes.read(token, (format, reader), Instant::now());
        Ok(None)
    }
}

impl Clipboard for Wayland {
    fn read(&mut self, token: u64, board: Board, images: Images) -> Option<Content> {
        self.settle(); // another program may have taken it
        if let Some(text) = self.state.text(board) {
            return Some(Content::Text(text.to_owned()));
        }
        self.receive(token, board, Formats::readable(images)).unwrap_or_else(|error| {
            tracing::warn!(%error, "the clipboard could not be read");
            Some(Content::Failed)
        })
    }

    fn write(&mut self, board: Board, text: &str) -> bool {
        if !self.state.offers.has(board) {
            return true; // a compositor without the primary selection: nothing to do
        }
        let mimes = OFFERED.map(Format::name);
        let source = self.device.offer(board, &mimes, &self.queue.handle());
        self.state.held.push(Held { source, board, text: text.into() });
        self.settle();
        !self.is_broken
    }

    fn watch(&self) -> Option<Watch<'_>> {
        Some(self.waiting.as_fd())
    }

    fn deadline(&self) -> Option<Instant> {
        self.pipes.deadline()
    }

    fn advance(&mut self) -> Vec<Finished> {
        self.serve();
        let mut finished = self.pipes.turn(Instant::now());
        if self.is_broken {
            finished.extend(self.pipes.fail());
        }
        finished
    }
}

impl Backend for Wayland {
    fn is_broken(&self) -> bool {
        self.is_broken
    }
}
