//! Settings that change while the window is open (`docs/09` §8 "changes apply live").

use ferrum_config::{Change, Keybindings, SettingValue, Settings};
use ferrum_proto::SessionId;

use super::pane_tests::{Pane, side_by_side};
use super::*;

const SIZE: (u32, u32) = (1_000, 700);

fn changed(settings: &Settings, key: &str, value: SettingValue) -> Settings {
    settings.changed(&[Change::set(key, value)]).unwrap()
}

fn apply(pane: &mut Pane, before: &Settings, after: &Settings) -> Vec<Action> {
    let bindings = Keybindings::default();
    let theme = Theme::from_config(
        &crate::theme::builtin_theme(&after.appearance.theme).unwrap(),
        after.appearance.cursor_color,
    );
    pane.view.apply_settings(SettingsChange { before, after, bindings: &bindings }, theme);
    let mut out = Vec::new();
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    out
}

fn attached(out: &[Action]) -> Vec<SessionId> {
    let attach = |action: &Action| match action {
        Action::AttachSession { session, .. } => Some(*session),
        _ => None,
    };
    out.iter().filter_map(attach).collect()
}

/// Cells are colored when they arrive: other colors need a new screen of every pane, the others
/// settings none.
#[test]
fn other_colors_attach_the_panes_again_and_other_settings_do_not() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let start = Settings::default();
    let speed = changed(&start, "terminal.scroll_speed", SettingValue::Int(7));
    assert_eq!(attached(&apply(&mut pane, &start, &speed)), []);
    assert_eq!(pane.view.settings.scroll_speed, 7);
    let light = changed(&speed, "appearance.theme", SettingValue::Text("One Dark".into()));
    let background = pane.view.theme.terminal.background;
    assert_eq!(attached(&apply(&mut pane, &speed, &light)), [SessionId(1), SessionId(2)]);
    assert_ne!(pane.view.theme.terminal.background, background);
    let contrast = changed(&light, "appearance.minimum_contrast", SettingValue::Float(4.5));
    assert_eq!(attached(&apply(&mut pane, &light, &contrast)).len(), 2);
}

#[test]
fn sizes_follow_at_once_and_what_the_user_set_in_the_window_stays() {
    let mut pane = Pane::new(SIZE, None);
    let start = Settings::default();
    pane.view.set_sidebar_width(300);
    pane.view.set_font_size(20.0);
    let status = "appearance.chrome.status_bar_height";
    let taller = changed(&start, status, SettingValue::Int(32));
    apply(&mut pane, &start, &taller);
    assert_eq!(pane.view.layout().status.height, 32);
    assert_eq!(pane.view.layout().sidebar.width, 300, "dragged");
    assert!((pane.view.font_size() - 20.0).abs() < f32::EPSILON, "zoomed");
    let font = changed(&taller, "appearance.font_size", SettingValue::Float(11.0));
    let wide = changed(&font, "appearance.sidebar_width", SettingValue::Int(200));
    apply(&mut pane, &taller, &wide);
    assert_eq!(pane.view.layout().sidebar.width, 200);
    assert!((pane.view.font_size() - 11.0).abs() < f32::EPSILON);
}

/// An open settings page shows the values in force, also those of an import.
#[test]
fn an_open_settings_page_follows() {
    let mut pane = Pane::new(SIZE, None);
    let start = Settings::default();
    pane.view.open_settings(&start, &Keybindings::default(), &mut Vec::new());
    let after = changed(&start, "appearance.font_size", SettingValue::Float(17.0));
    apply(&mut pane, &start, &after);
    let Some(Overlay::Settings(panel)) = &pane.view.layers.overlay else { panic!("open") };
    assert_eq!(panel.settings.appearance.font_size, after.appearance.font_size);

    // Also under the question of *Quit*: another window or program changed them meanwhile.
    pane.view.ask_to_close(Some(1));
    apply(&mut pane, &after, &start);
    pane.view.close_overlay();
    let Some(Overlay::Settings(panel)) = &pane.view.layers.overlay else { panic!("open") };
    assert_eq!(panel.settings.appearance.font_size, start.appearance.font_size);
}

/// `docs/09` §12 *Edit profile*: the page of the profile, else the list.
#[test]
fn the_settings_open_at_the_profile_or_the_list() {
    let mut settings = Settings::default();
    let named = |name: &str| ferrum_config::Profile::new(name, "sh");
    settings.shells.profiles = vec![named("one"), named("two")];
    let shown = |name| {
        let mut pane = Pane::new(SIZE, None);
        pane.view.open_profile((&settings, &Keybindings::default()), name, &mut Vec::new());
        let Some(Overlay::Settings(panel)) = &pane.view.layers.overlay else { panic!("open") };
        panel.profile_shown()
    };
    assert_eq!(
        [Some("two"), Some("one"), Some("gone"), None].map(shown),
        [Some(1), Some(0), None, None]
    );
}

