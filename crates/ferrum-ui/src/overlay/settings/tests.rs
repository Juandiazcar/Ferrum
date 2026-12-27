//! The settings used as a person does: with the keyboard, looking at what they show.

use std::path::PathBuf;

use ferrum_config::{Profile, Rebind};

use super::*;
use crate::edit::PickPurpose;
use crate::edit::settings::{Act, SettingsNews, ShellChoice};
use crate::input::{Key, KeyEvent, KeyState, Modifiers, NamedKey};
use crate::overlay::tests::frame;
use crate::widgets::form::Element;

mod shortcuts;
mod view;

const TAB: Key = Key::Named(NamedKey::Tab);
pub(super) const ENTER: Key = Key::Named(NamedKey::Enter);
const DOWN: Key = Key::Named(NamedKey::Down);
pub(super) const ESC: Key = Key::Named(NamedKey::Escape);
const HEIGHT: u32 = 700;

pub(super) struct User {
    pub(super) panel: SettingsPanel,
    pub(super) out: Vec<Action>,
    height: u32,
}

impl User {
    pub(super) fn new(settings: &Settings) -> Self {
        Self::on(Platform::Other, settings)
    }

    fn on(platform: Platform, settings: &Settings) -> Self {
        let panel = SettingsPanel::new(platform, settings, &Keybindings::default()).unwrap();
        let mut user = Self { panel, out: Vec::new(), height: HEIGHT };
        user.panel.layout(&frame(user.height));
        user
    }

    pub(super) fn relayout(&mut self) {
        self.panel.layout(&frame(self.height));
    }

    fn event(&mut self, event: &KeyEvent<'_>) -> Reply {
        let mut ctx = Ctx { platform: Platform::Other, out: &mut self.out };
        let reply = self.panel.key(event, &mut ctx);
        self.panel.layout(&frame(self.height));
        reply
    }

    pub(super) fn press(&mut self, key: Key) -> Reply {
        self.event(&KeyEvent::press(key, Modifiers::NONE))
    }

    pub(super) fn typed(&mut self, text: &str) {
        for ch in text.chars() {
            let _keep = self.event(&KeyEvent::typed(&ch.to_string(), Modifiers::NONE));
        }
    }

    /// Clicks `id`, wherever it is.
    pub(super) fn act(&mut self, id: Id) -> Reply {
        assert!(self.panel.order.contains(&id), "{id:?} is not on the page");
        self.panel.controls.ui.focused = Some(id);
        let mut ctx = Ctx { platform: Platform::Other, out: &mut self.out };
        let reply = self.panel.act(id, &mut ctx);
        self.panel.layout(&frame(self.height));
        reply
    }

    pub(super) fn section(&mut self, section: Section) {
        let _keep = self.act(Id::Section(section));
    }

    pub(super) fn requests(&mut self) -> Vec<SettingsRequest> {
        let request = |action| match action {
            Action::Settings(request) => Some(request),
            _ => None,
        };
        self.out.drain(..).filter_map(request).collect()
    }

    /// Everything the page says, whether in view or not.
    pub(super) fn says(&self, text: &str) -> bool {
        self.panel.lines().iter().any(|line| format!("{line:?}").contains(text))
    }

    fn focused(&self) -> Option<Id> {
        self.panel.controls.ui.focused
    }
}

fn place(key: &str) -> Place {
    for (at, group) in text::GROUPS.iter().enumerate() {
        if let Some(row) = group.settings.iter().position(|setting| setting.key == key) {
            return Place::Setting(at, row);
        }
    }
    panic!("{key} is no setting")
}

fn button(act: Act) -> Place {
    for (at, group) in text::GROUPS.iter().enumerate() {
        let is_act = |s: &Setting| matches!(s.kind, Kind::Button(a) | Kind::File(a, _) if a == act);
        if let Some(row) = group.settings.iter().position(is_act) {
            return Place::Setting(at, row);
        }
    }
    panic!("{act:?} has no button")
}

fn place_of(id: Id) -> Option<Place> {
    match id {
        Id::Toggle(place)
        | Id::Step(place, _)
        | Id::Field(place)
        | Id::Choice(place, _)
        | Id::Pick(place, _)
        | Id::List(place)
        | Id::Browse(place)
        | Id::Button(place) => Some(place),
        _ => None,
    }
}

