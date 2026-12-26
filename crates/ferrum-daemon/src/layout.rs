//! Layouts between the project model (a tree of [`SessionKey`]s) and the protocol (a flat
//! pre-order list of [`SessionId`]s): the daemon's session ids are its project keys.
//!
//! The UI (`ferrum-app`) uses the same conversions for the layouts it shows and stores.
//!
//! Converting untrusted protocol input never recurses: the list is read with an explicit stack,
//! and the tree shape and depth are then checked by [`Layout::validate`] (`FR-PROJ-005`).

use std::collections::HashSet;

use ferrum_project::{Axis, Layout, MAX_LAYOUT_DEPTH, SessionKey};
use ferrum_proto::{self as proto, LayoutNode, List, PerMille, SessionId};

/// The protocol form of a project layout (`None` is an empty layout).
pub fn to_proto(layout: Option<&Layout>) -> proto::Layout {
    let mut nodes = Vec::new();
    let mut stack: Vec<&Layout> = layout.into_iter().collect();
    while let Some(node) = stack.pop() {
        match node {
            Layout::Pane { session } => nodes.push(LayoutNode::Pane(SessionId(session.0))),
            Layout::Split { axis, ratio, first, second } => {
                let axis = match axis {
                    Axis::Horizontal => proto::Axis::Horizontal,
                    Axis::Vertical => proto::Axis::Vertical,
                };
                let ratio = PerMille::try_from(*ratio).unwrap_or(PerMille::HALF);
                nodes.push(LayoutNode::Split { axis, ratio });
                stack.push(second);
                stack.push(first);
            }
        }
    }
    // A valid project layout has at most one pane per session, far fewer than the list cap.
    proto::Layout(List::new(nodes).unwrap_or_default())
}

/// `layout` with each pane's session replaced by its pair in `pairs`. Recursion is bounded: the
/// layout is a validated project layout, at most `MAX_LAYOUT_DEPTH` deep.
pub(crate) fn renumbered(layout: Layout, pairs: &[(SessionKey, SessionKey)]) -> Layout {
    match layout {
        Layout::Pane { session } => {
            let to = pairs.iter().find(|(from, _)| *from == session).map_or(session, |p| p.1);
            Layout::Pane { session: to }
        }
        Layout::Split { axis, ratio, first, second } => Layout::Split {
            axis,
            ratio,
            first: Box::new(renumbered(*first, pairs)),
            second: Box::new(renumbered(*second, pairs)),
        },
    }
}

/// A pending split while reading the pre-order list.
struct Open {
    axis: Axis,
    ratio: u16,
    first: Option<Layout>,
}

/// The project layout of a protocol layout whose panes are all in `known`; `Ok(None)` for an
/// empty list.
///
/// # Errors
/// [`InvalidLayout`] when the list is not a well-formed tree within [`MAX_LAYOUT_DEPTH`] or names
/// an unknown session.
#[allow(clippy::implicit_hasher, reason = "`Layout::validate` takes the default hasher's set")]
pub fn from_proto(
    layout: &proto::Layout,
    known: &HashSet<SessionKey>,
) -> Result<Option<Layout>, InvalidLayout> {
    let nodes = layout.0.as_slice();
    if nodes.is_empty() {
        return Ok(None);
    }
    let tree = tree(nodes).ok_or(InvalidLayout)?;
    tree.validate(known).map_err(|_| InvalidLayout)?;
    Ok(Some(tree))
}

/// `layout` without the panes of the sessions that `is_gone`; one that is no tree stays as it is.
pub(crate) fn without(
    layout: proto::Layout,
    is_gone: impl Fn(SessionKey) -> bool,
) -> proto::Layout {
    let Some(whole) = tree(layout.0.as_slice()) else { return layout };
    let gone: Vec<SessionKey> = whole.sessions().into_iter().filter(|key| is_gone(*key)).collect();
    if gone.is_empty() {
        return layout;
    }
    to_proto(gone.into_iter().try_fold(whole, Layout::without).as_ref())
}

/// A layout list that is not a valid tree of known sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLayout;

/// The tree of a non-empty pre-order list, without the session checks.
fn tree(nodes: &[LayoutNode]) -> Option<Layout> {
    let mut open: Vec<Open> = Vec::new();
    let mut done: Option<Layout> = None;
    for node in nodes {
        if done.is_some() {
            return None; // nodes after a complete tree
        }
        let mut finished = match *node {
            LayoutNode::Pane(id) => Layout::Pane { session: SessionKey(id.0) },
            LayoutNode::Split { axis, ratio } => {
                if open.len() >= MAX_LAYOUT_DEPTH {
                    return None;
                }
                let axis =
                    if axis == proto::Axis::Vertical { Axis::Vertical } else { Axis::Horizontal };
                open.push(Open { axis, ratio: ratio.get(), first: None });
                continue;
            }
            _ => return None,
        };
        // Close every split whose second child just completed.
        loop {
            let Some(top) = open.last_mut() else {
                done = Some(finished);
                break;
            };
            let Some(first) = top.first.take() else {
                top.first = Some(finished);
                break;
            };
            let Open { axis, ratio, .. } = open.pop()?;
            finished =
                Layout::Split { axis, ratio, first: Box::new(first), second: Box::new(finished) };
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(ids: &[u64]) -> HashSet<SessionKey> {
        ids.iter().map(|&id| SessionKey(id)).collect()
    }

    #[test]
    fn layouts_round_trip_and_bad_lists_are_refused() {
        let layout = Layout::equal(&[SessionKey(1), SessionKey(2), SessionKey(3)], Axis::Vertical);
        let wire = to_proto(layout.as_ref());
        assert_eq!(from_proto(&wire, &keys(&[1, 2, 3])), Ok(layout));
        assert_eq!(from_proto(&wire, &keys(&[1, 2])), Err(InvalidLayout), "unknown session");
        let split = LayoutNode::Split { axis: proto::Axis::Horizontal, ratio: PerMille::HALF };
        let pane = |id| LayoutNode::Pane(SessionId(id));
        let bad = |nodes: Vec<LayoutNode>| proto::Layout(List::new(nodes).unwrap());
        assert_eq!(
            from_proto(&bad(vec![split, pane(1)]), &keys(&[1])),
            Err(InvalidLayout),
            "missing child"
        );
        assert_eq!(
            from_proto(&bad(vec![pane(1), pane(2)]), &keys(&[1, 2])),
            Err(InvalidLayout),
            "two roots"
        );
        assert_eq!(
            from_proto(&bad(vec![split; MAX_LAYOUT_DEPTH + 1]), &keys(&[])),
            Err(InvalidLayout)
        );
        assert_eq!(from_proto(&proto::Layout::default(), &keys(&[])), Ok(None));
    }
}
