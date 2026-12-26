//! The import dialog by keyboard alone: every step, both modes, the folders that are not here,
//! the confirmation of a replace, and leaving it at each step.

use ferrum_project::transfer::{
    Concern, ConcernKind, Concerns, MAX_IMPORT_PROJECTS, MAX_IMPORT_ROOTS, MAX_IMPORT_SESSIONS,
    PreviewProject,
};

use super::*;
use crate::input::{Key, KeyState, Modifiers, NamedKey};
use crate::layout::Platform;
use crate::overlay::tests::frame;

const TAB: Key = Key::Named(NamedKey::Tab);
const ENTER: Key = Key::Named(NamedKey::Enter);
const ESCAPE: Key = Key::Named(NamedKey::Escape);

/// An absolute path here.
fn here(name: &str) -> String {
    let root = if cfg!(windows) { r"C:\w" } else { "/w" };
    Path::new(root).join(name).to_str().unwrap().to_owned()
}

/// A folder of the other family of systems.
const FOREIGN: &str = if cfg!(windows) { "/home/a/web" } else { r"C:\work\web" };

struct Window {
    dialog: Import,
    model: Model,
    height: u32,
}

impl Window {
    fn new(protocol: Protocol) -> Self {
        let projects = vec![crate::overlay::tests::project("Mine", 2)];
        let model = Model { projects, ..Model::default() };
        let mut window = Self { dialog: Import::new(protocol), model, height: 900 };
        window.layout();
        window
    }

    fn layout(&mut self) {
        self.dialog.layout(&frame(self.height), &self.model);
    }

    fn event(&mut self, event: &KeyEvent<'_>) -> (Reply, Vec<Action>) {
        let mut out = Vec::new();
        let ctx = &mut Ctx { platform: Platform::Other, out: &mut out };
        let reply = self.dialog.key(event, ctx);
        self.layout();
        (reply, out)
    }

    fn press(&mut self, key: Key) -> (Reply, Vec<Action>) {
        self.event(&KeyEvent::press(key, Modifiers::NONE))
    }

    /// Tabs to `id`, then Enter.
    fn activate(&mut self, id: Id) -> (Reply, Vec<Action>) {
        self.tab_to(id);
        self.press(ENTER)
    }

    fn tab_to(&mut self, id: Id) {
        for _ in 0..20 {
            if self.dialog.page.controls.ui.focused == Some(id) {
                return;
            }
            let _moved = self.press(TAB);
        }
        panic!("{id:?} is not reachable");
    }

    fn type_text(&mut self, text: &str) {
        self.dialog.input().unwrap().paste(text);
        self.layout();
    }

    fn finish(&mut self, outcome: &TransferOutcome) -> Vec<Action> {
        let mut out = Vec::new();
        self.dialog.finished(outcome, &mut Ctx { platform: Platform::Other, out: &mut out });
        self.layout();
        out
    }

    fn shown(&self) -> String {
        self.dialog.page.shown().replace('\n', " ")
    }

    /// Opens an archive with everything and a project over `roots`.
    fn open(&mut self, roots: &[&str]) {
        self.type_text(&here("all.ferrum"));
        let (_, out) = self.press(ENTER);
        let path = PathBuf::from(here("all.ferrum"));
        assert_eq!(out, [Action::Transfer(TransferRequest::Open { path })]);
        let _asked = self.finish(&TransferOutcome::Opened(Preview {
            parts: vec![Part::Settings, Part::Themes, Part::Projects, Part::Scrollback],
            themes: 3,
            projects: vec![PreviewProject { name: "Shop".into(), sessions: 4 }],
            missing_roots: roots.iter().map(|root| (*root).to_owned()).collect(),
            ..Preview::default()
        }));
    }
}

