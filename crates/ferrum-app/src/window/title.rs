//! The window's title: its project, by which the system's lists of windows tell them apart.

use super::AppWindow;

/// The app's name: the title of a window that shows no project.
pub(super) const TITLE: &str = "Ferrum";

impl AppWindow {
    /// Puts the project's name in the title, when it is another one.
    pub(crate) fn name_after(&mut self, project: Option<&str>) {
        if self.project.as_deref() != project {
            self.project = project.map(str::to_owned);
            self.window.set_title(&self.title());
        }
    }

    /// The title now.
    pub(crate) fn title(&self) -> String {
        self.project.as_ref().map_or(TITLE.to_owned(), |project| format!("{project} - {TITLE}"))
    }
}