/// WP-13 exit ("every setting reachable") and `docs/09` §10: `Tab` alone reaches a control of
/// every row of every page, and the one it reaches is in view, also in a low window.
#[test]
fn the_keyboard_reaches_every_setting() {
    // All of it takes Miri over an hour: one section in the low window, which scrolls.
    let (heights, sections): (&[u32], _) =
        if cfg!(miri) { (&[320], 1) } else { (&[320, 900], Section::ALL.len()) };
    for &height in heights {
        let mut user = User { height, ..User::new(&Settings::default()) };
        let theme = ferrum_config::Theme::clone(&crate::builtin_theme("Nord").unwrap());
        let themes = vec![ThemeChoice::of(&theme)];
        user.panel.news(SettingsNews::Themes(themes));
        let model = recipes::tests::model();
        user.panel.follow(&model);
        user.panel.news(SettingsNews::Recent(model.projects.iter().map(|p| p.id).collect()));
        let _moved = user.press(TAB);
        for section in Section::ALL.into_iter().take(sections) {
            assert_eq!(user.focused(), Some(Id::Section(section)));
            let mut reached = vec![Id::Section(section)];
            loop {
                let _moved = user.press(TAB);
                let id = user.focused().unwrap();
                if id == Id::Search {
                    break;
                }
                assert!(user.panel.controls.rect_of(id).is_some(), "{id:?} is not in view");
                reached.push(id);
                assert!(reached.len() < 500, "Tab goes round");
            }
            assert!(reached.contains(&Id::ResetAll) && reached.contains(&Id::Done));
            for (at, group) in text::GROUPS.iter().enumerate().filter(|(_, g)| g.section == section)
            {
                for (row, setting) in group.settings.iter().enumerate() {
                    let place = Place::Setting(at, row);
                    let is_reached = match setting.kind {
                        Kind::Fixed(_) => true,
                        Kind::Profiles => reached.contains(&Id::AddProfile),
                        Kind::Recent => reached.iter().any(|id| matches!(id, Id::Recent(_))),
                        Kind::Recipes => {
                            reached.iter().filter(|id| matches!(id, Id::EditRecipe(_))).count() == 2
                        }
                        _ => reached.iter().any(|id| place_of(*id) == Some(place)),
                    };
                    assert!(is_reached, "{} at height {height}", setting.label);
                }
            }
            let _section = user.press(TAB); // from the search to the section shown
            let _next = user.press(DOWN);
        }
    }
}

#[test]
fn a_change_is_checked_applied_and_asked_for() {
    let mut user = User::new(&Settings::default());
    user.section(Section::Terminal);
    let speed = place("terminal.scroll_speed");
    let _keep = user.act(Id::Field(speed));
    user.typed("7");
    let _keep = user.press(ENTER);
    assert_eq!(user.panel.settings.terminal.scroll_speed.get(), 7);
    let change = Change::set("terminal.scroll_speed", SettingValue::Int(7));
    assert_eq!(user.requests(), [SettingsRequest::Change(vec![change])]);
    let _keep = user.press(Key::Named(NamedKey::Up));
    assert_eq!(user.panel.settings.terminal.scroll_speed.get(), 8, "the arrows step it");
    user.requests();

    user.panel.edit(speed);
    user.typed("500");
    let _stays = user.press(TAB);
    assert_eq!(user.focused(), Some(Id::Field(speed)), "a refused text keeps the keyboard");
    let (_, why) = user.panel.refused.clone().unwrap();
    assert!(why.starts_with("Use a number from "), "{why}");
    assert_eq!(user.requests(), []);
    assert!(matches!(user.press(ESC), Reply::Keep), "Esc gives the text up first");
    assert_eq!(user.panel.refused, None);
    assert!(matches!(user.press(ESC), Reply::Close));
}

#[test]
fn a_reset_needs_two_presses_and_covers_its_section() {
    let mut settings = Settings::default();
    settings.terminal.copy_on_select = !settings.terminal.copy_on_select;
    settings.appearance.bold_is_bright = !settings.appearance.bold_is_bright;
    let mut user = User::new(&settings);
    user.section(Section::Terminal);
    let _keep = user.act(Id::ResetSection);
    let held = KeyEvent { state: KeyState::Repeated, ..KeyEvent::press(ENTER, Modifiers::NONE) };
    let _keep = user.event(&held);
    assert_eq!(user.requests(), [], "a held key does not confirm");
    let _keep = user.press(ENTER);
    let Some(SettingsRequest::Change(changes)) = user.requests().pop() else { panic!() };
    assert!(changes.iter().all(|change| matches!(change, Change::Set { value: None, .. })));
    let default = Settings::default();
    assert_eq!(user.panel.settings.terminal, default.terminal);
    assert_ne!(user.panel.settings.appearance, default.appearance, "another section");
    let _keep = user.act(Id::ResetAll);
    user.section(Section::Window);
    let _keep = user.act(Id::ResetAll);
    assert_eq!(user.requests(), [], "a press elsewhere takes the first one back");
    let _keep = user.press(ENTER);
    assert_eq!(user.panel.settings, default);
    assert!(user.requests().contains(&SettingsRequest::ResetKeys));
}

