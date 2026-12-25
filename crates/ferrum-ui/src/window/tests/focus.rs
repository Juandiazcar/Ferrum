//! The keyboard in the chrome: Tab order and the focus ring (`docs/09` §10).

use super::*;

/// A window whose keymap binds `focus_chrome` to Ctrl+Shift+F6 (`docs/09` §7 gives it no
/// default chord).
fn window_with_focus_chord() -> (WindowView, Glyphs, KeyEvent<'static>) {
    let mut user = Keybindings::default();
    let name = ferrum_config::ActionName::try_from("focus_chrome".to_owned()).unwrap();
    let chord = ferrum_config::Chord::parse("Ctrl+Shift+F6");
    user.bindings = vec![ferrum_config::Binding::new(name, chord)];
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let keymap = Keymap::new(Platform::Other, &user);
    let mut view =
        WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
    let (mut out, glyphs) = (Vec::new(), glyphs());
    view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, &mut out);
    view.set_model(model());
    view.prepare(&glyphs, &mut out).unwrap();
    let ctrl_shift = Modifiers::CTRL.with(Modifiers::SHIFT);
    (view, glyphs, KeyEvent::press(Key::Named(NamedKey::F(6)), ctrl_shift))
}

#[test]
#[cfg_attr(
    miri,
    ignore = "tiny-skia 0.12 picks its tail stages by comparing function pointers (RasterPipelineBuilder::compile), which Miri gives distinct addresses, so its 16-pixel stages panic past the tile (pipeline/mod.rs:205): a Miri limitation, not UB here; native runs on the three OS cover it"
)]
fn the_keyboard_walks_the_chrome_in_tab_order_with_a_focus_ring() {
    use crate::widgets::sidebar::SidebarRow;
    use crate::widgets::titlebar::TitleHit;
    let (mut view, mut glyphs, chord) = window_with_focus_chord();
    attach(&mut view, &glyphs, Modes::default());
    let mut out = Vec::new();
    let mut press = |view: &mut WindowView, key: KeyEvent<'_>| {
        out.clear();
        view.handle(&UiEvent::Key(key), &mut out);
        out.clone()
    };
    let tab = KeyEvent::press(Key::Named(NamedKey::Tab), Modifiers::NONE);
    let back = KeyEvent::press(Key::Named(NamedKey::Tab), Modifiers::SHIFT);
    let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE);
    assert_eq!(press(&mut view, chord), [Action::Redraw]);
    assert_eq!(view.chrome_focus(), Some(FocusStop::Title(TitleHit::Search)));
    assert_eq!(press(&mut view, enter), [Action::Command(Command::CommandPalette), Action::Redraw]);
    let order = [
        FocusStop::Title(TitleHit::Minimize),
        FocusStop::Title(TitleHit::Maximize),
        FocusStop::Title(TitleHit::Close),
        FocusStop::Row(SidebarRow::Project(0)),
        FocusStop::Row(SidebarRow::Session(0, 0)),
        FocusStop::Row(SidebarRow::Session(0, 1)),
        FocusStop::Row(SidebarRow::NewProject),
        FocusStop::Row(SidebarRow::Settings),
        FocusStop::Title(TitleHit::Search),
    ];
    for stop in order {
        press(&mut view, tab);
        assert_eq!(view.chrome_focus(), Some(stop), "docs/09 §10: a logical Tab order");
    }
    press(&mut view, back);
    assert_eq!(view.chrome_focus(), Some(FocusStop::Row(SidebarRow::Settings)));
    press(&mut view, back);
    assert_eq!(view.chrome_focus(), Some(FocusStop::Row(SidebarRow::NewProject)));
    assert_eq!(press(&mut view, enter), [Action::Command(Command::NewProject), Action::Redraw]);
    press(&mut view, back);
    let space = KeyEvent::typed(" ", Modifiers::NONE);
    assert_eq!(press(&mut view, space), [Action::FocusSession(SessionId(2)), Action::Redraw]);
    assert!(press(&mut view, KeyEvent::typed("x", Modifiers::NONE)).is_empty(), "not typed");

    // The ring: the accent along the focused row's left edge (row 4 of the sidebar).
    press(&mut view, tab);
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    view.paint(&mut glyphs, &mut target, 0);
    let sidebar = view.layout().sidebar;
    let row = sidebar.y + 4 * 28 + 10;
    let accent = Theme::ferrum_dark().unwrap().chrome.accent.pixel();
    assert_eq!(pixels[(row * SIZE.0 + sidebar.x) as usize], accent, "the focus ring");

    press(&mut view, KeyEvent::press(Key::Named(NamedKey::Escape), Modifiers::NONE));
    assert_eq!(view.chrome_focus(), None, "Esc gives the keyboard back to the terminal");
    let typed = press(&mut view, KeyEvent::typed("x", Modifiers::NONE));
    assert!(typed.iter().any(|a| matches!(a, Action::Input { .. })));
    press(&mut view, chord);
    view.handle(&UiEvent::Button(click(700, 400, Instant::now()), ButtonState::Pressed), &mut out);
    assert_eq!(view.chrome_focus(), None, "a click hides the ring");
}

/// The ring is seen on a button filled with the accent too: a line of the background parts them.
#[test]
#[cfg(not(miri))] // tiny-skia, as the other paint tests
fn the_focus_ring_shows_on_the_main_button_of_a_dialog() {
    let (mut view, mut glyphs) = window(Platform::Other);
    view.ask_to_close(Some(1));
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    view.paint(&mut glyphs, &mut target, 0);
    let chrome = Theme::ferrum_dark().unwrap().chrome;
    let (ring, line) = (chrome.accent.pixel(), chrome.chrome_bg.pixel());
    let is_ring = |seen: &[u32]| seen == [ring, ring, line, ring];
    assert!(pixels.windows(4).any(is_ring), "ring, line, button");
}
