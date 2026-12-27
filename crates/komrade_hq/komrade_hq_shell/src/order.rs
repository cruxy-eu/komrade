//! The order of names and paths, which is one wherever the window lists them.

use std::cmp::Ordering;

/// The order of two paths: folder by folder, a folder before what is in it.
pub fn by_path<'a>(
    one: impl IntoIterator<Item = &'a str>,
    other: impl IntoIterator<Item = &'a str>,
) -> Ordering {
    let (mut one, mut other) = (one.into_iter(), other.into_iter());
    loop {
        let order = match (one.next(), other.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (Some(one), Some(other)) => by_number(one, other),
        };
        if order.is_ne() {
            return order;
        }
    }
}

/// The order of two names in which a row of digits counts as the number it is: `0.9` comes before `0.19`.
pub fn by_number(one: &str, other: &str) -> Ordering {
    let (mut left, mut right) = (one, other);
    loop {
        let (Some(first), Some(second)) = (left.chars().next(), right.chars().next()) else {
            // Names that differ only in zeros before a number are two names all the same.
            return left.len().cmp(&right.len()).then_with(|| one.cmp(other));
        };
        let order = if first.is_ascii_digit() && second.is_ascii_digit() {
            let (number, rest) = number_first(left);
            let (its_number, its_rest) = number_first(right);
            (left, right) = (rest, its_rest);
            // The longer number is the larger one, however many digits it has.
            let by_length = number.len().cmp(&its_number.len());
            by_length.then_with(|| number.cmp(its_number))
        } else {
            left = &left[first.len_utf8()..];
            right = &right[second.len_utf8()..];
            first.cmp(&second)
        };
        if order.is_ne() {
            return order;
        }
    }
}

/// The number that `text` starts with, without the zeros before it, and what comes after.
fn number_first(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (number, rest) = text.split_at(end);
    (number.trim_start_matches('0'), rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_ordered_by_the_numbers_in_them() {
        let mut names = ["0.20", "0.9", "0.19-rc", "main", "0.19", "0.09", "10", "9"];
        names.sort_by(|one, other| by_number(one, other));

        assert_eq!(
            names,
            ["0.09", "0.9", "0.19", "0.19-rc", "0.20", "9", "10", "main"]
        );
    }

    #[test]
    fn a_folder_comes_before_what_is_in_it_and_before_the_next_one() {
        let names = |path: &'static str| path.split('/').filter(|name| !name.is_empty());
        let mut paths = ["0.20/fixes", "1", "0.20", "", "0.19"];
        paths.sort_by(|one, other| by_path(names(one), names(other)));

        assert_eq!(paths, ["", "0.19", "0.20", "0.20/fixes", "1"]);
    }
}
