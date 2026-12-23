//! The startup recipe a project keeps (protocol 1.7, `FR-PROJ-007`, `docs/09` §8 *Projects*).
//! `GetRecipe` and `SetRecipe` are both answered with the recipe stored then, so a client whose
//! change was refused, or came after another one, sees what is there instead.

use ferrum_project::{Arrangement, ProjectId as ProjectKey, Recipe, RecipeSession};
use ferrum_proto::{
    ClientMessage, DaemonMessage, List, ProjectId, SETTINGS_MINOR, StoredRecipe, StoredStart, Text,
};

use super::Daemon;
use crate::worker::Job;

impl Daemon {
    /// Replaces the recipe of a project if it is still the one the client saw; a project's opening
    /// is not affected until it opens again.
    pub(super) fn set_recipe(&mut self, client: u64, message: ClientMessage) {
        let ClientMessage::SetRecipe { project_id, was, recipe } = message else { return };
        if !self.clients.get(&client).is_some_and(|c| c.speaks(SETTINGS_MINOR)) {
            return;
        }
        if self.stored_recipe(project_id) == was {
            let _changed = self.change_project(project_id, |parts| {
                parts.recipe = recipe.map(recipe_of);
                Ok(())
            });
        }
        // Once the change is on disk, as any other (`docs/02` §4).
        let recipe = self.stored_recipe(project_id);
        let message = Box::new(DaemonMessage::Recipe { project_id, recipe });
        self.submit(Job::Reply { client, message });
    }

    /// Tells `client` the recipe of a project; none when it has none, or is gone.
    pub(super) fn recipe_reply(&mut self, client: u64, project_id: ProjectId) {
        let recipe = self.stored_recipe(project_id);
        self.replies.push((client, DaemonMessage::Recipe { project_id, recipe }));
    }

    fn stored_recipe(&self, project_id: ProjectId) -> Option<StoredRecipe> {
        self.projects.get(ProjectKey(project_id.0))?.recipe().map(stored)
    }
}

/// The protocol's form of `recipe`.
fn stored(recipe: &Recipe) -> StoredRecipe {
    let start = |session: &RecipeSession| StoredStart {
        name: Text::new(&session.name),
        profile: session.profile.as_ref().map(Text::new),
        root: session.root,
        subdir: session.subdir.as_ref().map(|subdir| Text::new(subdir.to_string_lossy())),
        command: session.command.as_ref().map(Text::new),
    };
    let arrangement = match recipe.arrangement {
        Arrangement::SideBySide => ferrum_proto::Arrangement::SideBySide,
        Arrangement::Single => ferrum_proto::Arrangement::Single,
    };
    // A project's recipe is held to its limit (at most 64 sessions), far below the list cap.
    let sessions = List::new(recipe.sessions.iter().map(start).collect()).unwrap_or_default();
    StoredRecipe { sessions, arrangement }
}

/// The recipe of the protocol's form; checked with its project.
fn recipe_of(stored: StoredRecipe) -> Recipe {
    let session = |start: StoredStart| {
        let mut session = RecipeSession::new(start.name.into_string(), start.root);
        session.profile = start.profile.map(Text::into_string);
        session.subdir = start.subdir.map(|subdir| subdir.into_string().into());
        session.command = start.command.map(Text::into_string);
        session
    };
    let sessions = stored.sessions.into_vec().into_iter().map(session).collect();
    Recipe::new(sessions, super::opening::arrangement_of(stored.arrangement))
}
