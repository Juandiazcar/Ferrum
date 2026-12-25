//! The texts with a place to fill, and the limits they name.

use super::*;

#[test]
fn templates_fill_their_count() {
    let mut out = String::from("stale");
    fill(SESSIONS_MANY, 4, &mut out);
    assert_eq!(out, "4 sessions");
    fill(MEMORY, 38, &mut out);
    assert_eq!(out, "ferrum 38 MB");
    fill(SESSIONS_ONE, 1, &mut out);
    assert_eq!(out, "1 session");
}

/// Finding 30: the notice says the cap the daemon cuts at.
#[test]
fn the_cut_copy_notice_says_the_real_cap() {
    assert_eq!(ferrum_proto::MAX_SELECTION_TEXT_BYTES, 1_000_000);
    assert!(COPY_TRUNCATED.contains(" 1 MB "));
}
