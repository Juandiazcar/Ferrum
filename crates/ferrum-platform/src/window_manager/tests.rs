//! The rule, its deadline, and the question against a fake X server.

use std::sync::mpsc::channel;

use super::*;

#[test]
fn tiling_managers_and_those_that_cannot_move_a_window_get_native_frames() {
    let wants = |name: &str, has_move_resize| {
        wants_native_frames(Some(&Manager { name: name.into(), has_move_resize }))
    };
    for desktop in ["GNOME Shell", "KWin", "Xfwm4", "Openbox", "Mutter (Muffin)", ""] {
        assert!(!wants(desktop, true), "{desktop}");
        assert!(wants(desktop, false), "{desktop} without _NET_WM_MOVERESIZE");
    }
    for tiling in ["i3", "awesome", "LeftWM", "wlroots wm", "Hyprland :D"] {
        assert!(wants(tiling, true), "{tiling}");
    }
    assert!(!wants_native_frames(None), "a native frame would be no frame");
}

#[test]
fn a_display_that_is_not_x11_is_not_asked() {
    let displays = [
        RawDisplayHandle::Windows(raw_window_handle::WindowsDisplayHandle::new()),
        RawDisplayHandle::AppKit(raw_window_handle::AppKitDisplayHandle::new()),
        RawDisplayHandle::Wayland(raw_window_handle::WaylandDisplayHandle::new(
            std::ptr::NonNull::dangling(),
        )),
    ];
    assert!(!displays.into_iter().any(can_ask));
    let x11 = raw_window_handle::XlibDisplayHandle::new(None, 0);
    assert_eq!(can_ask(RawDisplayHandle::Xlib(x11)), cfg!(target_os = "linux"));
}

/// A server that says nothing holds nobody: the frame is one that any window manager can move.
#[test]
fn a_silent_server_is_waited_for_no_longer_than_the_deadline() {
    let (tell, told) = channel();
    let answer = |tell: &std::sync::mpsc::Sender<bool>| {
        let tell = tell.clone();
        move |native| tell.send(native).unwrap()
    };
    let (keep, silent) = channel::<()>();
    let query = move || silent.recv().is_ok(); // until the test ends
    ask_within(Duration::from_millis(5), query, answer(&tell)).unwrap();
    assert!(told.recv().unwrap(), "native");
    ask_within(Duration::from_mins(1), || false, answer(&tell)).unwrap();
    assert!(!told.recv().unwrap(), "as the server says");
    drop(keep);
}

#[cfg(unix)]
mod server {
    //! A server of X11 that knows as much as the question needs.

    use std::io::{Read as _, Write as _};
    use std::os::unix::net::UnixStream;

    use x11rb::protocol::xproto::{
        AtomEnum, EventMask, GET_PROPERTY_REQUEST, GET_WINDOW_ATTRIBUTES_REQUEST, GetPropertyReply,
        GetWindowAttributesReply, INTERN_ATOM_REQUEST, InternAtomReply, Screen, Setup,
    };
    use x11rb::rust_connection::{DefaultStream, RustConnection};
    use x11rb::x11_utils::Serialize as _;

    use super::super::{wants_native_frames, x11};

    const ROOT: u32 = 100;
    const CHECK: u32 = 200;
    /// The atoms the server gives out begin here: after the predefined ones.
    const FIRST_ATOM: u32 = 1_000;

