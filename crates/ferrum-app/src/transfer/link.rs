//! The helper's own connection to the running daemon, for the part of a transfer the daemon does
//! (protocol 1.5). The daemon's state and events that arrive on it are read and dropped.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferrum_platform::ipc::Until;
use ferrum_project::transfer::TransferFailure;
use ferrum_proto::{
    ClientMessage, DaemonMessage, Refusal, RefusalReason, TRANSFER_MINOR, TransferResult,
};

use super::Step;
use crate::ipc::{Connector as _, DaemonConnector, FrameReader, Wire, hello_frame};

/// The one request of a connection.
pub(super) const REQUEST: u64 = 1;

/// A greeted connection.
pub(super) struct Link {
    wire: Arc<dyn Wire>,
    reader: FrameReader,
    messages: VecDeque<DaemonMessage>,
}

impl Link {
    /// Connects to the daemon of the run directory `runtime`; it is not started here, as the UI
    /// is connected to it.
    pub(super) fn open(runtime: &Path) -> Step<Self> {
        let mut connector = DaemonConnector {
            runtime: runtime.to_path_buf(),
            daemon: (PathBuf::new(), &[]),
            started: None,
        };
        let (wire, nonce) = connector.connect().map_err(|_| TransferFailure::Stopped)?;
        let hello = hello_frame(nonce).map_err(|_| TransferFailure::Failed)?;
        wire.write_all(&hello).map_err(|_| TransferFailure::Stopped)?;
        let mut link = Self { wire, reader: FrameReader::default(), messages: VecDeque::new() };
        loop {
            match link.next()? {
                DaemonMessage::Welcome { protocol_version } => {
                    let is_new = protocol_version.minor >= TRANSFER_MINOR;
                    return if is_new { Ok(link) } else { Err(TransferFailure::OldDaemon) };
                }
                DaemonMessage::Refused(Refusal {
                    reason: RefusalReason::VersionMismatch, ..
                }) => return Err(TransferFailure::OldDaemon),
                DaemonMessage::Refused(_) => return Err(TransferFailure::Stopped),
                _ => {}
            }
        }
    }

    /// Sends `message`, whose request is [`REQUEST`], and waits for its result.
    pub(super) fn ask(mut self, message: &ClientMessage) -> Step<()> {
        self.send(message)?;
        loop {
            if let DaemonMessage::Transferred { request: REQUEST, result } = self.next()? {
                return match result {
                    TransferResult::Done => Ok(()),
                    TransferResult::Busy => Err(TransferFailure::Busy),
                    TransferResult::Refused => Err(TransferFailure::BadArchive),
                    _ => Err(TransferFailure::Failed),
                };
            }
        }
    }

    pub(super) fn send(&self, message: &ClientMessage) -> Step<()> {
        let mut frame = Vec::new();
        ferrum_proto::encode_frame(message, &mut frame).map_err(|_| TransferFailure::Failed)?;
        self.wire.write_all(&frame).map_err(|_| TransferFailure::Stopped)
    }

    /// The daemon's next message.
    pub(super) fn next(&mut self) -> Step<DaemonMessage> {
        loop {
            if let Some(message) = self.messages.pop_front() {
                return Ok(message);
            }
            let read = self.reader.read(self.wire.as_ref(), Until::default());
            self.messages.extend(read.map_err(|_| TransferFailure::Stopped)?);
        }
    }
}
