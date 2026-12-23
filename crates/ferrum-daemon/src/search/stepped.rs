//! A regular expression matched one byte at a time. `regex` looks for a match in one call that
//! nothing can interrupt, and a large expression takes half a second over one window; this
//! simulation of the same automaton (Thompson, leftmost-first) asks at every byte whether to stop.

use std::ops::Range;

use ferrum_proto::SearchOptions;
use regex_automata::nfa::thompson::{NFA, State, WhichCaptures};
use regex_automata::util::primitives::StateID;
use regex_automata::util::syntax;

/// The compiled expression.
pub struct Stepped(NFA);

/// The states alive at one position, by priority, each with the start of its match.
struct Threads {
    alive: Vec<(StateID, usize)>,
    /// Per state, the last round it was added in.
    seen: Vec<usize>,
    round: usize,
}

impl Threads {
    fn clear(&mut self) {
        self.alive.clear();
        self.round += 1;
    }
}

/// What a search needs beside the expression, kept between its matches.
pub(super) struct Scratch {
    now: Threads,
    next: Threads,
    stack: Vec<StateID>,
}

impl Stepped {
    /// `None` when the expression is invalid or takes more than `size` bytes.
    pub(super) fn new(query: &str, options: SearchOptions, size: usize) -> Option<Self> {
        let config = NFA::config().which_captures(WhichCaptures::None).nfa_size_limit(Some(size));
        NFA::compiler()
            .syntax(syntax::Config::new().case_insensitive(!options.is_case_sensitive))
            .configure(config)
            .build(query)
            .ok()
            .map(Self)
    }

    /// Bytes the compiled expression takes: they follow the states a look goes through.
    pub(super) fn size(&self) -> usize {
        self.0.memory_usage()
    }

    pub(super) fn scratch(&self) -> Scratch {
        let threads =
            || Threads { alive: Vec::new(), seen: vec![0; self.0.states().len()], round: 1 };
        Scratch { now: threads(), next: threads(), stack: Vec::new() }
    }

    /// The match `regex` finds in `text` from byte `at` on; `None` without one, or once `stop`
    /// says so.
    pub(super) fn find_at(
        &self,
        text: &str,
        at: usize,
        scratch: &mut Scratch,
        stop: &mut dyn FnMut() -> bool,
    ) -> Option<Range<usize>> {
        let Scratch { now, next, stack } = scratch;
        now.clear();
        let mut found = None;
        for pos in at..=text.len() {
            if stop() {
                return None;
            }
            if found.is_none() && text.is_char_boundary(pos) {
                stack.push(self.0.start_anchored());
                self.follow(text, (pos, pos), stack, now);
            }
            if found.is_some() && now.alive.is_empty() {
                break;
            }
            next.clear();
            let byte = text.as_bytes().get(pos).copied();
            for &(id, start) in &now.alive {
                let state = self.0.state(id);
                if matches!(state, State::Match { .. }) {
                    found = Some(start..pos);
                    break; // the ones after it have less priority
                }
                if let Some(to) = byte.and_then(|byte| step(state, byte)) {
                    stack.push(to);
                    self.follow(text, (start, pos + 1), stack, next);
                }
            }
            std::mem::swap(now, next);
        }
        found
    }

    /// Adds to `threads` every state that the one on the `stack` leads to at `pos` without
    /// reading a byte, by priority.
    fn follow(
        &self,
        text: &str,
        (start, pos): (usize, usize),
        stack: &mut Vec<StateID>,
        threads: &mut Threads,
    ) {
        while let Some(id) = stack.pop() {
            match threads.seen.get_mut(id.as_usize()) {
                Some(seen) if *seen != threads.round => *seen = threads.round,
                _ => continue,
            }
            match self.0.state(id) {
                State::Look { look, next } => {
                    if self.0.look_matcher().matches(*look, text.as_bytes(), pos) {
                        stack.push(*next);
                    }
                }
                State::Union { alternates } => stack.extend(alternates.iter().rev()),
                State::BinaryUnion { alt1, alt2 } => stack.extend([*alt2, *alt1]),
                State::Capture { next, .. } => stack.push(*next),
                State::Fail => {}
                _ => threads.alive.push((id, start)),
            }
        }
    }
}

/// Where `state` goes on `byte`.
fn step(state: &State, byte: u8) -> Option<StateID> {
    match state {
        State::ByteRange { trans } => trans.matches_byte(byte).then_some(trans.next),
        State::Sparse(sparse) => sparse.matches_byte(byte),
        State::Dense(dense) => dense.matches_byte(byte),
        _ => None,
    }
}
