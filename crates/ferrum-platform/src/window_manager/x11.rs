//! The question to the X server: who manages the windows, and what it can do.

use x11rb::connection::Connection;
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, EventMask, GetPropertyReply, Window,
};
#[cfg(target_os = "linux")]
use x11rb::rust_connection::RustConnection;

use super::Manager;

/// Most 4-byte units read of a property: `_NET_SUPPORTED` has about a hundred.
const MAX_UNITS: u32 = 1_024;

/// A connection of its own to the server of `$DISPLAY`, and the screen.
#[cfg(target_os = "linux")]
pub(super) fn connect() -> Result<(RustConnection, usize), ReplyOrIdError> {
    RustConnection::connect(None).map_err(|error| {
        tracing::debug!(%error, "no connection to the X server");
        ReplyOrIdError::ConnectionError(x11rb::errors::ConnectionError::UnknownError)
    })
}

/// The window manager of `screen`; `None` without one. It is the one client that has the root's
/// children redirected to it, also when it knows nothing of EWMH; what it does not say of itself
/// is missing in the answer.
pub(super) fn manager(
    server: &impl Connection,
    screen: usize,
) -> Result<Option<Manager>, ReplyOrIdError> {
    let Some(root) = server.setup().roots.get(screen).map(|screen| screen.root) else {
        return Ok(None);
    };
    let masks = server.get_window_attributes(root)?.reply()?.all_event_masks;
    if !masks.contains(EventMask::SUBSTRUCTURE_REDIRECT) {
        return Ok(None);
    }
    let mut manager = Manager::default();
    let check = (atom(server, b"_NET_SUPPORTING_WM_CHECK")?, AtomEnum::WINDOW.into());
    if let Some(check) = property(server, root, check)?
        && let Some(window) = check.value32().and_then(|mut windows| windows.next())
    {
        let name = (atom(server, b"_NET_WM_NAME")?, atom(server, b"UTF8_STRING")?);
        manager.name = property(server, window, name)?.map(|name| name.value).unwrap_or_default();
    }
    let supported = (atom(server, b"_NET_SUPPORTED")?, AtomEnum::ATOM.into());
    if let Some(supported) = property(server, root, supported)? {
        let move_resize = atom(server, b"_NET_WM_MOVERESIZE")?;
        let mut atoms = supported.value32().into_iter().flatten();
        manager.has_move_resize = atoms.any(|atom| atom == move_resize);
    }
    Ok(Some(manager))
}

fn atom(server: &impl Connection, name: &[u8]) -> Result<Atom, ReplyOrIdError> {
    Ok(server.intern_atom(false, name)?.reply()?.atom)
}

/// The property `name` of the type `kind`; `None` when `window` has none or is gone.
fn property(
    server: &impl Connection,
    window: Window,
    (name, kind): (Atom, Atom),
) -> Result<Option<GetPropertyReply>, ReplyOrIdError> {
    use x11rb::errors::ReplyError;
    match server.get_property(false, window, name, kind, 0, MAX_UNITS)?.reply() {
        Ok(reply) => Ok(Some(reply).filter(|reply| reply.type_ == kind)),
        Err(ReplyError::X11Error(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}
