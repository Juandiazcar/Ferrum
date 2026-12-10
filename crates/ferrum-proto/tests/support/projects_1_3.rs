//! The messages protocol 1.3 adds (the sidebar's projects and their requests' `Answered`), for the
//! golden bytes of `golden.rs`.

use ferrum_proto::{
    Arrangement, ClientMessage, DaemonMessage, List, NewProject, ProjectChange, ProjectEvent,
    ProjectId, RecipeEntry, RecipeSpec, Rgb, SessionEvent, SessionId, Text, Uuid,
};

const PROJECT: ProjectId = ProjectId(Uuid::from_u128(0x0123_4567_89AB_CDEF_0123_4567_89AB_CDEF));
const SESSION: SessionId = SessionId(7);

fn roots() -> List<Text> {
    List::new(vec![Text::new("/src/front"), Text::new("/src/back")]).unwrap()
}

fn recipe() -> RecipeSpec {
    let front = RecipeEntry {
        name: Text::new("front"),
        profile: None,
        root: 0,
        command: Some(Text::new("npm run dev")),
    };
    let back = RecipeEntry {
        name: Text::new("back"),
        profile: Some(Text::new("zsh")),
        root: 1,
        command: None,
    };
    RecipeSpec {
        sessions: List::new(vec![front, back]).unwrap(),
        arrangement: Arrangement::SideBySide,
    }
}

/// The client messages of 1.3.
pub(crate) fn client() -> Vec<(&'static str, ClientMessage)> {
    use ClientMessage as M;
    let new = NewProject {
        name: Text::new("Shop"),
        roots: roots(),
        color: Rgb { r: 0x22, g: 0x88, b: 0xCC },
        icon: Some(Text::new("λ")),
        recipe: Some(recipe()),
        request: 3,
    };
    let set_roots =
        M::UpdateProject { project_id: PROJECT, change: ProjectChange::SetRoots(roots()) };
    vec![
        ("new_project", M::NewProject(new)),
        ("remove_project", M::RemoveProject { project_id: PROJECT }),
        ("open_project", M::OpenProject { project_id: PROJECT, request: 4 }),
        (
            "quick_terminal",
            M::QuickTerminal { name: Text::new("Scratch"), root: Text::new("/home/u"), request: 5 },
        ),
        (
            "duplicate_layout",
            M::DuplicateLayout { project_id: PROJECT, name: Text::new("Shop 2"), request: 6 },
        ),
        ("set_roots", set_roots),
    ]
}

/// The daemon messages of 1.3.
pub(crate) fn daemon() -> Vec<(&'static str, DaemonMessage)> {
    use DaemonMessage as M;
    let started = SessionEvent::Started {
        pid: 4_242,
        started_at: 1_765_000_000,
        profile: Some(Text::new("zsh")),
    };
    vec![
        ("answered", M::Answered { request: 7, session: Some(SESSION) }),
        ("project_removed", M::ProjectEvent(ProjectEvent::Removed { project_id: PROJECT })),
        ("session_started", M::SessionEvent { session_id: SESSION, event: started }),
    ]
}

/// The arrangements.
pub(crate) fn arrangements() -> Vec<(&'static str, Arrangement)> {
    vec![("single", Arrangement::Single), ("side_by_side", Arrangement::SideBySide)]
}