#[test]
fn a_merge_asks_for_the_folders_that_are_not_here() {
    let mut window = Window::new(Protocol::Transfers);
    window.open(&[&here("gone"), FOREIGN]);
    for text in ["Shop", "Themes: 3", "imported: 4", text::TERMINAL_HISTORY, FOREIGN] {
        assert!(window.shown().contains(text), "{text}: {}", window.shown());
    }
    assert_eq!(window.activate(Id::Main).1, [], "a folder is not said yet");
    window.dialog.inspected(Path::new(&here("gone")), &DirInfo::NotADirectory);
    window.layout();
    assert!(window.shown().contains(text::ROOT_NOT_HERE), "said, and allowed");
    window.tab_to(Id::Root(1));
    window.type_text("web");
    assert_eq!(window.press(ENTER).1, []);
    assert!(window.shown().contains(text::ROOT_NOT_ABSOLUTE));
    let (_, out) = window.activate(Id::BrowseRoot(1));
    let input = window.dialog.roots[1].to.id();
    assert_eq!(out, [Action::PickFolders(PickPurpose::ImportRoot(input))]);
    let mut out = Vec::new();
    let ctx = &mut Ctx { platform: Platform::Other, out: &mut out };
    let gone = TextInput::new("", 1).id();
    window.dialog.picked(gone, &[here("other").into()], ctx);
    window.dialog.picker_failed(gone);
    assert_eq!(window.dialog.problem, None, "the answer to a dialog closed before");
    window.dialog.picked(input, &[here("web").into()], ctx);
    assert_eq!(out, [Action::InspectPaths(vec![here("web").into()])]);
    window.layout();
    let to = |from: &str, to: String| RootMove { from: from.into(), to };
    let roots = vec![to(&here("gone"), here("gone")), to(FOREIGN, here("web"))];
    let request = TransferRequest::Import { mode: ImportMode::Merge, roots };
    for refusal in [TransferFailure::BadRoots, TransferFailure::Busy] {
        assert_eq!(window.activate(Id::Main).1, [Action::Transfer(request.clone())]);
        assert!(window.shown().contains(text::IMPORT_GOES_ON));
        let _checked = window.finish(&TransferOutcome::Failed(refusal));
        assert!(window.shown().contains(FOREIGN), "the archive is still open");
    }
}

#[test]
fn a_replace_names_what_is_lost_and_starts_on_cancel() {
    let mut window = Window::new(Protocol::Transfers);
    window.open(&[]);
    let _chosen = window.activate(Id::Mode(ImportMode::Replace));
    assert_eq!(window.activate(Id::Main).1, [], "asks first");
    for text in [text::LOSE_SETTINGS, text::LOSE_THEMES, "Your projects: Mine", "history: 2"] {
        assert!(window.shown().contains(text), "{text}: {}", window.shown());
    }
    let held = KeyEvent { state: KeyState::Repeated, ..KeyEvent::press(ENTER, Modifiers::NONE) };
    let (reply, out) = window.event(&held);
    assert!(matches!(reply, Reply::Keep) && out.is_empty(), "the held key answers nothing");
    assert_eq!(window.dialog.step, Step::Confirm);
    let (reply, out) = window.press(ENTER);
    assert!(matches!(reply, Reply::Keep) && out.is_empty());
    assert_eq!(window.dialog.step, Step::Review, "Cancel had the keyboard: back, nothing lost");
    let _asked = window.activate(Id::Main);
    let request = TransferRequest::Import { mode: ImportMode::Replace, roots: Vec::new() };
    assert_eq!(window.activate(Id::Main).1, [Action::Transfer(request)]);
    let backup = here("backup-1-data");
    let _none = window.finish(&TransferOutcome::Imported {
        parts: vec![Part::Settings],
        skipped_shortcuts: 2,
        backups: vec![backup.clone().into()],
    });
    assert!(window.shown().contains(&count(text::SHORTCUTS_SKIPPED, 2)));
    assert!(window.shown().contains(&backup) && window.shown().contains(text::IMPORTED));
    let (reply, out) = window.press(ENTER);
    assert!(matches!(reply, Reply::Close) && out.is_empty(), "Close has the keyboard");
}

/// A row at the edge of a page is not drawn there, so the next page has it: no line of the
/// review can be passed over, whatever is above it.
#[test]
fn page_down_shows_every_line_of_the_review() {
    // Every place a page can end at; under Miri, whose time goes with the lines, two are enough.
    let (places, lines) = if cfg!(miri) { (2, 20) } else { (12, 60) };
    for above in 0..places {
        let mut window = Window::new(Protocol::Transfers);
        let line = |of: String, value: &str| Concern {
            kind: ConcernKind::StartupCommand,
            of,
            value: value.into(),
            cut: 0,
        };
        window.open(&[]);
        let mut listed: Vec<Concern> = (0..above).map(|_| line("p".into(), "make")).collect();
        listed.extend((0..lines).map(|n| line(format!("session{n}."), "x y z")));
        window.dialog.preview.merge = Concerns { more: 0, listed };
        window.layout();
        let mut seen = window.shown();
        for _ in 0..lines {
            let _moved = window.press(Key::Named(NamedKey::PageDown));
            seen.push_str(&window.shown());
        }
        for n in 0..lines {
            assert!(seen.contains(&format!("session{n}. types: x y z")), "{above}: {n}");
        }
    }
}

