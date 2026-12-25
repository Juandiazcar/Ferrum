//! The size of a session that the windows of two Ferrums show: that of the one that had the keyboard
//! last. A window tells the size of its pane, and the same size again when it gets the keyboard.

use super::*;

/// Shows `id` to `client` at `cols` columns.
fn show(rig: &mut Rig, client: &TestClient, session_id: SessionId, cols: u16) {
    let viewport = Viewport { cols, rows: 5 };
    rig.send(client, &ClientMessage::Attach { session_id, viewport, want_scrollback_rows: 0 });
    rig.turn();
}

fn resize(rig: &mut Rig, client: &TestClient, session_id: SessionId, cols: u16) {
    let viewport = Viewport { cols, rows: 5 };
    rig.send(client, &ClientMessage::Resize { session_id, viewport });
    rig.turn();
}

fn cols(rig: &Rig, id: SessionId) -> usize {
    rig.daemon.sessions[&id].term.as_deref().unwrap().grid().cols()
}

/// A session, and three clients that do not show it.
fn rig() -> (Rig, [TestClient; 3], SessionId) {
    let mut rig = Rig::new();
    let mut clients = [0; 3].map(|_| rig.connect(PROTOCOL_VERSION));
    let id = rig.session(&mut clients[0]);
    rig.send(&clients[0], &ClientMessage::Detach { session_id: id });
    (rig, clients, id)
}

#[test]
fn a_window_without_the_keyboard_takes_no_size() {
    let (mut rig, [first, second, _], id) = rig();
    show(&mut rig, &first, id, 30);
    show(&mut rig, &second, id, 40);
    assert_eq!(cols(&rig, id), 30, "the first one, while nobody claimed it");
    resize(&mut rig, &second, id, 40);
    assert_eq!(cols(&rig, id), 40, "it got the keyboard");
    resize(&mut rig, &first, id, 31);
    show(&mut rig, &first, id, 32);
    assert_eq!(cols(&rig, id), 40, "its pane changed, without the keyboard");
    resize(&mut rig, &second, id, 41);
    assert_eq!(cols(&rig, id), 41, "the one that has it");
    show(&mut rig, &second, id, 42);
    assert_eq!(cols(&rig, id), 42, "also when it asks for the whole screen again");
    resize(&mut rig, &first, id, 32);
    assert_eq!(cols(&rig, id), 32, "the keyboard went to the other");
}

type Leave = fn(&mut Rig, &TestClient, SessionId);

#[test]
fn a_window_that_goes_leaves_the_size_to_the_one_before() {
    let ways: [Leave; 2] = [
        |rig, client, session_id| rig.send(client, &ClientMessage::Detach { session_id }),
        |rig, client, _| {
            let client = rig.daemon.clients.get_mut(&client.id).unwrap();
            client.phase = crate::client::Phase::Closing;
        },
    ];
    for leave in ways {
        let (mut rig, [first, second, third], id) = rig();
        for (client, cols) in [(&first, 30), (&second, 40), (&third, 50)] {
            show(&mut rig, client, id, cols);
        }
        for (client, cols) in [(&second, 40), (&third, 50)] {
            resize(&mut rig, client, id, cols);
        }
        assert_eq!(cols(&rig, id), 50);
        for (client, left) in [(&third, 40), (&second, 30)] {
            leave(&mut rig, client, id);
            rig.turn();
            rig.turn();
            assert_eq!(cols(&rig, id), left);
        }
        leave(&mut rig, &first, id);
        rig.turn();
        rig.turn();
        assert_eq!(cols(&rig, id), 30, "nobody shows it: it keeps its size");
    }
}

/// Nothing else wakes the daemon for the size that a window which went leaves.
#[test]
fn the_size_that_a_window_leaves_is_applied_without_a_wait() {
    let (mut rig, [first, second, _], id) = rig();
    show(&mut rig, &first, id, 30);
    show(&mut rig, &second, id, 40);
    resize(&mut rig, &second, id, 40);
    rig.until("quiet", |rig| rig.daemon.deadline().is_none());
    let client = rig.daemon.clients.get_mut(&second.id).unwrap();
    client.phase = crate::client::Phase::Closing;
    rig.turn();
    assert!(!rig.daemon.clients.contains_key(&second.id));
    while cols(&rig, id) != 30 {
        assert_eq!(rig.daemon.next_wait(), Some(Duration::ZERO), "it sleeps on the size");
        rig.turn();
    }
}
