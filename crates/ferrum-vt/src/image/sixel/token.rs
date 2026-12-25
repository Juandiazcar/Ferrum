//! The characters of sixel data (manual, *Sixel control codes*).

use super::color::Definition;
use crate::image::bytes::ImageBytes;

/// First character that stands for six pixels, all of them off.
const FIRST_PIXELS: u8 = b'?';
/// Last one: all of them on.
const LAST_PIXELS: u8 = b'~';
/// Most parameters read after a control character: `#Pc;Pu;Px;Py;Pz`.
const MAX_PARAMETERS: usize = 5;
/// Most characters of them: a token is short, so that a step of the decoder is.
const MAX_PARAMETER_BYTES: usize = 256;

/// What one or a few characters mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Token {
    /// `count` columns of six pixels; bit 0 is the top one.
    Pixels { bits: u8, count: u32 },
    /// `# Pc`: selects a color register.
    Select(usize),
    /// `# Pc ; Pu ; Px ; Py ; Pz`: defines it and selects it.
    Define(usize, Definition),
    /// `" Pan ; Pad ; Ph ; Pv`: the shape of the pixels and the size of the image.
    Raster { vertical: u32, horizontal: u32, size: (u32, u32) },
    /// `$`: back to the start of the band.
    Return,
    /// `-`: the next band.
    NextBand,
    /// A character that means nothing here, a line break above all.
    Nothing,
}

/// Reads the tokens of the data.
pub(super) struct Tokens {
    bytes: ImageBytes,
    at: usize,
}

impl Tokens {
    pub(super) fn new(bytes: ImageBytes) -> Self {
        Self { bytes, at: 0 }
    }

    /// Starts again.
    pub(super) fn rewind(&mut self) {
        self.at = 0;
    }

    /// Bytes read.
    pub(super) fn position(&self) -> usize {
        self.at
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.from(self.at).first().copied()
    }

    /// The parameters at the reading position, and how many there are. A missing one is 0.
    fn parameters(&mut self) -> ([u32; MAX_PARAMETERS], usize) {
        let mut values = [0u32; MAX_PARAMETERS];
        let mut count = 0;
        for _ in 0..MAX_PARAMETER_BYTES {
            let Some(byte) = self.peek() else { break };
            match byte {
                b'0'..=b'9' => {
                    count = count.max(1);
                    if let Some(value) = values.get_mut(count - 1) {
                        *value = value.saturating_mul(10).saturating_add(u32::from(byte - b'0'));
                    }
                }
                b';' => count = count.max(1).saturating_add(1),
                _ => break,
            }
            self.at += 1;
        }
        (values, count)
    }

    /// `!`, a count and the character it repeats; `None` when no pixels follow.
    fn repeated(&mut self) -> Option<Token> {
        let ([count, ..], _) = self.parameters();
        let byte = self.peek().filter(|byte| (FIRST_PIXELS..=LAST_PIXELS).contains(byte))?;
        self.at += 1;
        Some(Token::Pixels { bits: byte - FIRST_PIXELS, count: count.max(1) })
    }

    fn color(&mut self) -> Token {
        let ([register, system, x, y, z], count) = self.parameters();
        let register = super::index(register);
        match Definition::new(system, [x, y, z]).filter(|_| count >= MAX_PARAMETERS) {
            Some(definition) => Token::Define(register, definition),
            None => Token::Select(register),
        }
    }
}

impl Iterator for Tokens {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        let byte = self.peek()?;
        self.at += 1;
        Some(match byte {
            FIRST_PIXELS..=LAST_PIXELS => Token::Pixels { bits: byte - FIRST_PIXELS, count: 1 },
            b'!' => self.repeated().unwrap_or(Token::Nothing),
            b'#' => self.color(),
            b'"' => {
                let ([vertical, horizontal, width, height, _], _) = self.parameters();
                Token::Raster { vertical, horizontal, size: (width, height) }
            }
            b'$' => Token::Return,
            b'-' => Token::NextBand,
            _ => Token::Nothing,
        })
    }
}
