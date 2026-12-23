//! The messages protocol 1.7 adds (settings), for the golden bytes of `golden.rs`.

use ferrum_proto::{
    Arrangement, ClientMessage, DaemonMessage, List, ProjectId, StoredRecipe, StoredStart, Text,
    Uuid,
};

const PROJECT: ProjectId = ProjectId(Uuid::from_u128(0x0123_4567_89AB_CDEF_0123_4567_89AB_CDEF));

fn recipe() -> StoredRecipe {
    let text = |value: &str| Some(Text::new(value));
    let server = StoredStart {
        name: Text::new("server"),
        profile: text("fish"),
        root: 1,
        subdir: text("api"),
        command: text("cargo run"),
    };
    let plain = StoredStart {
        name: Text::new("logs"),
        profile: None,
        root: 0,
        subdir: None,
        command: None,
    };
    let sessions = List::new(vec![server, plain]).unwrap_or_default();
    StoredRecipe { sessions, arrangement: Arrangement::SideBySide }
}

/// The client messages of 1.7.
pub(crate) fn client() -> Vec<(&'static str, ClientMessage)> {
    let set = ClientMessage::SetRecipe { project_id: PROJECT, was: Some(recipe()), recipe: None };
    vec![
        ("reload_settings", ClientMessage::ReloadSettings),
        ("get_recipe", ClientMessage::GetRecipe { project_id: PROJECT }),
        ("set_recipe", set),
    ]
}

/// The daemon message of 1.7.
pub(crate) fn daemon() -> Vec<(&'static str, DaemonMessage)> {
    vec![("recipe", DaemonMessage::Recipe { project_id: PROJECT, recipe: Some(recipe()) })]
}
