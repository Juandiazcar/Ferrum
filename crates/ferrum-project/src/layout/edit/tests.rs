use std::collections::HashSet;

use super::*;

fn key(n: u64) -> SessionKey {
    SessionKey(n)
}

fn pane(n: u64) -> Layout {
    Layout::Pane { session: key(n) }
}

/// 1 | (2 over 3).
fn three() -> Layout {
    let mut layout = pane(1);
    assert!(layout.split(key(1), key(2), Axis::Horizontal, Side::After));
    assert!(layout.split(key(2), key(3), Axis::Vertical, Side::After));
    layout
}

fn valid(layout: &Layout) {
    let known: HashSet<_> = layout.sessions().into_iter().collect();
    assert_eq!(layout.validate(&known), Ok(()), "{layout:?}");
}

#[test]
fn splitting_puts_the_new_pane_on_its_side_with_half_the_space() {
    let layout = three();
    assert_eq!(layout.sessions(), [key(1), key(2), key(3)]);
    let Layout::Split { axis, ratio, second, .. } = &layout else { panic!("not a split") };
    assert_eq!((*axis, *ratio), (Axis::Horizontal, 500));
    assert!(matches!(**second, Layout::Split { axis: Axis::Vertical, ratio: 500, .. }));
    let mut before = pane(1);
    assert!(before.split(key(1), key(2), Axis::Vertical, Side::Before));
    assert_eq!(before.sessions(), [key(2), key(1)]);
    valid(&layout);
}

#[test]
fn a_split_is_refused_for_a_missing_pane_a_shown_session_or_past_the_depth() {
    let mut layout = three();
    assert!(!layout.split(key(9), key(4), Axis::Vertical, Side::After), "no such pane");
    assert!(!layout.split(key(1), key(3), Axis::Vertical, Side::After), "already shown");
    let mut deep = pane(0);
    for n in 1..=u64::try_from(MAX_LAYOUT_DEPTH).unwrap() {
        assert!(deep.split(key(n - 1), key(n), Axis::Vertical, Side::After));
    }
    let last = key(u64::try_from(MAX_LAYOUT_DEPTH).unwrap());
    assert_eq!(deep.depth_of(last), Some(MAX_LAYOUT_DEPTH));
    assert!(!deep.split(last, key(999), Axis::Vertical, Side::After), "past the depth cap");
    valid(&deep);
}

#[test]
fn replace_swap_and_without_keep_one_pane_per_session() {
    let mut layout = three();
    assert!(layout.replace(key(2), key(7)));
    assert_eq!(layout.sessions(), [key(1), key(7), key(3)]);
    assert!(!layout.replace(key(1), key(3)), "a session shows in one pane");
    assert!(!layout.replace(key(2), key(8)), "no pane shows 2 any more");
    assert!(layout.swap(key(1), key(3)));
    assert_eq!(layout.sessions(), [key(3), key(7), key(1)]);
    assert!(!layout.swap(key(1), key(1)));
    assert!(!layout.swap(key(1), key(9)));
    let two = layout.clone().without(key(7)).unwrap();
    assert_eq!(two.sessions(), [key(3), key(1)]);
    assert!(matches!(two, Layout::Split { axis: Axis::Horizontal, .. }));
    assert_eq!(pane(1).without(key(1)), None);
    assert_eq!(layout.first_pane(), key(3));
    valid(&layout);
}

#[test]
fn ratios_are_addressed_in_pre_order_and_bounded() {
    let mut layout = three();
    assert_eq!(layout.splits(), 2);
    assert!(layout.set_ratio(1, 250));
    assert_eq!((layout.ratio(0), layout.ratio(1), layout.ratio(2)), (Some(500), Some(250), None));
    assert!(layout.set_ratio(0, 999));
    assert!(!layout.set_ratio(0, 0) && !layout.set_ratio(0, RATIO_SCALE), "1..=999 only");
    assert!(!layout.set_ratio(2, 400), "no third split");
    // Deeper on the first side: (1 over 4) | (2 over 3); split 1 is 1-over-4, split 2 is 2-over-3.
    assert!(layout.split(key(1), key(4), Axis::Vertical, Side::After));
    assert!(layout.set_ratio(1, 100) && layout.set_ratio(2, 900));
    let Layout::Split { first, second, .. } = &layout else { panic!("not a split") };
    assert!(matches!(**first, Layout::Split { ratio: 100, .. }));
    assert!(matches!(**second, Layout::Split { ratio: 900, .. }));
}

#[test]
fn equalize_gives_every_pane_of_a_row_the_same_share() {
    // 1 | 2 | (3 over 4) as a chain of horizontal splits: three columns of a third each.
    let mut layout = pane(1);
    assert!(layout.split(key(1), key(2), Axis::Horizontal, Side::After));
    assert!(layout.split(key(2), key(3), Axis::Horizontal, Side::After));
    assert!(layout.split(key(3), key(4), Axis::Vertical, Side::After));
    assert!(layout.set_ratio(0, 900) && layout.set_ratio(1, 100) && layout.set_ratio(2, 10));
    layout.equalize();
    assert_eq!(
        (layout.ratio(0), layout.ratio(1), layout.ratio(2)),
        (Some(333), Some(500), Some(500))
    );
    valid(&layout);
}

#[test]
fn edited_layouts_round_trip_through_toml() {
    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct File {
        layout: Layout,
    }
    let mut layout = three();
    assert!(layout.split(key(1), key(4), Axis::Vertical, Side::Before));
    assert!(layout.set_ratio(2, 618));
    let text = toml::to_string(&File { layout: layout.clone() }).unwrap();
    let back: File = toml::from_str(&text).unwrap();
    assert_eq!(back.layout, layout);
}
