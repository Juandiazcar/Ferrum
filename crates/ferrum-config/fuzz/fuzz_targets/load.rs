//! Fuzz target for loading `settings.toml` (`docs/08` §2: `config::load`).
//! The body is shared with `tests/fuzz_seeds.rs`.

#![no_main]

#[path = "../../tests/support/fuzz_body.rs"]
mod fuzz_body;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| fuzz_body::load(input));
