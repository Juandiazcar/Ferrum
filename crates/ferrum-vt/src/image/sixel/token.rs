//! The characters of sixel data (manual, *Sixel control codes*).

use super::color::Definition;

/// First character that stands for six pixels, all of them off.
const FIRST_PIXELS: u8 = b'?';
/// Last one: all of them on.
const LAST_PIXELS: u8 = b'~';
/// Most parameters read after a control character: `#Pc;Pu;Px;Py;Pz`.
const MAX_PARAMETERS: usize = 5;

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
}

/// Reads the tokens of the data.
#[derive(Default)]
pub(super) struct Tokens {
    bytes: Vec<u8>,
    at: usize,
}

impl Tokens {
    pub(super) fn new(bytes: Vec<u8>) -> Self {
        Self { bytes, at: 0 }
    }

    /// Starts again.
    pub(super) fn rewind(&mut self) {
        self.at = 0;
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// The parameters at the reading position, and how many there are. A missing one is 0.
    fn parameters(&mut self) -> ([u32; MAX_PARAMETERS], usize) {
        let mut values = [0u32; MAX_PARAMETERS];
        let mut count = 0;
        while let Some(byte) = self.peek() {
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

    /// Skips the characters that mean nothing in sixel data, line breaks above all.
    fn next(&mut self) -> Option<Token> {
        while let Some(byte) = self.peek() {
            self.at += 1;
            let token = match byte {
                FIRST_PIXELS..=LAST_PIXELS => {
                    Some(Token::Pixels { bits: byte - FIRST_PIXELS, count: 1 })
                }
                b'!' => self.repeated(),
                b'#' => Some(self.color()),
                b'"' => {
                    let ([vertical, horizontal, width, height, _], _) = self.parameters();
                    Some(Token::Raster { vertical, horizontal, size: (width, height) })
                }
                b'$' => Some(Token::Return),
                b'-' => Some(Token::NextBand),
                _ => None,
            };
            if token.is_some() {
                return token;
            }
        }
        None
    }
}
