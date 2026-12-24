//! Ligatures (`FR-TERM-019`): characters such as `->` that a font draws as one sign, on for the
//! font families the user chose. The font shapes a run of cells and every cell keeps its column:
//! it draws the glyph its character became, nothing when the sign of another cell covers it, or
//! its own character. Only printable ASCII is shaped, which the ligatures of terminal fonts are
//! made of; everything else is drawn as without them.
//!
//! What runs became is remembered in a table of a fixed size, taken from the glyph cache's
//! budget. With ligatures off there is no table and nothing here runs.

use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;

use super::{Glyphs, Placement};
use crate::font::metrics::{SIZE_Q_ONE, f32_from};
use crate::font::{CellMetrics, Glyph, Presentation, TextStyle};
use crate::target::Target;

/// Most cells shaped at once; the painter divides a longer run between two letters or digits.
pub(crate) const MAX_RUN: usize = 64;
/// Remembered runs. A 200×60 screen holds about 1 000 words; a run that lost its place is shaped
/// again when it is drawn.
const RUNS: usize = 1024;
/// Places a run can have: enough that a screen's runs seldom push each other out.
const WAYS: usize = 16;

/// What the cells of a run draw, one after another: the glyph of its font, [`ITSELF`] or
/// [`NOTHING`].
pub(crate) type Cells = [u16; MAX_RUN];
/// The cell draws its own character (glyph 0 is a missing one, which is never a ligature).
pub(crate) const ITSELF: u16 = 0;
/// The sign of another cell covers this one. No font has as many glyphs.
pub(crate) const NOTHING: u16 = u16::MAX;

/// The characters of a run; zeros after them.
type Text = [u8; MAX_RUN];

/// A remembered run.
#[derive(Debug, Clone, Copy)]
struct Run {
    text: Text,
    style: TextStyle,
    size_q: u32,
    cells: Cells,
}

/// The table, while ligatures are on.
#[derive(Debug)]
pub(crate) struct Runs(Vec<Run>);

impl Runs {
    /// Bytes of a table.
    pub(crate) const BYTES: usize = RUNS * size_of::<Run>();

    pub(crate) fn new() -> Self {
        let none = Run {
            text: [0; MAX_RUN],
            style: TextStyle::REGULAR,
            size_q: 0,
            cells: [ITSELF; MAX_RUN],
        };
        Self(vec![none; RUNS])
    }

    /// The places a run can have, and which of them it takes when all are in use.
    fn set(text: &Text, style: TextStyle, size_q: u32) -> (std::ops::Range<usize>, usize) {
        let mut hasher = FxHasher::default();
        (text, style, size_q).hash(&mut hasher);
        let (sets, ways) = ((RUNS / WAYS) as u64, WAYS as u64);
        let first = usize::try_from(hasher.finish() % sets).unwrap_or_default() * WAYS;
        let own = usize::try_from(hasher.finish() / sets % ways).unwrap_or_default();
        (first..first + WAYS, own)
    }

    fn get(&self, text: &Text, style: TextStyle, size_q: u32) -> Option<Cells> {
        let is_it = |run: &&Run| run.text == *text && run.style == style && run.size_q == size_q;
        self.0.get(Self::set(text, style, size_q).0)?.iter().find(is_it).map(|run| run.cells)
    }

    /// Remembers `run` in a free place, or in its own one. Not in the place of the oldest: a screen
    /// draws its runs in the same order every time, so with one run too many each would find its
    /// place taken.
    fn put(&mut self, run: Run) {
        let (places, own) = Self::set(&run.text, run.style, run.size_q);
        let places = self.0.get_mut(places).unwrap_or_default();
        let free = places.iter().position(|place| place.size_q == 0);
        if let Some(place) = places.get_mut(free.unwrap_or(own)) {
            *place = run;
        }
    }
}

impl Glyphs {
    /// Turns ligatures on for these font families; they show when one of them is the font of the
    /// text.
    pub fn set_ligatures(&mut self, families: &[String]) {
        if self.ligature_fonts != families {
            self.ligature_fonts = families.to_vec();
            self.follow_ligatures();
        }
    }