#[test]
fn the_search_looks_in_every_section() {
    let mut user = User::new(&Settings::default());
    let queries = [
        ("SCROLLBACK lines", "Scrollback lines"),
        ("osc", "Clipboard access"),
        ("fps", "Max FPS"),
        ("ctrl+shift+t", "New session"),
        ("spill_disk", "Disk per session"),
    ];
    // Each takes Miri minutes; the words differ, not the code.
    let count = if cfg!(miri) { 2 } else { queries.len() };
    for (query, label) in queries.into_iter().take(count) {
        user.typed(query);
        assert!(user.says(label), "{query}");
        assert!(!user.says("Sidebar grip"), "{query}");
        let resets = user.panel.order.contains(&Id::ResetSection);
        assert!(!resets, "{query}: the section it resets does not show");
        let _keep = user.press(ESC);
    }
    user.typed("qqqq");
    assert!(user.says(text::NO_MATCH));
    user.section(Section::Window);
    assert!(user.says("Titlebar"), "a section ends the search");
}

#[test]
fn a_profile_is_added_named_and_removed() {
    let mut user = User::new(&Settings::default());
    let shell = |name: &str| ShellChoice {
        name: name.to_owned(),
        command: format!("/bin/{name}"),
        args: Vec::new(),
    };
    let shells = vec![shell("zsh"), shell("fish")];
    user.panel.news(SettingsNews::Installed(Installed { shells, ..Installed::default() }));
    user.section(Section::Shells);
    let list = place("shells.default_profile");
    let _keep = user.act(Id::List(list));
    let _keep = user.act(Id::Pick(list, 2)); // login shell, zsh, fish
    let default = |user: &User| user.panel.settings.shells.default_profile.clone();
    assert_eq!(default(&user), Some("fish".to_owned()));
    assert_eq!(user.panel.settings.shells.profiles, [Profile::new("fish", "/bin/fish")]);
    let _keep = user.act(Id::AddShell(0));
    let _keep = user.act(Id::EditProfile(0));
    user.typed("zsh");
    let _keep = user.press(ENTER);
    assert_eq!(user.panel.refused.as_ref().map(|(_, why)| why.as_str()), Some(text::NAME_TAKEN));
    user.typed("fish2");
    let _keep = user.press(ENTER);
    assert_eq!(default(&user), Some("zshfish2".to_owned()), "the default follows the name");
    let _keep = user.act(Id::Back);
    let _keep = user.act(Id::RemoveProfile(0));
    assert_eq!(user.panel.settings.shells.profiles.len(), 2);
    let _keep = user.act(Id::RemoveProfile(0));
    assert_eq!(user.panel.settings.shells.profiles, [Profile::new("zsh", "/bin/zsh")]);
    assert_eq!(default(&user), None, "a profile that is gone is no default");
}

/// The file got another profile meanwhile: what is on the page belongs to the same one as
/// before, and a removal pressed once does not hit the profile now at that place.
#[test]
fn a_profile_stays_the_same_when_the_list_changes() {
    let (nu, zsh) = (Profile::new("nu", "nu"), Profile::new("zsh", "zsh"));
    let mut settings = Settings::default();
    settings.shells.profiles = vec![zsh.clone(), Profile::new("fish", "fish")];
    let mut longer = settings.clone();
    longer.shells.profiles.insert(0, nu);
    let refresh = |user: &mut User, now: &Settings| {
        user.panel.refresh(now, &Keybindings::default());
        assert!(user.panel.controls.elements.is_empty(), "nothing to press before the layout");
        user.panel.layout(&frame(HEIGHT));
    };
    let mut user = User::new(&settings);
    user.section(Section::Shells);
    let _once = user.act(Id::RemoveProfile(0));
    refresh(&mut user, &longer);
    let _once = user.act(Id::RemoveProfile(0));
    assert_eq!(user.requests(), [], "nu was not asked about");
    let _keep = user.act(Id::EditProfile(1));
    refresh(&mut user, &settings);
    assert_eq!(user.panel.page, Page::Profile(0));
    user.typed("zsh 2");
    let _keep = user.press(ENTER);
    let Some(SettingsRequest::Change(changes)) = user.requests().pop() else { panic!() };
    let value = Some(SettingValue::Text("zsh 2".to_owned()));
    let renamed = Change::EditProfile { was: Box::new(zsh), key: "name".into(), value };
    assert_eq!(changes, [renamed]);
    refresh(&mut user, &Settings::default());
    assert_eq!(user.panel.page, Page::Section(Section::Shells), "it is gone");
}

