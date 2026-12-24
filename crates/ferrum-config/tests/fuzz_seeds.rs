//! Runs the `load` and `theme` fuzz bodies on their committed corpora and on random bytes, so a
//! regression is caught by `cargo test` on every platform and not only by the nightly fuzz job.

#[path = "support/fuzz_body.rs"]
mod fuzz_body;

use std::fs;
use std::path::Path;

use proptest::prelude::*;

#[test]
fn every_corpus_file_runs_clean() {
    for (target, run) in [("load", fuzz_body::load as fn(&[u8])), ("theme", fuzz_body::theme)] {
        let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("fuzz/corpus").join(target);
        let mut ran = 0;
        for entry in fs::read_dir(corpus).expect("corpus directory").flatten() {
            run(&fs::read(entry.path()).expect("corpus file"));
            ran += 1;
        }
        assert!(ran > 0, "the corpus of {target} is empty");
    }
}

proptest! {
    #[test]
    fn random_bytes_run_clean(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        fuzz_body::load(&bytes);
        fuzz_body::theme(&bytes);
    }
}
