//! Clashes between packages: each test states what should hold.

use super::pane_tests::Pane;
use super::*;
use crate::{Command, Notice};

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

/// A titlebar change makes the window again: what was changed for this run stays, as with every
/// other setting (`apply_settings`).
#[test]
fn a_window_made_again_keeps_the_rail_the_mode_and_the_notice() {
    let mut old = Pane::new(SIZE, None);
    let _rail = old.command(Command::ToggleSidebar);
    old.view.command(Command::PassThrough, &mut Vec::new());
    old.view.notify(&Notice::OpenFailed);
    old.view.set_sidebar_width(300);
    let mut new = Pane::new(SIZE, None);
    new.view.take_over(&mut old.view, &mut Vec::new());
    let kept = (
        new.view.spec.sidebar == SidebarMode::Rail,
        new.view.pass_through == PassThrough::On,
        new.view.notice().is_some(),
        new.view.settings.sidebar_width == 300,
    );
    assert_eq!(kept, (true, true, true, true), "(rail, pass-through, notice, width)");
}

/// So does an open search, and its matches are asked for again.
#[test]
fn a_window_made_again_goes_on_with_its_search() {
    let mut old = Pane::new(SIZE, None);
    old.view.set_protocol_minor(ferrum_proto::SEARCH_MINOR);
    let _opened = old.command(Command::Find);
    let mut out = Vec::new();
    old.view.handle(&UiEvent::Commit("two"), &mut out);
    let asked = |out: &[Action]| {
        out.iter().find_map(|action| match action {
            Action::Find { session, request, query, .. } => {
                Some((*session, *request, query.clone()))
            }
            _ => None,
        })
    };
    let (session, request, query) = asked(&out).unwrap();
    let mut new = Pane::new(SIZE, None);
    new.view.set_protocol_minor(ferrum_proto::SEARCH_MINOR);
    new.view.set_model(Model::default()); // a new window gets its model after this
    let mut out = Vec::new();
    new.view.take_over(&mut old.view, &mut out);
    new.view.set_model(old.view.model().clone());
    assert_eq!(asked(&out), Some((session, request + 1, query)));
    assert!(old.view.search.bar.is_none());
    new.view.prepare(&new.glyphs, &mut out).unwrap();
    let bar = new.view.search.bar.as_ref().unwrap();
    assert!(bar.rect().width > 0, "it has its place in the new window");
}
