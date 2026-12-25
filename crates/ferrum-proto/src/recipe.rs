//! A project's stored startup recipe (protocol 1.7, `FR-PROJ-007`, `docs/09` §8 *Projects*): the
//! settings read and change it. Unlike `RecipeSpec`, which makes a project, it holds everything
//! the project's file does, so what a client does not change comes back as it was.

use serde::{Deserialize, Serialize};

use crate::client::Arrangement;
use crate::list::List;
use crate::redact::Text;

/// A startup recipe as the daemon stores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredRecipe {
    /// Its sessions, in order.
    pub sessions: List<StoredStart>,
    /// How they are arranged.
    pub arrangement: Arrangement,
}

/// One session of a [`StoredRecipe`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredStart {
    /// Session name.
    pub name: Text,
    /// Shell profile name; none: the default profile.
    pub profile: Option<Text>,
    /// Index of the project root it starts in.
    pub root: u16,
    /// Directory below the root it starts in.
    pub subdir: Option<Text>,
    /// Command typed into the shell once it starts.
    pub command: Option<Text>,
}
