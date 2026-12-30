//! Which line of a text each line of another one is: the comparison under what is new since my last look.

use std::collections::{BTreeMap, BTreeSet};

/// How many pairs of lines are compared one by one, where no line that is there once says how two runs lie next to each
/// other. Of longer runs nothing counts as there before: the text may be a file of any size that a tool made.
const MOST_PAIRS: usize = 1 << 20;

/// How many lines are looked at in all. A text can be written so that each line that is there once uncovers only one more,
/// and what is left of it when they are used up counts as new. It is many times what a change made by hand needs.
const MOST_LINES: usize = 1 << 22;

/// The place in `before` of each line of `after` that was there, in the order that they have there.
///
/// Lines that both have once are matched first, so a new function does not take the closing brace of the one next to it.
pub(crate) fn matched(before: &[&str], after: &[&str]) -> Vec<Option<usize>> {
    let mut matched = vec![None; after.len()];
    // A line that one of them alone has is matched with nothing.
    let in_after: BTreeSet<&str> = after.iter().copied().collect();
    let (old_places, before): (Vec<usize>, Vec<&str>) = lines_in(before, &in_after).unzip();
    let in_before: BTreeSet<&str> = before.iter().copied().collect();
    let (places, after): (Vec<usize>, Vec<&str>) = lines_in(after, &in_before).unzip();

    let mut parts = vec![(0..before.len(), 0..after.len())];
    let mut lines_left = MOST_LINES;
    while let Some((mut old, mut new)) = parts.pop() {
        while !old.is_empty() && !new.is_empty() && before[old.start] == after[new.start] {
            matched[places[new.start]] = Some(old_places[old.start]);
            (old.start, new.start) = (old.start + 1, new.start + 1);
        }
        while !old.is_empty() && !new.is_empty() && before[old.end - 1] == after[new.end - 1] {
            (old.end, new.end) = (old.end - 1, new.end - 1);
            matched[places[new.end]] = Some(old_places[old.end]);
        }
        let Some(left) = lines_left.checked_sub(old.len() + new.len()) else {
            continue;
        };
        lines_left = left;
        let once = there_once(&before[old.clone()], &after[new.clone()]);
        if once.is_empty() {
            for (in_old, in_new) in longest(&before[old.clone()], &after[new.clone()]) {
                matched[places[new.start + in_new]] = Some(old_places[old.start + in_old]);
            }
            continue;
        }
        let mut from = (old.start, new.start);
        for (in_old, in_new) in once {
            let (in_old, in_new) = (old.start + in_old, new.start + in_new);
            matched[places[in_new]] = Some(old_places[in_old]);
            parts.push((from.0..in_old, from.1..in_new));
            from = (in_old + 1, in_new + 1);
        }
        parts.push((from.0..old.end, from.1..new.end));
    }
    matched
}

/// The lines of `text` that are in `other`, each with its place.
fn lines_in<'a>(
    text: &[&'a str],
    other: &BTreeSet<&str>,
) -> impl Iterator<Item = (usize, &'a str)> {
    let lines = text.iter().copied().enumerate();
    lines.filter(|(_, line)| other.contains(line))
}

/// The places of the lines that `before` and `after` have once each, as many as come in the same order in both.
fn there_once(before: &[&str], after: &[&str]) -> Vec<(usize, usize)> {
    let in_before = once(before);
    let mut pairs: Vec<(usize, usize)> = once(after)
        .into_iter()
        .filter_map(|(line, new)| Some((*in_before.get(line)?, new)))
        .collect();
    pairs.sort_unstable_by_key(|(_, new)| *new);

    // The longest run of them that rises in `before` too. `ends[n]` is the pair that ends the best run of n + 1.
    let mut ends: Vec<usize> = Vec::new();
    let mut comes_after: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for (at, (old, _)) in pairs.iter().enumerate() {
        let length = ends.partition_point(|end| pairs[*end].0 < *old);
        comes_after.push(length.checked_sub(1).map(|shorter| ends[shorter]));
        match ends.get_mut(length) {
            Some(end) => *end = at,
            None => ends.push(at),
        }
    }
    let mut run = Vec::with_capacity(ends.len());
    let mut at = ends.last().copied();
    while let Some(pair) = at {
        run.push(pairs[pair]);
        at = comes_after[pair];
    }
    run.reverse();
    run
}

/// The place of each line that `text` has once.
fn once<'a>(text: &[&'a str]) -> BTreeMap<&'a str, usize> {
    let mut places: BTreeMap<&str, Option<usize>> = BTreeMap::new();
    for (at, line) in text.iter().enumerate() {
        places
            .entry(line)
            .and_modify(|place| *place = None)
            .or_insert(Some(at));
    }
    let places = places.into_iter();
    places
        .filter_map(|(line, place)| Some((line, place?)))
        .collect()
}