/// `docs/10` §1: what an archive can run or loosen is said, for the way chosen, before *Import*,
/// and the keyboard reaches all of it.
#[test]
fn the_review_names_what_can_run_or_loosens_a_protection() {
    let mut window = Window::new(Protocol::Transfers);
    window.open(&[]);
    assert!(!window.shown().contains("protection"), "nothing to say");
    let concern =
        |kind, of: &str, value: &str| Concern { kind, of: of.into(), value: value.into(), cut: 0 };
    let mut listed = vec![
        concern(ConcernKind::Profile, "zsh", "zsh -c {name}"),
        concern(ConcernKind::ProfileEnv, "zsh", "A=1"),
        concern(ConcernKind::DefaultProfile, "", "zsh"),
        concern(ConcernKind::EditorCommand, "", "vim {file}"),
        concern(ConcernKind::Osc52, "", "ask"),
        concern(ConcernKind::UrlSchemes, "", "ssh"),
        concern(ConcernKind::ClipsDir, "", "/c"),
        concern(ConcernKind::ProfileDir, "zsh", "/d"),
        concern(ConcernKind::PasteConfirmation, "", "off"),
        concern(ConcernKind::BracketedPaste, "", "off"),
        concern(ConcernKind::UpdateCheck, "", "off"),
        concern(ConcernKind::UpdateChannel, "", "beta"),
        Concern { cut: 77, ..concern(ConcernKind::StartupCommand, "p / long", "make…") },
    ];
    window.dialog.preview.merge = Concerns { more: 0, listed: vec![listed.remove(1)] };
    listed.extend((0..60).map(|_| concern(ConcernKind::StartupCommand, "p / s", "make")));
    listed.push(concern(ConcernKind::StartupCommand, "shop / web", "npm start"));
    window.dialog.preview.replace = Concerns { more: 5, listed };
    window.layout();
    assert!(window.shown().contains("Profile zsh sets: A=1"), "{}", window.shown());
    assert!(!window.shown().contains("zsh -c"), "a merge does not bring it");
    let _chosen = window.activate(Id::Mode(ImportMode::Replace));
    let mut seen = window.shown();
    for _ in 0..40 {
        let _moved = window.press(Key::Named(NamedKey::PageDown));
        seen.push_str(&window.shown());
    }
    for line in [
        "at each (78):",
        "Profile zsh runs: zsh -c {name}",
        "New sessions use the profile: zsh",
        "Files open with: vim {file}",
        "(OSC 52): ask",
        "Links that open: ssh",
        "saved in: /c",
        "Profile zsh starts in: /d",
        "several lines are pasted and run: off",
        "(bracketed paste): off",
        "on the network: off",
        "from the channel: beta",
        "make… (cut: 77 more characters are not shown)",
        "Opening shop / web types: npm start",
        "Not listed: 5 more.",
    ] {
        assert!(seen.contains(line), "{line}");
    }
}

/// What is said to apply, and when, is what does (`docs/02` §8).
#[test]
fn an_import_says_when_what_it_brought_applies() {
    use text::{SETTINGS_APPLY, THEMES_LISTED, imported};
    assert_eq!(imported(&[Part::Projects, Part::Scrollback]), text::IMPORTED);
    let all = imported(&[Part::Settings, Part::Themes, Part::Projects]);
    assert!(all.contains(SETTINGS_APPLY) && all.contains(THEMES_LISTED));
    let settings = imported(&[Part::Settings]);
    assert!(settings.contains(SETTINGS_APPLY) && !settings.contains(THEMES_LISTED));
}

#[test]
fn leaving_drops_what_was_unpacked_but_never_a_running_import() {
    let cancel = [Action::Transfer(TransferRequest::Cancel)];
    let mut choosing = Window::new(Protocol::Transfers);
    let (reply, out) = choosing.press(ESCAPE);
    assert!(matches!(reply, Reply::Close) && out.is_empty());
    let mut opening = Window::new(Protocol::Transfers);
    opening.type_text(&here("a.ferrum"));
    let _opening = opening.press(ENTER);
    let (reply, out) = opening.press(ESCAPE);
    assert!(matches!(reply, Reply::Close));
    assert_eq!(out, cancel);
    let mut reviewing = Window::new(Protocol::Transfers);
    reviewing.open(&[]);
    let (reply, out) = reviewing.press(ESCAPE);
    assert!(matches!(reply, Reply::Close));
    assert_eq!(out, cancel);
    let mut importing = Window::new(Protocol::Transfers);
    importing.open(&[]);
    let _importing = importing.activate(Id::Main);
    let (reply, out) = importing.press(ESCAPE);
    assert!(matches!(reply, Reply::Close) && out.is_empty());
}

