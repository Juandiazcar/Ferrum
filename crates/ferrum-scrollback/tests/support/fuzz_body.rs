//! The body of the `decode_chunk` fuzz target, shared with `tests/fuzz_seeds.rs`: arbitrary bytes
//! stand for a corrupt sealed chunk or spill record.

use ferrum_scrollback::{ChunkBuf, DecodedLine, decode_chunk};

/// Runs one fuzz input.
pub(crate) fn run(input: &[u8]) {
    let mut buf = ChunkBuf::new();
    if decode_chunk(input, &mut buf).is_ok() {
        // The contract: after Ok every line of the chunk decodes.
        let mut line = DecodedLine::new();
        for index in 0..buf.line_count() {
            assert!(matches!(buf.line(index, &mut line), Some(Ok(()))));
        }
    }
    // A failed decode must leave the buffer reusable for the next input.
    assert!(decode_chunk(input, &mut buf).is_ok() || buf.line_count() == 0);
}
