//! The new-project dialog: every control reachable from the keyboard both ways, the color by
//! keyboard (swatches and `#rrggbb`), validation before it closes, and the body scrolling with
//! the most directories and recipe sessions the limits allow.

use ferrum_config::{Chrome, MaxNameChars, MaxRecipeSessions, MaxRoots, MaxSessions};

use super::*;
use crate::input::Modifiers;
use crate::layout::Platform;
use crate::overlay::tests::frame;

fn key(
    dialog: &mut NewProjectDialog,
    key: Key,
    modifiers: Modifiers,
    out: &mut Vec<Action>,
) -> Reply {
    dialog.key(&KeyEvent::press(key, modifiers), &mut Ctx { platform: Platform::Other, out })
}

fn typed(dialog: &mut NewProjectDialog, text: &str, out: &mut Vec<Action>) {
    let _keep = dialog
        .key(&KeyEvent::typed(text, Modifiers::NONE), &mut Ctx { platform: Platform::Other, out });
}

/// The window's height when a test presses `Tab`: too low for the whole dialog.
const LOW: u32 = 400;

/// A dialog with `roots` usable directories, laid out in a `height` px tall window.
fn dialog(roots: usize, height: u32, out: &mut Vec<Action>) -> NewProjectDialog {
    let mut dialog = NewProjectDialog::new(Rgb::new(1, 2, 3), ProjectLimits::default());
    let paths: Vec<PathBuf> = (0..roots).map(|i| PathBuf::from(format!("/w/r{i}"))).collect();
    dialog.add_paths(&paths, &mut Ctx { platform: Platform::Other, out });
    for path in &paths {
        dialog.inspected(path, &DirInfo::Directory(None));
    }
    dialog.layout(&frame(height));
    dialog
}

fn tab(dialog: &mut NewProjectDialog, modifiers: Modifiers, out: &mut Vec<Action>) -> Id {
    let _keep = key(dialog, Key::Named(NamedKey::Tab), modifiers, out);
    dialog.layout(&frame(LOW));
    let id = dialog.controls.ui.focused.unwrap();
    assert!(dialog.controls.rect_of(id).is_some(), "{id:?} is in view");
    id
}

#[test]
fn every_control_is_reachable_by_keyboard_both_ways() {
    let mut out = Vec::new();
    let mut dialog = dialog(1, LOW, &mut out);
    let mut forward = vec![Id::Name];
    loop {
        let id = tab(&mut dialog, Modifiers::NONE, &mut out);
        if id == Id::Name {
            break;
        }
        forward.push(id);
    }
    for wanted in [
        Id::Hex,
        Id::Icon,
        Id::Swatch(11),
        Id::Dir(DirId::Choose),
        Id::Dir(DirId::Up(0)),
        Id::Recipe(RecipeId::Preset(super::super::recipe::Preset::FrontBack)),
        Id::Recipe(RecipeId::AddSession),
        Id::Cancel,
        Id::Create,
    ] {
        assert!(forward.contains(&wanted), "{wanted:?} is a Tab stop: {forward:?}");
    }
    let mut backward = vec![Id::Name];
    for _ in 1..forward.len() {
        backward.push(tab(&mut dialog, Modifiers::SHIFT, &mut out));
    }
    backward[1..].reverse();
    assert_eq!(backward, forward, "Shift+Tab walks the same stops backwards");
}

#[test]
fn the_color_is_chosen_from_the_keyboard() {
    let mut out = Vec::new();
    let mut dialog = dialog(1, 800, &mut out);
    dialog.swatches = [Rgb::new(9, 9, 9); SWATCHES];
    dialog.controls.ui.focused = Some(Id::Swatch(0));
    let _keep = key(&mut dialog, Key::Named(NamedKey::Right), Modifiers::NONE, &mut out);
    assert_eq!(dialog.controls.ui.focused, Some(Id::Swatch(1)));
    let _keep = key(&mut dialog, Key::Char(' '), Modifiers::NONE, &mut out);
    assert_eq!(dialog.color, Rgb::new(9, 9, 9), "Space chooses the swatch");
    dialog.controls.ui.focused = Some(Id::Hex);
    dialog.hex = TextInput::new("", HEX_CHARS);
    typed(&mut dialog, "#102030", &mut out);
    assert_eq!(dialog.color, Rgb::new(0x10, 0x20, 0x30), "any color by its hex");
}