#[test]
fn an_archive_that_cannot_be_opened_is_asked_for_again() {
    let mut window = Window::new(Protocol::Transfers);
    window.type_text("relative.ferrum");
    assert_eq!(window.press(ENTER).1, []);
    window.dialog.path = field("");
    window.open(&[]);
    let _none = window.finish(&TransferOutcome::Failed(TransferFailure::BadArchive));
    assert!(window.shown().contains(text::failure(TransferFailure::BadArchive)));
    assert_eq!(window.dialog.page.field(), Some(Id::Path));
}

#[test]
fn an_older_daemon_takes_no_projects() {
    let mut window = Window::new(Protocol::Projects);
    window.open(&[FOREIGN]);
    assert!(window.shown().contains(text::IMPORT_NEEDS_DAEMON));
    assert_eq!(window.activate(Id::Main).1, []);
    window.dialog.preview.parts = vec![Part::Settings];
    window.dialog.roots.clear();
    window.layout();
    assert_eq!(window.activate(Id::Main).1.len(), 1, "the settings need no daemon");
}

#[test]
fn every_failure_has_its_own_sentence() {
    let all = [
        TransferFailure::Unreadable,
        TransferFailure::BadArchive,
        TransferFailure::TooNew,
        TransferFailure::TooLarge,
        TransferFailure::TooMany,
        TransferFailure::OverLimits,
        TransferFailure::Exists,
        TransferFailure::DiskFull,
        TransferFailure::BadRoots,
        TransferFailure::Busy,
        TransferFailure::OldDaemon,
        TransferFailure::Interrupted,
        TransferFailure::Kept,
        TransferFailure::Stopped,
        TransferFailure::Failed,
    ];
    let sentences: std::collections::BTreeSet<&str> = all.map(text::failure).into();
    assert_eq!(sentences.len(), all.len());
    let caps = [MAX_IMPORT_PROJECTS, MAX_IMPORT_SESSIONS, MAX_IMPORT_ROOTS];
    let too_many = text::failure(TransferFailure::TooMany);
    assert!(caps.iter().all(|cap| too_many.contains(&cap.to_string())), "{too_many}");
}

/// A picker can answer after its dialog closed: the next import is not given that archive.
#[test]
fn an_archive_picked_for_a_dialog_closed_before_is_not_taken() {
    let mut window = Window::new(Protocol::Transfers);
    let ctx = &mut Ctx { platform: Platform::Other, out: &mut Vec::new() };
    window.dialog.picked(TextInput::new("", 1).id(), &["/old.ferrum".into()], ctx);
    assert_eq!(window.dialog.path.text(), "");
    window.dialog.picked(window.dialog.path.id(), &["/new.ferrum".into()], ctx);
    assert_eq!(window.dialog.path.text(), "/new.ferrum");
}

/// `docs/09` §10: everything is within the keyboard's reach, in a window too low for it too.
#[test]
fn tab_reaches_what_is_scrolled_out_of_view_both_ways() {
    let mut window = Window::new(Protocol::Transfers);
    window.open(&[&here("gone"), FOREIGN]);
    window.height = 420;
    window.layout();
    let mut reached = Vec::new();
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
        let mut stops = Vec::new();
        for _ in 0..8 {
            let _moved = window.event(&KeyEvent::press(TAB, modifiers));
            let id = window.dialog.page.controls.ui.focused.unwrap();
            assert!(window.dialog.page.controls.rect_of(id).is_some(), "{id:?} is not in view");
            stops.push(id);
        }
        reached.push(stops);
    }
    let [forward, mut back] = <[_; 2]>::try_from(reached).unwrap();
    let roots = [Id::Root(0), Id::BrowseRoot(0), Id::Root(1), Id::BrowseRoot(1)];
    let modes = [Id::Mode(ImportMode::Merge), Id::Mode(ImportMode::Replace)];
    let stops = [&modes[1..], &roots, &[Id::Cancel, Id::Main], &modes[..1]].concat();
    assert_eq!(forward, stops);
    back.reverse();
    back.rotate_left(1);
    assert_eq!(back, stops);
}