/// A text that is refused is not dropped by a click elsewhere, and not by *Done*.
#[test]
fn a_refused_text_keeps_the_settings_open() {
    let mut user = User::new(&Settings::default());
    user.section(Section::Terminal);
    let _keep = user.act(Id::Field(place("terminal.scroll_speed")));
    user.typed("500");
    let done = user.panel.controls.rect_of(Id::Done).unwrap();
    let mut ctx = Ctx { platform: Platform::Other, out: &mut user.out };
    let point = Point { x: done.x + 1, y: done.y + 1 };
    assert!(matches!(user.panel.click(point, &mut ctx), Reply::Keep));
    assert!(user.says("Use a number from "));
}

#[test]
fn a_picked_path_fills_the_field_that_asked() {
    let file = PathBuf::from(if cfg!(windows) { r"C:\t\a.toml" } else { "/t/a.toml" });
    let mut user = User::new(&Settings::default());
    user.section(Section::Transfer);
    let row = button(Act::ImportTheme);
    let _keep = user.act(Id::Button(row));
    assert!(user.says(text::NOT_ABSOLUTE), "no path yet");
    let _keep = user.act(Id::Browse(row));
    let Some(Action::PickFolders(PickPurpose::ThemeFile(id))) = user.out.pop() else { panic!() };
    let _keep = user.act(Id::Browse(row));
    user.panel.picked(id, std::slice::from_ref(&file));
    assert_eq!(user.panel.focused_input().unwrap().text(), "", "the first picker's answer is late");
    let Some(Action::PickFolders(PickPurpose::ThemeFile(id))) = user.out.pop() else { panic!() };
    user.panel.picked(id, std::slice::from_ref(&file));
    let _keep = user.press(ENTER);
    assert_eq!(user.requests(), [SettingsRequest::ImportTheme(file)]);
}

/// `docs/09` §8: "with live RAM estimate"; the numbers of `docs/03` §2 for 10 000 lines.
#[test]
fn the_scrollback_says_its_memory() {
    let mut user = User::new(&Settings::default());
    user.section(Section::Terminal);
    assert!(user.says("About 0.6 MB per session when full, 5.3 MB with 10 sessions."));
    let lines = place("terminal.scrollback_lines");
    let _keep = user.act(Id::Field(lines));
    user.typed("1000000");
    let _keep = user.press(ENTER);
    assert!(user.says("About 2.1 MB per session"), "more lines go to disk");
}

#[test]
fn the_icon_of_a_profile_shows_next_to_its_name() {
    let mut settings = Settings::default();
    let mut profile = Profile::new("fish", "/bin/fish");
    profile.icon = Some("λ".into());
    settings.shells.profiles = vec![profile];
    let mut user = User::new(&settings);
    user.section(Section::Shells);
    assert!(user.says("λ fish"));
}

/// `FR-TERM-019` "toggle per font": a switch for the font in use, whose name may have spaces; the
/// other fonts of the list keep theirs.
#[test]
fn ligatures_are_a_switch_for_the_font_in_use() {
    let mut settings = Settings::default();
    settings.appearance.font_family = "Cascadia Code".into();
    settings.appearance.ligature_fonts = vec!["Fira Code".into()];
    let mut user = User::new(&settings);
    let switch = Id::Toggle(place("appearance.ligature_fonts"));
    let look = |user: &User| {
        let face = user.panel.faces.iter().find(|(id, _)| *id == switch);
        face.map(|(_, face)| face.clone())
    };
    let button = |label: &str, look| Some(Face::Button(label.to_owned(), look));
    assert!(user.says("into one sign in Cascadia Code."), "says which font");
    assert_eq!(look(&user), button(text::OFF, ButtonLook::Plain));
    let _keep = user.act(switch);
    let fonts = |user: &User| user.panel.settings.appearance.ligature_fonts.clone();
    assert_eq!(fonts(&user), ["Fira Code", "Cascadia Code"]);
    assert_eq!(look(&user), button(text::ON, ButtonLook::Selected));
    let sent = user.requests();
    assert!(matches!(&sent[..], [SettingsRequest::Change(changes)] if changes.len() == 1));
    user.panel.settings.appearance.font_family = "cascadia code".into();
    let _keep = user.act(switch);
    assert_eq!(fonts(&user), ["Fira Code"], "off again, whatever the case");
}