#[test]
fn create_waits_for_a_name_and_a_valid_icon() {
    let mut out = Vec::new();
    let mut dialog = dialog(1, 800, &mut out);
    out.clear();
    dialog.name = TextInput::new("   ", 64);
    assert!(matches!(
        dialog.activate(Id::Create, &mut Ctx { platform: Platform::Other, out: &mut out }),
        Reply::Keep
    ));
    assert!(out.is_empty(), "a blank name keeps the dialog open (FR-PROJ-001)");
    dialog.name = TextInput::new("shop", 64);
    dialog.icon.paste("ab");
    assert!(matches!(
        dialog.activate(Id::Create, &mut Ctx { platform: Platform::Other, out: &mut out }),
        Reply::Keep
    ));
    assert!(out.is_empty(), "two glyphs are not an icon: refused before the dialog closes");
    dialog.icon = icon_input("");
    assert!(matches!(
        dialog.activate(Id::Create, &mut Ctx { platform: Platform::Other, out: &mut out }),
        Reply::Close
    ));
    assert!(
        matches!(&out[..], [Action::CreateProject(draft)] if draft.name == "shop" && draft.icon.is_none())
    );
}

#[test]
fn the_body_scrolls_with_the_most_directories_and_recipe_sessions() {
    let mut out = Vec::new();
    let mut dialog = dialog(16, 840, &mut out);
    for _ in 0..32 {
        dialog.recipe.click(RecipeId::AddSession, &dialog.dirs.paths());
    }
    dialog.layout(&frame(840));
    let area = frame(840).area;
    assert!(dialog.rect.bottom() <= area.bottom(), "the panel stays in the window");
    let inside = |dialog: &NewProjectDialog, id| {
        dialog
            .controls
            .rect_of(id)
            .is_some_and(|r| r.y >= dialog.rect.y && r.bottom() <= dialog.rect.bottom())
    };
    assert!(inside(&dialog, Id::Cancel) && inside(&dialog, Id::Create), "the buttons stay visible");
    assert!(
        dialog.controls.rect_of(Id::Recipe(RecipeId::Remove(31))).is_none(),
        "the last row is scrolled out"
    );
    dialog.controls.ui.focused = Some(Id::Recipe(RecipeId::Remove(31)));
    dialog.layout(&frame(840));
    assert!(
        inside(&dialog, Id::Recipe(RecipeId::Remove(31))),
        "the keyboard's control scrolls into view"
    );
    let before = dialog.controls.rect_of(Id::Recipe(RecipeId::Remove(31))).unwrap();
    let body = dialog.scroll.body();
    assert!(dialog.wheel(-i32::try_from(body.height).unwrap(), Point::new(body.x, body.y)));
    dialog.layout(&frame(840));
    assert_ne!(
        dialog.controls.rect_of(Id::Recipe(RecipeId::Remove(31))),
        Some(before),
        "the wheel scrolls"
    );
}

/// Every control has room: what `Tab` reaches and Enter chooses can be seen, also in the
/// narrowest dialog the settings allow.
#[test]
fn every_control_has_room_in_its_row() {
    let text = crate::overlay::tests::text();
    let mut narrow = Chrome::default();
    narrow.dialog_width = ferrum_config::DialogWidth::new(360).unwrap();
    for metrics in [Chrome::default(), narrow] {
        let mut out = Vec::new();
        let mut dialog = dialog(2, 1200, &mut out);
        let preset = RecipeId::Preset(super::super::recipe::Preset::FrontBack);
        dialog.recipe.click(preset, &dialog.dirs.paths());
        dialog.layout(&Frame { text: &text, metrics, ..frame(1200) });
        let widths = (0..SWATCHES).map(|at| dialog.controls.rect_of(Id::Swatch(at)).unwrap().width);
        let widths: Vec<u32> = widths.collect();
        assert!(widths.iter().all(|width| *width == widths[0]), "{widths:?}");
        for element in &dialog.controls.elements {
            assert!(element.rect().width >= 12, "{element:?} in {:?}", dialog.rect);
        }
    }
}

