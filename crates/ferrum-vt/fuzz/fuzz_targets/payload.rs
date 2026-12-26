//! Fuzz target for the payloads of OSC, kitty graphics, sixel and iTerm2 sequences (NFR-REL-01;
//! `docs/08` §2). The body is shared with `tests/fuzz_seeds.rs`.

#![no_main]

#[path = "../../tests/support/payload_body.rs"]
mod payload_body;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| payload_body::run(data));
