//! Errors of the UI crate.

/// What can fail while building the UI's values.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum UiError {
    /// The built-in theme file does not parse (a build defect, caught by a test).
    #[error("the built-in theme is invalid")]
    Theme,
    /// The fonts cannot draw at the requested size.
    #[error("the font cannot be used at this size")]
    Font(#[from] ferrum_render::RenderError),
}
