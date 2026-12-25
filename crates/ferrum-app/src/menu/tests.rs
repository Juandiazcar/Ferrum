//! What the menu bar shows and does; that the system has it is in `tests/real_window.rs`.

use ferrum_config::{ActionName, Binding, Chord, Keybindings, Settings};
use ferrum_ui::layout::{Platform, TitlebarStyle};
use ferrum_ui::{SettingsChange, Theme, WindowStyle};

use super::*;

impl MenuBar {
    /// One that the system does not show.
    pub(crate) fn unseen() -> Self {
        Self { was_made: true, shown: Some(Shown::unseen()) }
    }

    /// The item with the check mark, which a click ticks before Ferrum hears of it.
    pub(crate) fn secure_entry(&self) -> &CheckMenuItem {
        &self.shown.as_ref().unwrap().secure_entry
    }
}

fn view(bindings: &[(&str, Option<&str>)]) -> WindowView {
    let mut user = Keybindings::default();
    user.bindings.extend(bindings.iter().map(|(name, chord)| {
        let name = ActionName::try_from((*name).to_owned()).unwrap();
        Binding::new(name, chord.and_then(Chord::parse))
    }));
    let style = WindowStyle { platform: Platform::Mac, titlebar: TitlebarStyle::Custom };
    let keymap = Keymap::new(Platform::Mac, &user);
    WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap)
}

/// The keys the menu shows, in the order of [`KEYED`].
fn keys(view: &mut WindowView, front: Front) -> [Option<KeyAccelerator>; KEYED.len()] {
    let look = Look::of(view, front, Entry::Plain);
    look.items.map(|(press, _)| press.as_ref().and_then(accelerator))
}

fn chords(chords: [&str; KEYED.len()]) -> [Option<KeyAccelerator>; KEYED.len()] {
    chords.map(|chord| chord.parse().ok())
}

const DEFAULT: [&str; KEYED.len()] =
    ["cmd+,", "cmd+h", "cmd+alt+h", "cmd+q", "cmd+c", "cmd+v", "cmd+a", "cmd+m"];

#[test]
fn the_items_show_the_shortcuts_in_force() {
    for item in KEYED.into_iter().chain([Item::SecureEntry]) {
        assert_eq!(Item::of(item.title()), Some(item), "the event names it");
    }
    assert_eq!(keys(&mut view(&[]), Front::Window), chords(DEFAULT));
    let mut other =
        view(&[("quit", None), ("copy", Some("Ctrl+Shift+F5")), ("new_session", Some("Cmd+H"))]);
    let mut expected = chords(DEFAULT);
    expected[1] = None; // the user's shortcut has the keys of Hide
    expected[3] = None;
    expected[4] = "ctrl+shift+f5".parse().ok();
    assert_eq!(keys(&mut other, Front::Window), expected);

    // Changed in the settings, they change in the menu.
    let settings = Settings::default();
    let change =
        SettingsChange { before: &settings, after: &settings, bindings: &Keybindings::default() };
    other.apply_settings(change, Theme::ferrum_dark().unwrap());
    assert_eq!(keys(&mut other, Front::Window), chords(DEFAULT));
}

/// `docs/09` §7: in pass-through every key is the program's, `Cmd+Q` and `Cmd+H` too.
#[test]
fn no_item_takes_a_key_of_a_program_in_pass_through() {
    let mut view = view(&[]);
    view.command(Command::PassThrough, &mut Vec::new());
    assert_eq!(keys(&mut view, Front::Window), [const { None }; KEYED.len()]);
    assert_eq!(keys(&mut view, Front::Other), chords(DEFAULT), "the program has no keyboard");
    view.command(Command::PassThrough, &mut Vec::new());
    assert_eq!(keys(&mut view, Front::Window), chords(DEFAULT));
}

fn enabled(view: &mut WindowView, front: Front) -> Vec<Item> {
    let look = Look::of(view, front, Entry::Plain);
    let chosen = KEYED.into_iter().zip(look.items).filter(|(_, (_, is_enabled))| *is_enabled);
    chosen.map(|(item, _)| item).collect()
}

fn done(item: Item, view: &mut WindowView, front: Front) -> Vec<Action> {
    let mut out = Vec::new();
    item.act(view, front, &mut out);
    out
}

/// A click does what the item says whatever is open; behind the *About* panel the window gets
/// nothing.
#[test]
fn the_items_act_on_the_window_with_the_keyboard() {
    use Item::{Hide, HideOthers, Minimize, Paste, Quit, SelectAll, Settings};
    let mut view = view(&[]);
    let always = [Settings, Hide, HideOthers, Quit];
    assert_eq!(enabled(&mut view, Front::Window), [&always[..], &[Minimize]].concat());
    let minimized = [Action::Minimize, Action::Redraw];
    view.command(Command::PassThrough, &mut Vec::new());
    assert_eq!(done(Minimize, &mut view, Front::Window), minimized, "in pass-through");
    view.ask_to_close(None);
    assert_eq!(done(Minimize, &mut view, Front::Window), minimized, "with a question open");
    view.open_new_project();
    let input = [&always[..], &[Paste, SelectAll, Minimize]].concat();
    assert_eq!(enabled(&mut view, Front::Window), input);
    let pasted = done(Paste, &mut view, Front::Window);
    assert!(matches!(pasted[..], [Action::PasteText(_), ..]), "{pasted:?}");
    assert_eq!(enabled(&mut view, Front::Other), always);
    for item in [Paste, SelectAll, Minimize] {
        assert_eq!(done(item, &mut view, Front::Other), [], "{item:?}");
    }
}
