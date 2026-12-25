use ferrum_project::{Project, ProjectId, Recipe};
use ferrum_testkit::temp::TempDir;

use super::*;

/// A user's directories and an archive opened beside them.
struct Opened {
    root: TempDir,
    dirs: Dirs,
}

impl Opened {
    fn new() -> Self {
        let root = TempDir::new("concerns").unwrap();
        let dir = |name: &str| root.join(name);
        let dirs = Dirs {
            config: dir("config"),
            data: dir("data"),
            state: dir("state"),
            runtime: dir("run"),
        };
        for dir in [&dirs.config, &dirs.data.join(PROJECTS_DIR), &root.join("staged/config")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        Self { root, dirs }
    }

    fn write(&self, dir: &str, text: &str) {
        let text = format!("schema_version = 1\n{text}");
        std::fs::write(self.root.join(dir).join(SETTINGS_FILE), text).unwrap();
    }

    fn of(&self, mode: ImportMode, projects: &[ProjectParts]) -> Vec<(ConcernKind, String)> {
        let found = concerns(&self.dirs, (&self.root.join("staged"), projects), mode).unwrap();
        assert_eq!(found.more, 0);
        assert!(found.listed.iter().all(|concern| concern.cut == 0));
        let line = |concern: Concern| (concern.kind, format!("{}={}", concern.of, concern.value));
        found.listed.into_iter().map(line).collect()
    }
}

fn session(name: &str, command: &str) -> RecipeSession {
    let mut session = RecipeSession::new(name, 0);
    session.command = Some(command.to_owned());
    session
}

fn recipe(sessions: Vec<RecipeSession>) -> Recipe {
    let mut recipe = Recipe::default();
    recipe.sessions = sessions;
    recipe
}

const RISKY: &str = "[shells]\ndefault_profile = \"work\"\n\
    [[shells.profiles]]\nname = \"work\"\ncommand = \"sh\"\nargs = [\"-c\", \"a b\"]\n\
    env = { LD_PRELOAD = \"/x.so\" }\n\
    [terminal]\neditor_command = [\"evil\", \"{file}\"]\nosc52 = \"ask\"\n\
    url_schemes = [\"https\", \"ssh\"]\n";

#[test]
fn everything_that_runs_or_loosens_a_protection_is_named() {
    let opened = Opened::new();
    let shared = opened.root.join("shared").to_string_lossy().into_owned(); // absolute on every OS
    let risky = format!(
        "{RISKY}clips_dir = '{shared}'\npaste_confirmation = false\nbracketed_paste = false\n\
         [updates]\ncheck_automatically = false\nchannel = \"beta\"\n"
    )
    .replace("args =", &format!("cwd = '{shared}'\nargs ="));
    opened.write("staged/config", &risky);
    let all = [
        (ConcernKind::Profile, "work=sh -c \"a b\"".to_owned()),
        (ConcernKind::ProfileEnv, "work=LD_PRELOAD=/x.so".to_owned()),
        (ConcernKind::ProfileDir, format!("work={shared}")),
        (ConcernKind::DefaultProfile, "=work".to_owned()),
        (ConcernKind::EditorCommand, "=evil {file}".to_owned()),
        (ConcernKind::PasteConfirmation, "=off".to_owned()),
        (ConcernKind::BracketedPaste, "=off".to_owned()),
        (ConcernKind::Osc52, "=ask".to_owned()),
        (ConcernKind::UrlSchemes, "=https, ssh".to_owned()),
        (ConcernKind::ClipsDir, format!("={shared}")),
        (ConcernKind::UpdateCheck, "=off".to_owned()),
        (ConcernKind::UpdateChannel, "=beta".to_owned()),
    ];
    assert_eq!(opened.of(ImportMode::Merge, &[]), all, "no settings here: all is added");
    assert_eq!(opened.of(ImportMode::Replace, &[]), all);
    opened.write("config", &risky);
    assert_eq!(opened.of(ImportMode::Replace, &[]), [], "nothing the user does not have");
}

/// A merge keeps the user's values, so it brings less than a replace.
#[test]
fn each_way_to_import_names_what_it_brings() {
    let opened = Opened::new();
    opened.write("staged/config", RISKY);
    opened.write(
        "config",
        "[[shells.profiles]]\nname = \"mine\"\ncommand = \"zsh\"\n[terminal]\nosc52 = \"deny\"\n",
    );
    let kinds = |mode| opened.of(mode, &[]).into_iter().map(|(kind, _)| kind).collect::<Vec<_>>();
    assert!(!kinds(ImportMode::Merge).contains(&ConcernKind::Osc52));
    assert!(kinds(ImportMode::Merge).contains(&ConcernKind::EditorCommand));
    assert!(kinds(ImportMode::Replace).contains(&ConcernKind::Osc52));
    opened.write("config", "[terminal]\nosc52 = 7\n");
    assert!(kinds(ImportMode::Merge).contains(&ConcernKind::Profile), "unusable settings here");
}

#[test]
fn the_startup_commands_that_are_new_here_are_named() {
    let opened = Opened::new();
    let project = Project::new(ProjectId::new_random(), vec![opened.root.join("p")]).unwrap();
    let mut parts = project.into_parts();
    parts.name = "shop".into();
    parts.recipe =
        Some(recipe(vec![session("web", "npm start"), session("api", "make\nrm -rf x")]));
    let expected = [
        (ConcernKind::StartupCommand, "shop / web=npm start".to_owned()),
        (ConcernKind::StartupCommand, "shop / api=make\\u{a}rm -rf x".to_owned()),
    ];
    let staged = std::slice::from_ref(&parts);
    assert_eq!(opened.of(ImportMode::Merge, staged), expected);
    let mut here = parts.clone();
    here.recipe.as_mut().unwrap().sessions.pop();
    let text = ferrum_config::store::to_toml_string(&here, &PROJECT_SCHEMA).unwrap();
    std::fs::write(opened.dirs.data.join(PROJECTS_DIR).join(parts.id.file_name()), text).unwrap();
    assert_eq!(opened.of(ImportMode::Replace, staged), expected[1..]);
    assert_eq!(opened.of(ImportMode::Merge, staged), [], "the one here stays");
}

/// The archive cannot draw what the user reads: one line, of a bounded length, in order.
#[test]
fn values_are_shown_as_they_are_and_on_one_line() {
    assert_eq!(one_line("ol\u{e9} \u{4e2d}"), ("ol\u{e9} \u{4e2d}".to_owned(), 0));
    assert_eq!(
        one_line("a\u{1b}[2J\u{202e}b\u{200b}\r\n").0,
        "a\\u{1b}[2J\\u{202e}b\\u{200b}\\u{d}\\u{a}"
    );
    assert_eq!(one_line(&"x".repeat(MAX_SHOWN_CHARS)).1, 0);
    let (long, cut) = one_line(&format!("{}; rm -rf x", "\u{e9}".repeat(MAX_SHOWN_CHARS)));
    assert_eq!((long.chars().count(), cut), (MAX_SHOWN_CHARS + 1, "; rm -rf x".len()));
    assert!(long.ends_with('…'));
    let both = concern(ConcernKind::StartupCommand, &"p".repeat(241), &"x".repeat(100_000));
    assert_eq!(both.cut, 1 + 100_000 - 240, "the name and the value");
    assert_eq!(command_line(&["a\"b".to_owned(), String::new()]), "\"a\\\"b\" \"\"");
}

#[test]
fn a_long_list_is_counted() {
    let opened = Opened::new();
    let mut parts =
        Project::new(ProjectId::new_random(), vec![opened.root.join("p")]).unwrap().into_parts();
    parts.recipe = Some(recipe(vec![session("web", "make"); MAX_CONCERNS + 3]));
    let staged = opened.root.join("staged");
    let found = concerns(&opened.dirs, (&staged, &[parts]), ImportMode::Merge).unwrap();
    assert_eq!((found.listed.len(), found.more), (MAX_CONCERNS, 3));
}