/// *Ligatures* is about the font in use, also when the theme brings it.
#[test]
fn an_open_settings_page_knows_the_font_of_the_theme() {
    let mut pane = Pane::new(SIZE, None);
    let start = Settings::default();
    let mut theme = pane.view.theme.clone();
    theme.fonts.family = Some("Fira Code".into());
    let font = |pane: &Pane| match &pane.view.layers.overlay {
        Some(Overlay::Settings(panel)) => panel.font().to_owned(),
        _ => panic!("open"),
    };
    pane.view.open_settings(&start, &Keybindings::default(), &mut Vec::new());
    assert_eq!(font(&pane), ferrum_config::DEFAULT_FONT_FAMILY);
    let bindings = Keybindings::default();
    let change = SettingsChange { before: &start, after: &start, bindings: &bindings };
    pane.view.apply_settings(change, theme);
    assert_eq!(font(&pane), "Fira Code");
    pane.view.open_settings(&start, &bindings, &mut Vec::new());
    assert_eq!(font(&pane), "Fira Code", "opened again");
}

/// `appearance.project_tint`: the panes take a little of the project's color, and follow both.
#[test]
fn the_background_follows_the_color_of_the_project() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let start = Settings::default();
    let plain = pane.view.theme.terminal.background;
    assert_eq!(pane.view.panes.background(), plain, "off by default");
    let on = changed(&start, "appearance.project_tint", SettingValue::Bool(true));
    assert_eq!(attached(&apply(&mut pane, &start, &on)).len(), 2);
    let tinted = pane.view.panes.background();
    assert_ne!(tinted, plain);
    let mut model = pane.view.model().clone();
    model.status.memory_bytes = Some(1);
    pane.view.set_model(model.clone());
    let mut out = Vec::new();
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    assert_eq!(attached(&out), [], "the same color");
    let shown = model.shown;
    let project = model.projects.iter_mut().find(|p| Some(p.id) == shown).unwrap();
    project.color = ferrum_render::Rgb::new(0, 0xff, 0);
    pane.view.set_model(model);
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    assert_eq!(attached(&out).len(), 2);
    assert_ne!(pane.view.panes.background(), tinted);
    apply(&mut pane, &on, &start);
    assert_eq!(pane.view.panes.background(), plain);
}

/// `docs/09` §9: a theme can bring its font; what the user chose for himself is in force with
/// every theme, and so is the size he zoomed to.
#[test]
fn a_theme_brings_its_font_size_while_the_setting_is_the_default() {
    let mut pane = Pane::new(SIZE, None);
    let start = Settings::default();
    let mut own = crate::theme::builtin_theme("Nord").unwrap();
    let text = "size = 18.0\nfamily = \"Other Mono\"";
    own.fonts = Some(toml::from_str(text).unwrap());
    let (theme, keys) = (Theme::from_config(&own, None), Keybindings::default());
    let change = |before, after| SettingsChange { before, after, bindings: &keys };
    pane.view.apply_settings(change(&start, &start), theme.clone());
    assert!((pane.view.font_size() - 18.0).abs() < f32::EPSILON);
    assert_eq!(theme.fonts.family(&start.appearance), "Other Mono");
    pane.view.set_font_size(20.0);
    pane.view.apply_settings(change(&start, &start), theme.clone());
    assert!((pane.view.font_size() - 20.0).abs() < f32::EPSILON, "zoomed");
    let chosen = changed(&start, "appearance.font_size", SettingValue::Float(11.0));
    let chosen = changed(&chosen, "appearance.font_family", SettingValue::Text("My Mono".into()));
    pane.view.apply_settings(change(&start, &chosen), theme.clone());
    assert!((pane.view.font_size() - 11.0).abs() < f32::EPSILON);
    assert_eq!(theme.fonts.family(&chosen.appearance), "My Mono");
}

/// *New project* over the settings in one frame: what the settings covered is painted again.
#[test]
#[cfg(not(miri))]
fn an_overlay_in_place_of_another_repaints_what_that_one_covered() {
    let mut pane = Pane::new(SIZE, None);
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut paint = |pane: &mut Pane| {
        let mut target = ferrum_render::Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
        pane.view.paint(&mut pane.glyphs, &mut target, 1);
        pixels.clone()
    };
    pane.view.open_new_project();
    let expected = paint(&mut pane);
    let (settings, keys) = (Settings::default(), Keybindings::default());
    pane.view.open_settings(&settings, &keys, &mut Vec::new());
    let covers = paint(&mut pane) != expected; // not printed: a million pixels
    assert!(covers);
    pane.view.open_new_project();
    let is_same = paint(&mut pane) == expected;
    assert!(is_same, "no trace of the settings");
}
