//! The name a misspelled one was probably meant to be.

/// The candidate closest to a name, if one is close enough to mention. A wrong
/// guess is worse than none, so a short name has to match almost exactly and a
/// long one can survive a few slips.
pub(crate) fn nearest<'a>(
    name: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let limit = (name.len() / 3).clamp(1, 3);
    let lower = name.to_lowercase();
    let length = lower.chars().count();
    // Most can be ruled out at a glance.
    let is_near = |candidate: &&str| {
        *candidate != name && (candidate.len().abs_diff(length) <= limit || !candidate.is_ascii())
    };
    candidates
        .into_iter()
        .filter(is_near)
        .map(|candidate| (distance(&lower, &candidate.to_lowercase()), candidate))
        .filter(|(distance, _)| *distance <= limit)
        // Of two as close, the one that agrees with it for longer reads as the
        // likelier; after that, any fixed order will do.
        .min_by_key(|&(distance, candidate)| {
            (distance, std::cmp::Reverse(shared_start(name, candidate)), candidate)
        })
        .map(|(_, candidate)| candidate)
}

fn shared_start(left: &str, right: &str) -> usize {
    left.bytes().zip(right.bytes()).take_while(|(a, b)| a == b).count()
}

/// How many characters have to be added, removed, replaced or swapped with their
/// neighbour to turn one text into the other. Swaps count once because they are
/// what typing produces.
fn distance(from: &str, to: &str) -> usize {
    let (from, to): (Vec<char>, Vec<char>) = (from.chars().collect(), to.chars().collect());
    let mut before_last = vec![0; to.len() + 1];
    let mut last: Vec<usize> = (0..=to.len()).collect();
    for row in 1..=from.len() {
        let mut current = vec![row];
        for column in 1..=to.len() {
            let replaced = last[column - 1] + usize::from(from[row - 1] != to[column - 1]);
            let mut best = replaced.min(last[column] + 1).min(current[column - 1] + 1);
            if row > 1
                && column > 1
                && from[row - 1] == to[column - 2]
                && from[row - 2] == to[column - 1]
            {
                best = best.min(before_last[column - 2] + 1);
            }
            current.push(best);
        }
        before_last = std::mem::replace(&mut last, current);
    }
    last[to.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_name_is_offered_only_when_it_is_close() {
        let names = ["phi", "pi", "name", "counter", "x"];
        assert_eq!(nearest("pii", names), Some("pi"));
        assert_eq!(nearest("nmae", names), Some("name"));
        assert_eq!(nearest("Countr", names), Some("counter"));
        assert_eq!(nearest("colour", names), None);
        assert_eq!(nearest("name", names), None);
    }

    #[test]
    fn distances_count_single_slips() {
        for (from, to, want) in
            [("", "abc", 3), ("abc", "", 3), ("abc", "acb", 1), ("kitten", "sitting", 3)]
        {
            assert_eq!(distance(from, to), want, "{from} to {to}");
        }
    }
}