/// The presets' labels are never cut: they share a row where they fit, as at the normal size,
/// and get one each in a window 300 wide.
#[test]
fn the_presets_have_room_for_their_labels() {
    use super::super::recipe::Preset;
    let text = crate::overlay::tests::text();
    let presets = [
        (Preset::None, strings::PRESET_NONE),
        (Preset::One, strings::PRESET_ONE),
        (Preset::FrontBack, strings::PRESET_FRONT_BACK),
    ];
    for (width, rows) in [(1440, 1), (300, 3)] {
        let mut out = Vec::new();
        let mut dialog = dialog(1, 1200, &mut out);
        let frame = Frame { text: &text, area: Rect::new(0, 0, width, 1200), ..frame(1200) };
        dialog.layout(&frame);
        let rects = presets.map(|(preset, label)| {
            let id = Id::Recipe(RecipeId::Preset(preset));
            let rect = dialog.controls.rect_of(id).unwrap();
            assert_eq!(rect.width, frame.button_width(label), "{label} in {width}");
            assert!(rect.right() <= dialog.rect.right(), "{label} in {width}");
            rect
        });
        let mut ys = rects.map(|rect| rect.y).to_vec();
        ys.dedup();
        assert_eq!(ys.len(), rows, "in {width}: {rects:?}");
        let add = dialog.controls.rect_of(Id::Recipe(RecipeId::AddSession)).unwrap();
        assert!(add.y >= rects[2].bottom(), "the next row is below them");
        let create = dialog.controls.rect_of(Id::Create).unwrap();
        assert!(create.y >= add.bottom(), "the dialog grew with them");
    }
}

/// A project the daemon would refuse is not asked for: the dialog says why and stays, with what was
/// typed.
#[test]
fn a_project_over_a_limit_keeps_the_dialog() {
    let mut out = Vec::new();
    let mut dialog = dialog(2, LOW, &mut out);
    let paths = dialog.dirs.paths();
    dialog.recipe.click(RecipeId::Preset(super::super::recipe::Preset::FrontBack), &paths);
    let mut create = |dialog: &mut NewProjectDialog, set: &dyn Fn(&mut ProjectLimits)| {
        dialog.limits = ProjectLimits::default();
        set(&mut dialog.limits);
        out.clear();
        let reply =
            dialog.activate(Id::Create, &mut Ctx { platform: Platform::Other, out: &mut out });
        (reply, out.len())
    };
    let one_root = create(&mut dialog, &|l| l.max_roots = MaxRoots::new(1).unwrap());
    assert!(matches!(one_root, (Reply::Refuse(Notice::TooManyFolders(1)), 0)), "{one_root:?}");
    let recipe =
        create(&mut dialog, &|l| l.max_recipe_sessions = MaxRecipeSessions::new(1).unwrap());
    assert!(matches!(recipe, (Reply::Refuse(Notice::RecipeTooLong(1)), 0)), "{recipe:?}");
    let sessions = create(&mut dialog, &|l| l.max_sessions = MaxSessions::new(1).unwrap());
    assert!(matches!(sessions, (Reply::Refuse(Notice::RecipeTooLong(1)), 0)), "{sessions:?}");
    let within = create(&mut dialog, &|_| ());
    assert!(matches!(within, (Reply::Close, 1)), "{within:?}");
}

/// The names a preset gives, and what is typed after them.
#[test]
fn a_recipe_name_takes_no_more_characters_than_a_name_may_have() {
    let mut out = Vec::new();
    let mut dialog = dialog(1, LOW, &mut out);
    let mut limits = ProjectLimits::default();
    limits.max_name_chars = MaxNameChars::new(16).unwrap();
    dialog.recipe = NewProjectDialog::new(Rgb::new(1, 2, 3), limits).recipe;
    dialog.recipe.click(RecipeId::AddSession, &["/w/a".into()]);
    let name = dialog.recipe.input(0, super::super::recipe::Column::Name).unwrap();
    name.paste(&"x".repeat(40));
    assert_eq!(name.text().chars().count(), 16);
}
