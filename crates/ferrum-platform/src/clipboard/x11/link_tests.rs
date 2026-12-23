//! The connection against a socket that plays the server.

use std::io::{ErrorKind, Read as _, Write as _};
use std::os::unix::net::UnixStream;

use x11rb::protocol::xproto::{SELECTION_CLEAR_EVENT, SelectionClearEvent, Setup};
use x11rb::rust_connection::DefaultStream;

use super::super::fake::ATOMS;
use super::*;

const WINDOW: Window = 7;

/// A clipboard connected to `stream`.
fn clipboard(stream: UnixStream) -> X11 {
    let (stream, _peer) = DefaultStream::from_unix_stream(stream).unwrap();
    let setup = Setup { resource_id_mask: 0xff, ..Setup::default() };
    let connection = RustConnection::for_connected_stream(stream, setup).unwrap();
    let (transfer, time, is_broken) = (ATOMS.transfer, None, false);
    let link = Link { connection, root: 1, window: WINDOW, transfer, time, is_broken };
    let (owner, fetches, finished) = (Owner::default(), Fetches::default(), Vec::new());
    X11 { link, atoms: ATOMS, owner, fetches, finished }
}

/// While the server takes no more requests, sending reads its events: `watch` no longer tells of
/// them, so they are handled before the next wait.
#[test]
fn events_read_while_sending_are_handled() {
    let (ours, mut server) = UnixStream::pair().unwrap();
    let mut full = ours.try_clone().unwrap();
    let mut x11 = clipboard(ours);
    x11.owner.hold(Board::Clipboard, "text", 1);
    x11.link.delete(WINDOW, ATOMS.transfer); // a request to send
    let mut filled = 0;
    loop {
        match full.write(&[0; 4_096]) {
            Ok(count) => filled += count,
            Err(error) => break assert_eq!(error.kind(), ErrorKind::WouldBlock),
        }
    }
    let lost = SelectionClearEvent {
        response_type: SELECTION_CLEAR_EVENT,
        sequence: 0,
        time: 2,
        owner: WINDOW,
        selection: ATOMS.clipboard,
    };
    server.write_all(&<[u8; 32]>::from(lost)).unwrap();
    let reader = std::thread::spawn(move || {
        // Room only once the client read the event: it does when it cannot write.
        while rustix::io::ioctl_fionread(&full).unwrap() > 0 {
            std::thread::yield_now();
        }
        server.read_exact(&mut vec![0; filled]).unwrap();
        server
    });
    x11.send();
    assert!(!x11.link.is_broken);
    assert_eq!(x11.owner.text(Board::Clipboard), None, "the event was handled");
    drop(reader.join().unwrap());
}