    /// Makes the table, or drops it, when ligatures went on or off for the font in use. The
    /// table is part of the glyph cache's budget, so the cache starts again.
    pub(super) fn follow_ligatures(&mut self) {
        let family = self.fonts.family();
        let is_on = self.ligature_fonts.iter().any(|font| font.eq_ignore_ascii_case(family));
        if is_on != self.runs.is_some() {
            self.runs = is_on.then(Runs::new);
            self.set_cache_bytes(self.cache_cap);
            self.generation = super::next_generation();
        }
    }

    /// Whether the text of cells of `metrics` has ligatures. A sign made for cells that touch
    /// does not fit cells with space between them (CSS Text 4 §9.2 has the same rule).
    pub(crate) fn has_ligatures(&self, metrics: &CellMetrics) -> bool {
        self.runs.is_some() && metrics.width == metrics.advance
    }

    /// What each cell of `run` draws: printable ASCII in one style, at most [`MAX_RUN`] cells.
    pub(crate) fn ligate(&mut self, run: &[u8], style: TextStyle, metrics: &CellMetrics) -> Cells {
        let mut text = [0; MAX_RUN];
        for (to, from) in text.iter_mut().zip(run) {
            *to = *from;
        }
        let size_q = metrics.size_q;
        if let Some(cells) = self.runs.as_ref().and_then(|runs| runs.get(&text, style, size_q)) {
            return cells;
        }
        let cells = self.shape_run(run, style, size_q).unwrap_or([ITSELF; MAX_RUN]);
        if let Some(runs) = &mut self.runs {
            runs.put(Run { text, style, size_q, cells });
        }
        cells
    }

    /// Shapes `run` with the font of its first character; `None` when the font lacks one of the
    /// characters or a cell would need more than one glyph.
    fn shape_run(&mut self, run: &[u8], style: TextStyle, size_q: u32) -> Option<Cells> {
        let text = std::str::from_utf8(run).ok()?;
        let base = self.ligature_glyph(*run.first()?, style);
        let mut cells = [NOTHING; MAX_RUN];
        let mut is_whole = true;
        let face = self.fonts.face(base.face)?;
        let context = &mut self.shaper.context;
        face.with_font(self.fonts.system(), |font| {
            let mut shaper = context
                .builder(font)
                .size(f32_from(size_q) / SIZE_Q_ONE)
                .variations(face.weight_setting(base.weight))
                .build();
            shaper.add_str(text);
            shaper.shape_with(|cluster| {
                let start = usize::try_from(cluster.source.start).unwrap_or(usize::MAX);
                match (cluster.glyphs, cells.get_mut(start)) {
                    ([glyph], Some(cell)) if glyph.id != 0 => *cell = glyph.id,
                    _ => is_whole = false,
                }
            });
        })?;
        for (cell, ch) in cells.iter_mut().zip(run) {
            let own = self.ligature_glyph(*ch, style);
            is_whole &= own.face == base.face;
            if *cell == own.id {
                *cell = ITSELF;
            }
        }
        is_whole.then_some(cells)
    }

    /// The glyph of `ch` itself.
    fn ligature_glyph(&mut self, ch: u8, style: TextStyle) -> Glyph {
        self.fonts.glyph(char::from(ch), style, Presentation::Text)
    }

    /// Draws glyph `id`, which the run with the character `ch` gave the cell at `place`.
    pub(crate) fn draw_ligated(
        &mut self,
        target: &mut Target<'_>,
        (ch, style): (u8, TextStyle),
        id: u16,
        place: &Placement,
    ) {
        let glyph = Glyph { id, ..self.ligature_glyph(ch, style) };
        self.draw(target, glyph, place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_run_too_many_does_not_push_out_the_others() {
        let mut runs = Runs::new();
        let run = |number: u32| {
            let mut text = [0; MAX_RUN];
            for (to, from) in text.iter_mut().zip(number.to_le_bytes()) {
                *to = from;
            }
            Run { text, style: TextStyle::REGULAR, size_q: 1, cells: [ITSELF; MAX_RUN] }
        };
        let places = |run: &Run| Runs::set(&run.text, run.style, run.size_q).0;
        let same: Vec<Run> =
            (0..).map(run).filter(|run| places(run).start == 0).take(WAYS + 1).collect();
        let mut draw = || {
            let mut shaped = 0;
            for run in &same {
                if runs.get(&run.text, run.style, run.size_q).is_none() {
                    runs.put(*run);
                    shaped += 1;
                }
            }
            shaped
        };
        assert_eq!(draw(), WAYS + 1);
        assert_eq!(draw(), 2, "the two that share a place");
    }
}