    /// What the window manager of the server set, if it has one.
    #[derive(Clone, Copy)]
    struct Desktop {
        is_managed: bool,
        /// The name on the window that `_NET_SUPPORTING_WM_CHECK` names.
        name: Option<&'static str>,
        supported: Option<&'static [&'static str]>,
    }

    /// The bytes of a request, its opcode first; `None` when the client is gone.
    fn request(stream: &mut UnixStream) -> Option<Vec<u8>> {
        let mut bytes = vec![0; 4];
        stream.read_exact(&mut bytes).ok()?;
        let units = u16::from_ne_bytes([bytes[2], bytes[3]]);
        bytes.resize(usize::from(units) * 4, 0);
        stream.read_exact(&mut bytes[4..]).ok()?;
        Some(bytes)
    }

    fn word(bytes: &[u8], at: usize) -> u32 {
        u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    /// The atom of `name`, a new one the first time.
    fn atom(atoms: &mut Vec<String>, name: &str) -> u32 {
        let known = atoms.iter().position(|atom| atom == name);
        let index = known.unwrap_or_else(|| {
            atoms.push(name.to_owned());
            atoms.len() - 1
        });
        FIRST_ATOM + u32::try_from(index).unwrap()
    }

    /// The property `name` of `window`: its type, its format and its value.
    fn property(
        (desktop, atoms): (Desktop, &mut Vec<String>),
        window: u32,
        name: &str,
    ) -> Option<(u32, u8, Vec<u8>)> {
        match (window, name) {
            (ROOT, "_NET_SUPPORTING_WM_CHECK") => {
                desktop.name?;
                Some((AtomEnum::WINDOW.into(), 32, CHECK.to_ne_bytes().to_vec()))
            }
            (CHECK, "_NET_WM_NAME") => {
                Some((atom(atoms, "UTF8_STRING"), 8, desktop.name?.as_bytes().to_vec()))
            }
            (ROOT, "_NET_SUPPORTED") => {
                let names = desktop.supported?.iter();
                let value = names.flat_map(|name| atom(atoms, name).to_ne_bytes()).collect();
                Some((AtomEnum::ATOM.into(), 32, value))
            }
            _ => None,
        }
    }

    fn property_reply(sequence: u16, found: Option<(u32, u8, Vec<u8>)>) -> Vec<u8> {
        let (type_, format, mut value) = found.unwrap_or_default();
        let units = u32::from(format / 8).max(1);
        let value_len = u32::try_from(value.len()).unwrap() / units;
        let length = value.len().div_ceil(4);
        let reply = GetPropertyReply {
            format,
            sequence,
            length: u32::try_from(length).unwrap(),
            type_,
            bytes_after: 0,
            value_len,
            value: std::mem::take(&mut value),
        };
        let mut bytes = reply.serialize();
        bytes.resize(32 + length * 4, 0);
        bytes
    }

    fn setup() -> Vec<u8> {
        let screen = Screen { root: ROOT, ..Screen::default() };
        let mut setup = Setup {
            status: 1,
            protocol_major_version: 11,
            resource_id_mask: 0xFFFF,
            maximum_request_length: u16::MAX,
            roots: vec![screen],
            ..Setup::default()
        };
        setup.length = u16::try_from((setup.serialize().len() - 8) / 4).unwrap();
        setup.serialize()
    }

    fn serve(mut stream: UnixStream, desktop: Desktop) {
        let mut hello = [0; 12]; // no authorization follows
        stream.read_exact(&mut hello).unwrap();
        stream.write_all(&setup()).unwrap();
        let mut atoms = Vec::new();
        let mut sequence = 0_u16;
        while let Some(asked) = request(&mut stream) {
            sequence += 1;
            let mut reply = match asked[0] {
                GET_WINDOW_ATTRIBUTES_REQUEST => {
                    let redirect = EventMask::SUBSTRUCTURE_REDIRECT;
                    let held = if desktop.is_managed { redirect } else { EventMask::NO_EVENT };
                    let all_event_masks = held | EventMask::PROPERTY_CHANGE;
                    let reply = GetWindowAttributesReply {
                        sequence,
                        length: 3,
                        all_event_masks,
                        ..GetWindowAttributesReply::default()
                    };
                    reply.serialize().to_vec()
                }
                INTERN_ATOM_REQUEST => {
                    let length = usize::from(u16::from_ne_bytes([asked[4], asked[5]]));
                    let name = std::str::from_utf8(&asked[8..8 + length]).unwrap();
                    let atom = atom(&mut atoms, name);
                    InternAtomReply { sequence, length: 0, atom }.serialize().to_vec()
                }
                GET_PROPERTY_REQUEST => {
                    let index = usize::try_from(word(&asked, 8) - FIRST_ATOM).unwrap();
                    let name = atoms[index].clone();
                    let found = property((desktop, &mut atoms), word(&asked, 4), &name);
                    property_reply(sequence, found)
                }
                other => panic!("request {other} is not part of the question"),
            };
            reply.resize(reply.len().max(32), 0);
            stream.write_all(&reply).unwrap();
        }
    }

    fn native_frames(desktop: Desktop) -> bool {
        let (client, server) = UnixStream::pair().unwrap();
        let serving = std::thread::spawn(move || serve(server, desktop));
        let (stream, _) = DefaultStream::from_unix_stream(client).unwrap();
        let connection = RustConnection::connect_to_stream(stream, 0).unwrap();
        let manager = x11::manager(&connection, 0).unwrap();
        drop(connection);
        serving.join().unwrap();
        wants_native_frames(manager.as_ref())
    }

    #[test]
    fn the_server_tells_who_manages_the_windows() {
        const MOVES: Option<&[&str]> = Some(&["_NET_WM_STATE", "_NET_WM_MOVERESIZE"]);
        const FIXED: Option<&[&str]> = Some(&["_NET_WM_STATE"]);
        let cases = [
            ("i3", true, Some("i3"), FIXED, true),
            ("a tiling one that moves windows", true, Some("awesome"), MOVES, true),
            ("Hyprland", true, Some("Hyprland :D"), MOVES, true),
            ("GNOME", true, Some("GNOME Shell"), MOVES, false),
            ("one that cannot move a window", true, Some("other"), FIXED, true),
            ("one without EWMH, as xmonad", true, None, None, true),
            ("one that does not say what it can do", true, Some("other"), None, true),
            ("no window manager", false, None, None, false),
            ("what one that ended left behind", false, Some("i3"), FIXED, false),
        ];
        for (case, is_managed, name, supported, expected) in cases {
            let desktop = Desktop { is_managed, name, supported };
            assert_eq!(native_frames(desktop), expected, "{case}");
        }
    }

    #[test]
    fn a_server_that_goes_away_is_an_error() {
        let (client, mut server) = UnixStream::pair().unwrap();
        let serving = std::thread::spawn(move || {
            server.read_exact(&mut [0; 12]).unwrap();
            server.write_all(&setup()).unwrap();
        });
        let (stream, _) = DefaultStream::from_unix_stream(client).unwrap();
        let connection = RustConnection::connect_to_stream(stream, 0).unwrap();
        serving.join().unwrap();
        assert!(x11::manager(&connection, 0).is_err());
    }
}
