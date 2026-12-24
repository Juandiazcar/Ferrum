//! Clashes between packages: each test states what should hold.

use super::pane_tests::Pane;
use super::*;
use crate::Notice;

const SIZE: (u32, u32) = (1_000, 700);

fn pixels(pane: &mut Pane) -> Vec<u32> {
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = ferrum_render::Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    pane.view.paint(&mut pane.glyphs, &mut target, 0);
    pixels
}

/// `EndsLater` is given only while the daemon is away.
#[test]
#[cfg(not(miri))]
fn a_notice_is_shown_while_the_daemon_is_away() {
    let mut pane = Pane::new(SIZE, None);
    let away = Model { is_connected: false, ..pane.view.model().clone() };
    pane.view.set_model(away);
    let without = pixels(&mut pane);
    pane.view.notify(&Notice::EndsLater);
    assert!(pixels(&mut pane) != without, "the window looks the same with the notice");
}
