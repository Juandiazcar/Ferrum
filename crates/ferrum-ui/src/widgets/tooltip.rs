//! A session item's hover tooltip (`docs/09` §2: "full name, cwd, profile, PID, uptime"),
//! shown after the pointer rests on the item for `window.tooltip_delay_ms`.

use ferrum_render::Rect;

use crate::draw::{Canvas, TextSize, TextStyleSpec, UiText};
use crate::geometry::{Point, Scale};
use crate::model::SessionEntry;
use crate::strings;
use crate::tokens;
use crate::widgets::form;

/// Seconds in a minute and in an hour.
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;

/// The tooltip's lines.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Tooltip {
    lines: Vec<String>,
    anchor: Point,
}

/// `seconds` as `1h 02m 03s`.
fn uptime(seconds: u64) -> String {
    strings::UPTIME_HMS
        .replace(strings::HOURS, &(seconds / HOUR).to_string())
        .replace(strings::MINUTES, &format!("{:02}", seconds % HOUR / MINUTE))
        .replace(strings::SECONDS, &format!("{:02}", seconds % MINUTE))
}

impl Tooltip {
    /// The tooltip of `session` at `anchor`, `now` being seconds since the Unix epoch.
    pub fn new(session: &SessionEntry, anchor: Point, now: u64) -> Self {
        let details = &session.details;
        let fill = |template: &str, value: &dyn std::fmt::Display| {
            let mut line = String::new();
            strings::fill(template, value, &mut line);
            line
        };
        let (pid, up) = details
            .process
            .map_or((strings::UNKNOWN.to_owned(), strings::UNKNOWN.to_owned()), |(pid, start)| {
                (pid.to_string(), uptime(now.saturating_sub(start)))
            });
        let lines = vec![
            session.name.clone(),
            strings::TOOLTIP_CWD
                .replace(strings::DIR, details.cwd.as_deref().unwrap_or(strings::UNKNOWN)),
            strings::TOOLTIP_PROFILE.replace(strings::PROFILE, &details.profile),
            fill(strings::TOOLTIP_PID, &pid),
            fill(strings::TOOLTIP_UPTIME, &up),
        ];
        Self { lines, anchor }
    }

    /// A tooltip of `lines` at `anchor`.
    pub(crate) fn of(lines: Vec<String>, anchor: Point) -> Self {
        Self { lines, anchor }
    }

    /// The lines.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Its rectangle inside `area`.
    pub fn rect(&self, area: Rect, scale: Scale, text: &UiText) -> Rect {
        let line = scale.px(tokens::TYPE_BODY).saturating_add(scale.px(tokens::SPACING));
        let pad = scale.px(tokens::SPACING * 2);
        let width =
            self.lines.iter().map(|l| text.width(l, TextSize::Small)).max().unwrap_or_default();
        let count = u32::try_from(self.lines.len()).unwrap_or(u32::MAX);
        let size = (
            width.saturating_add(pad.saturating_mul(2)),
            line.saturating_mul(count).saturating_add(pad.saturating_mul(2)),
        );
        crate::overlay::anchored(area, size, self.anchor)
    }

    /// Paints it into `rect`.
    pub fn paint(&self, canvas: &mut Canvas<'_, '_>, rect: Rect) {
        form::panel(canvas, rect);
        let chrome = canvas.theme.chrome;
        let scale = canvas.scale;
        let line = scale.px(tokens::TYPE_BODY).saturating_add(scale.px(tokens::SPACING));
        let pad = scale.px(tokens::SPACING * 2);
        let mut y = rect.y.saturating_add(pad);
        for (index, text) in self.lines.iter().enumerate() {
            let (weight, color) = if index == 0 {
                (tokens::WEIGHT_SESSION, chrome.text)
            } else {
                (tokens::WEIGHT_BODY, chrome.muted)
            };
            let row = Rect {
                x: rect.x.saturating_add(pad),
                y,
                width: rect.width.saturating_sub(pad),
                height: line,
            };
            canvas.text(text, row.x, row, TextStyleSpec { size: TextSize::Small, weight, color });
            y = y.saturating_add(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{SessionChips, SessionDetails, SessionState};
    use ferrum_proto::SessionId;

    #[test]
    fn it_shows_name_cwd_profile_pid_and_uptime() {
        let details = SessionDetails {
            cwd: Some("/w/api".into()),
            profile: "zsh".into(),
            process: Some((42, 1_000)),
            ..SessionDetails::default()
        };
        let session = SessionEntry {
            id: SessionId(1),
            name: "api".into(),
            state: SessionState::Running,
            details,
            chips: SessionChips::default(),
        };
        let tooltip = Tooltip::new(&session, Point::new(0, 0), 1_000 + HOUR + 2 * MINUTE + 3);
        assert_eq!(
            tooltip.lines(),
            ["api", "cwd: /w/api", "profile: zsh", "PID: 42", "uptime: 1h 02m 03s"]
        );
        let unknown = SessionEntry { details: SessionDetails::default(), ..session };
        assert_eq!(Tooltip::new(&unknown, Point::new(0, 0), 0).lines()[3], "PID: -");
    }
}
