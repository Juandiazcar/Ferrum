//! The startup recipe read and changed from the settings (protocol 1.7).

use ferrum_config::MaxNameChars;
use ferrum_proto::{
    Arrangement, IMAGES_MINOR, NewProject, ProjectId, RecipeEntry, RecipeSpec, Rgb, StoredRecipe,
    StoredStart,
};

use super::*;

fn recipe(names: &[&str]) -> StoredRecipe {
    let start = |name: &&str| StoredStart {
        name: Text::new(*name),
        profile: Some(Text::new("fish")),
        root: 0,
        subdir: Some(Text::new("api")),
        command: Some(Text::new("ls")),
    };
    let sessions = List::new(names.iter().map(start).collect()).unwrap();
    StoredRecipe { sessions, arrangement: Arrangement::SideBySide }
}

impl Rig {
    fn project(&mut self, client: &mut TestClient) -> ProjectId {
        let session = self.session(client);
        self.daemon.sessions[&session].project
    }

    /// The recipe `message` is answered with.
    fn recipe(&mut self, client: &mut TestClient, message: &ClientMessage) -> Option<StoredRecipe> {
        self.send(client, message);
        let answer = self.wait(client, "the recipe", |m| matches!(m, DaemonMessage::Recipe { .. }));
        let DaemonMessage::Recipe { recipe, .. } = answer else { unreachable!() };
        recipe
    }
}

/// Everything of it comes back, the folder below the root too, which no `RecipeSpec` has.
#[test]
fn a_recipe_is_changed_only_as_it_was_seen() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let project_id = rig.project(&mut client);
    let get = ClientMessage::GetRecipe { project_id };
    assert_eq!(rig.recipe(&mut client, &get), None);
    let set = |was, recipe| ClientMessage::SetRecipe { project_id, was, recipe };
    let first = set(None, Some(recipe(&["web"])));
    assert_eq!(rig.recipe(&mut client, &first), Some(recipe(&["web"])));
    assert_eq!(rig.recipe(&mut client, &get), Some(recipe(&["web"])));
    let stale = set(None, Some(recipe(&["logs"])));
    assert_eq!(rig.recipe(&mut client, &stale), Some(recipe(&["web"])), "another window was first");
    let bad = set(Some(recipe(&["web"])), Some(recipe(&[""])));
    assert_eq!(rig.recipe(&mut client, &bad), Some(recipe(&["web"])), "a session needs a name");
    assert_eq!(rig.recipe(&mut client, &set(Some(recipe(&["web"])), None)), None);
}

/// A name over the limit of the user is refused where it is written, and starts no session.
#[test]
fn a_name_over_the_limit_is_in_no_recipe() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let project_id = rig.project(&mut client);
    rig.daemon.config.settings.projects.limits.max_name_chars = MaxNameChars::new(16).unwrap();
    let long = "x".repeat(17);
    let set = |name: &str| ClientMessage::SetRecipe {
        project_id,
        was: None,
        recipe: Some(recipe(&[name])),
    };
    assert_eq!(rig.recipe(&mut client, &set(&long)), None);
    assert!(rig.recipe(&mut client, &set("web")).is_some());
    let entry = RecipeEntry { name: Text::new(long), profile: None, root: 0, command: None };
    let sessions = List::new(vec![entry]).unwrap();
    let new = NewProject {
        name: Text::new("new"),
        color: Rgb { r: 1, g: 2, b: 3 },
        icon: None,
        roots: List::new(vec![Text::new(rig.dir.path().to_string_lossy())]).unwrap(),
        recipe: Some(RecipeSpec { sessions, arrangement: Arrangement::Single }),
        request: 9,
    };
    rig.send(&client, &ClientMessage::NewProject(new));
    let answer =
        rig.wait(&mut client, "the answer", |m| matches!(m, DaemonMessage::Answered { .. }));
    assert_eq!(answer, DaemonMessage::Answered { request: 9, session: None });
}

#[test]
fn an_older_client_neither_reads_nor_changes_a_recipe() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let project_id = rig.project(&mut client);
    let old = rig.connect(ProtocolVersion { minor: IMAGES_MINOR, ..PROTOCOL_VERSION });
    rig.send(
        &old,
        &ClientMessage::SetRecipe { project_id, was: None, recipe: Some(recipe(&["x"])) },
    );
    let get = ClientMessage::GetRecipe { project_id };
    rig.send(&old, &get);
    assert_eq!(rig.recipe(&mut client, &get), None);
    assert!(!old.got.iter().any(|m| matches!(m, DaemonMessage::Recipe { .. })));
}

/// A change dropped because the client sends too fast is answered too: it waits for each one.
#[test]
fn every_change_is_answered() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let project_id = rig.project(&mut client);
    let changes = 2_000;
    let mut answers = 0;
    for _ in 0..changes {
        rig.send(&client, &ClientMessage::SetRecipe { project_id, was: None, recipe: None });
    }
    rig.until("the answers", |_| {
        let new = client.receive();
        answers +=
            client.got[new..].iter().filter(|m| matches!(m, DaemonMessage::Recipe { .. })).count();
        answers == changes
    });
}