/// The places in both of the longest run of lines that they have in the same order.
fn longest(before: &[&str], after: &[&str]) -> Vec<(usize, usize)> {
    let width = after.len() + 1;
    if before.len().saturating_mul(after.len()) > MOST_PAIRS {
        return Vec::new();
    }
    // How long the longest run is that starts at a line of each, or later.
    let mut lengths = vec![0_u32; (before.len() + 1) * width];
    let cell = |old: usize, new: usize| old * width + new;
    for old in (0..before.len()).rev() {
        for new in (0..after.len()).rev() {
            lengths[cell(old, new)] = match before[old] == after[new] {
                true => lengths[cell(old + 1, new + 1)] + 1,
                false => lengths[cell(old + 1, new)].max(lengths[cell(old, new + 1)]),
            };
        }
    }
    let (mut old, mut new, mut run) = (0, 0, Vec::new());
    while old < before.len() && new < after.len() {
        if before[old] == after[new] {
            run.push((old, new));
            (old, new) = (old + 1, new + 1);
        } else if lengths[cell(old + 1, new)] >= lengths[cell(old, new + 1)] {
            old += 1;
        } else {
            new += 1;
        }
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `after` with a `+` before each line that was not there.
    fn compared(before: &str, after: &str) -> String {
        let before: Vec<&str> = before.split(' ').filter(|line| !line.is_empty()).collect();
        let after: Vec<&str> = after.split(' ').filter(|line| !line.is_empty()).collect();
        let matched = matched(&before, &after);
        let marked = after.iter().zip(matched).map(|(line, was)| match was {
            Some(_) => (*line).to_owned(),
            None => format!("+{line}"),
        });
        marked.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_line_is_new_when_it_was_not_there_in_that_order() {
        assert_eq!(compared("a b c", "a b c"), "a b c");
        assert_eq!(compared("", "a b"), "+a +b");
        assert_eq!(compared("a b c", "a c"), "a c");
        assert_eq!(compared("a b c", "a x b c y"), "a +x b c +y");
        assert_eq!(compared("a b", "a a b"), "a +a b", "it is there twice now");
        assert_eq!(compared("a b c d", "b c d a"), "b c d +a", "it moved");
    }

    #[test]
    fn a_new_block_does_not_take_the_brace_of_the_one_next_to_it() {
        let one = "fn-one { x }";
        assert_eq!(
            compared(one, "fn-two { y } fn-one { x }"),
            "+fn-two +{ +y +} fn-one { x }"
        );
        assert_eq!(
            compared(one, "fn-one { x } fn-two { y }"),
            "fn-one { x } +fn-two +{ +y +}"
        );
        let two = "fn-one { x } fn-two { y }";
        let between = "fn-one { x } fn-new { z } fn-two { y }";
        assert_eq!(
            compared(two, between),
            "fn-one { x } +fn-new +{ +z +} fn-two { y }"
        );
    }

    #[test]
    fn lines_that_are_there_more_than_once_are_matched_in_the_longest_run() {
        assert_eq!(compared("x a b a b y", "z b a b a z"), "+z b a b +a +z");
    }

    /// Every text of up to five lines out of three.
    fn small_texts() -> Vec<Vec<&'static str>> {
        let mut texts = vec![vec![]];
        let mut last = texts.clone();
        for _ in 0..5 {
            last = last
                .iter()
                .flat_map(|text| ["a", "b", "c"].map(|line| [text.as_slice(), &[line]].concat()))
                .collect();
            texts.extend(last.iter().cloned());
        }
        texts
    }

    #[test]
    fn each_line_is_matched_with_one_like_it_and_in_the_same_order() {
        let texts = small_texts();
        for before in &texts {
            let whole = 0..before.len();
            assert!(matched(before, before).into_iter().eq(whole.map(Some)));
            for after in &texts {
                let mut next = 0;
                for (line, was) in after.iter().zip(matched(before, after)) {
                    let Some(was) = was else { continue };
                    assert!(was >= next, "{before:?} {after:?}");
                    assert_eq!(before[was], *line, "{before:?} {after:?}");
                    next = was + 1;
                }
            }
        }
    }

    #[test]
    fn a_text_that_uncovers_one_line_at_a_time_is_not_compared_for_minutes() {
        let names: Vec<String> = (0..20_000).map(|at: u32| at.to_string()).collect();
        let text = |between: [&'static str; 2]| -> Vec<&str> {
            let pairs = names.windows(2);
            pairs
                .flat_map(|pair| [&pair[1], between[0], between[1], &pair[0]])
                .collect()
        };

        let matched = matched(&text(["x", "y"]), &text(["y", "x"]));

        assert!(matched.iter().any(Option::is_some));
        assert!(matched.iter().any(Option::is_none));
    }

    #[test]
    fn long_runs_with_no_line_of_their_own_are_new_and_not_compared_for_minutes() {
        let run = |lines: [&'static str; 2]| lines.repeat(200_000);
        let mut before = run(["a", "b"]);
        before.insert(0, "the first");
        let mut after = run(["b", "a"]);
        after.insert(0, "the first");
        after.push("b");

        let matched = matched(&before, &after);

        assert_eq!(matched[..2], [Some(0), None]);
    }
}
