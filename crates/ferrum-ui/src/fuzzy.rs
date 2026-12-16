//! Fuzzy matching for the quick switch (`FR-PROJ-006`): the query's characters must appear in
//! the candidate in order, ignoring case (full Unicode lowercase on both sides); among the ways
//! they can appear, the best scoring one counts. Matches at the start of a word rank highest,
//! then consecutive matches, so `fe` finds `frontend` before `life` and `fb` finds `front-back`.

/// Points for each matched character.
const MATCH: u32 = 1;
/// Extra points when a match follows the previous one: typing a run of a name ranks it higher.
const CONSECUTIVE: u32 = 2;
/// Extra points for a match at the start of a word (after a non-alphanumeric character):
/// initials and word prefixes rank highest, above runs inside a word.
const WORD_START: u32 = 3;

/// The candidate lowercased, each character with whether it starts a word.
fn lowered(candidate: &str) -> Vec<(char, bool)> {
    let mut out = Vec::with_capacity(candidate.len());
    let mut previous: Option<char> = None;
    for ch in candidate.chars() {
        let starts = previous.is_none_or(|p| !p.is_alphanumeric());
        out.extend(ch.to_lowercase().enumerate().map(|(n, low)| (low, starts && n == 0)));
        previous = Some(ch);
    }
    out
}

/// The score of `candidate` for `query`; `None` when it does not match. An empty query matches
/// everything with 0. The best alignment is found by dynamic programming over the query and the
/// candidate (quick-switch sized: names are capped).
pub(crate) fn score(query: &str, candidate: &str) -> Option<u32> {
    let wanted: Vec<char> =
        query.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    if wanted.is_empty() {
        return Some(0);
    }
    let text = lowered(candidate);
    // best[j]: the best score with the query so far ending on text[j] (None: impossible).
    let mut best: Vec<Option<u32>> = vec![None; text.len()];
    for (index, &want) in wanted.iter().enumerate() {
        let mut next = vec![None; text.len()];
        let mut before: Option<u32> = None; // the best of the previous row strictly left of j
        for (j, &(ch, starts)) in text.iter().enumerate() {
            let previous = if index == 0 { Some(0) } else { before };
            let run = (index > 0 && j > 0)
                .then(|| best.get(j - 1).copied().flatten().map(|s| s.saturating_add(CONSECUTIVE)))
                .flatten();
            if ch == want
                && let Some(base) = previous.max(run)
                && let Some(slot) = next.get_mut(j)
            {
                let bonus = if starts { WORD_START } else { 0 };
                *slot = Some(base.saturating_add(MATCH).saturating_add(bonus));
            }
            before = before.max(best.get(j).copied().flatten());
        }
        best = next;
    }
    best.into_iter().flatten().max()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_must_appear_in_order_ignoring_case() {
        assert!(score("fe", "Frontend").is_some());
        assert!(score("ef", "Frontend").is_none(), "order matters");
        assert!(score("xyz", "Frontend").is_none());
        assert_eq!(score("", "anything"), Some(0));
        assert!(score("front end", "frontend").is_some(), "spaces in the query are ignored");
    }

    #[test]
    fn the_documented_order_holds() {
        assert!(score("fe", "frontend") > score("fe", "life"), "fe finds frontend before life");
        assert!(score("fb", "front-back") > score("fb", "xfxb"), "initials");
        assert!(score("fro", "frontend") > score("fro", "fxrxo"), "a run beats a scattered match");
        // `a` at the word start and `b` after it beat `ab` as a run inside `xab` (5 > 4).
        assert_eq!(score("ab", "a xab"), Some(MATCH * 2 + WORD_START), "the best alignment counts");
    }

    #[test]
    fn characters_with_a_longer_lowercase_match_themselves() {
        assert!(score("İ", "İstanbul").is_some());
        assert!(score("i̇s", "İstanbul").is_some());
    }
}
