//! Whether a changed line of a file stands where an earlier diff had it.
//!
//! A line that the change adds stands between two lines of the base that it leaves alone. When the base of both diffs is
//! the same, their numbers say which these are. When it is another one, the lines that the hunks show around it do, as long
//! as none of them is another one on either side: one equal line stands in many places.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::matched::matched;
use crate::patch::{FilePatch, HUNK, LineKind, LineRange, has_lost_bytes};
use crate::since::NewLines;

/// The lines of one file in a diff, as the patch writes them: with their line ends, which a change can be about too.
pub(crate) struct Written<'a> {
    /// The names git gives to what the base has and to what the change made of it, when the patch says them.
    blobs: Option<Blobs<'a>>,
    /// What the hunks show of the base: the lines around a change, and the ones that it removes.
    base: Vec<BaseLine<'a>>,
    added: Vec<AddedLine<'a>>,
}

#[derive(Clone, Copy)]
struct Blobs<'a> {
    base: &'a str,
    head: &'a str,
}

impl<'a> Blobs<'a> {
    /// Those of the file of `patch`.
    fn of(patch: &'a str) -> Option<Self> {
        let mut header = patch.lines().take_while(|line| !line.starts_with(HUNK));
        let (base, head) = header.find_map(|line| line.strip_prefix("index ")?.split_once(".."))?;
        // The mode comes after them when it stays.
        let head = head.split(' ').next()?;
        Some(Self { base, head })
    }
}

struct BaseLine<'a> {
    /// The number it has in the file before the change.
    number: u32,
    text: &'a str,
    /// Whether the change removes it or leaves it alone.
    kind: LineKind,
    hunk: usize,
}

struct AddedLine<'a> {
    /// The number it has in the file after the change.
    number: u32,
    text: &'a str,
    /// The number of the line of the base that comes after it.
    before: u32,
    /// How many lines of [`Written::base`] come before it.
    at: usize,
    hunk: usize,
}

/// What two diffs of a file have at the same place.
struct Places {
    /// For each added line of either diff, the stretch of the file that it is in: from one line that both leave alone to
    /// the next. `None` when nothing says which one.
    then: Vec<Option<usize>>,
    now: Vec<Option<usize>>,
    /// For each line of the base that the later diff shows, whether the earlier one removes it too.
    removed: Vec<bool>,
}

impl<'a> Written<'a> {
    /// The lines of `file`, whose patch is `patch`.
    pub(crate) fn read(file: &FilePatch, patch: &'a str) -> Self {
        let mut written = Self {
            blobs: Blobs::of(patch),
            base: Vec::new(),
            added: Vec::new(),
        };
        let mut texts = texts(patch).into_iter();
        for (hunk, lines) in file.hunks().iter().enumerate() {
            for ((line, old, new), text) in lines.numbered().zip(&mut texts) {
                match line.kind {
                    LineKind::Added => written.added.push(AddedLine {
                        number: new,
                        text,
                        before: old,
                        at: written.base.len(),
                        hunk,
                    }),
                    kind @ (LineKind::Context | LineKind::Removed) => {
                        written.base.push(BaseLine {
                            number: old,
                            text,
                            kind,
                            hunk,
                        });
                    }
                }
            }
        }
        written
    }

    /// Every line that the change adds or removes.
    pub(crate) fn all(&self) -> NewLines {
        NewLines {
            added: runs(self.added.iter().map(|line| line.number)),
            removed: runs(self.removed().map(|line| line.number)),
        }
    }

    /// The lines that the change adds or removes, and did not when it was `then`.
    pub(crate) fn new_since(&self, then: &Self) -> NewLines {
        let (same_base, same_head) = match (self.blobs, then.blobs) {
            (Some(now), Some(then)) => (now.base == then.base, now.head == then.head),
            _ => (false, false),
        };
        // Two texts that lost their bytes look alike, and only the same file has the same ones.
        let is_told = |text: &str, same_file: bool| same_file || !has_lost_bytes(text);
        let places = match same_base {
            true => self.by_number(then),
            false => self.by_what_is_around(then),
        };
        let mut stretches: BTreeMap<usize, (Vec<&str>, Vec<&AddedLine<'_>>)> = BTreeMap::new();
        for (line, place) in then.added.iter().zip(places.then) {
            if let Some(place) = place
                && is_told(line.text, same_head)
            {
                stretches.entry(place).or_default().0.push(line.text);
            }
        }
        let mut added = Vec::new();
        for (line, place) in self.added.iter().zip(places.now) {
            match place {
                Some(place) => stretches.entry(place).or_default().1.push(line),
                None => added.push(line.number),
            }
        }
        for (before, after) in stretches.into_values() {
            let texts: Vec<&str> = after.iter().map(|line| line.text).collect();
            let new = after.iter().zip(matched(&before, &texts));
            added.extend(new.filter_map(|(line, was)| was.is_none().then_some(line.number)));
        }
        added.sort_unstable();
        let shown = self.base.iter().zip(places.removed);
        let removed = shown.filter(|(line, was)| {
            let was = *was && is_told(line.text, same_base);
            line.kind == LineKind::Removed && !was
        });
        NewLines {
            added: runs(added.into_iter()),
            removed: runs(removed.map(|(line, _)| line.number)),
        }
    }

    fn removed(&self) -> impl Iterator<Item = &BaseLine<'a>> {
        let shown = self.base.iter();
        shown.filter(|line| line.kind == LineKind::Removed)
    }

    /// Both diffs have the same base, so a number names the same line of it in each.
    fn by_number(&self, then: &Self) -> Places {
        let before: BTreeSet<u32> = then.removed().map(|line| line.number).collect();
        let mut either = before.clone();
        either.extend(self.removed().map(|line| line.number));
        // The first of the lines next to each other that are removed, for each of them: a stretch reaches over them all.
        let mut first: BTreeMap<u32, u32> = BTreeMap::new();
        for number in either {
            let above = number.checked_sub(1).and_then(|above| first.get(&above));
            first.insert(number, above.copied().unwrap_or(number));
        }
        let stretch = |line: &AddedLine<'_>| {
            let above = line.before.checked_sub(1).and_then(|it| first.get(&it));
            usize::try_from(*above.unwrap_or(&line.before)).ok()
        };
        Places {
            then: then.added.iter().map(stretch).collect(),
            now: self.added.iter().map(stretch).collect(),
            removed: self
                .base
                .iter()
                .map(|line| before.contains(&line.number))
                .collect(),
        }
    }

    /// The base is another one, so only its lines that both diffs show say where something is.
    fn by_what_is_around(&self, then: &Self) -> Places {
        let texts = |it: &Self| it.base.iter().map(|line| line.text).collect::<Vec<_>>();
        let matched = matched(&texts(then), &texts(self));
        let mut now = Around::new(self);
        let mut before = Around::new(then);
        for (at, was) in matched.iter().enumerate() {
            let Some(was) = *was else { continue };
            let shown = match (self.base[at].kind, then.base[was].kind) {
                (LineKind::Context, LineKind::Context) => Shown::LeftAlone,
                _ => Shown::Changed,
            };
            now.shown[at] = shown;
            before.shown[was] = shown;
        }
        let ((added, known), (added_before, known_before)) = (now.places(), before.places());
        let removed = matched.iter().enumerate().map(|(at, was)| {
            let was = was.filter(|was| then.base[*was].kind == LineKind::Removed);
            was.is_some_and(|was| known[at] && known_before[was])
        });
        Places {
            removed: removed.collect(),
            then: added_before,
            now: added,
        }
    }
}

/// How two diffs show one line of the base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// Only one of them does: the base has another line there now, or the hunks reach less far.
    InOne,
    /// Both do, and one of them removes it at least.
    Changed,
    /// Both do, and neither changes it.
    LeftAlone,
}

/// What the lines on one side of a place say of where it is, up to the first one with a word in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// The other diff has the same ones there.
    TheSame,
    /// It has too, but they are braces and empty lines alone, up to the end of the hunk.
    WithoutWords,
    /// It has other ones, or shows none.
    Another,
}

/// The lines of the base in one diff, each with how the two diffs show it.
struct Around<'w, 'a> {
    written: &'w Written<'a>,
    shown: Vec<Shown>,
}

impl<'w, 'a> Around<'w, 'a> {
    fn new(written: &'w Written<'a>) -> Self {
        Self {
            written,
            shown: vec![Shown::InOne; written.base.len()],
        }
    }

    /// Which place each line has: the one of the added lines, and whether the one of each line of the base is known.
    fn places(&self) -> (Vec<Option<usize>>, Vec<bool>) {
        let base = &self.written.base;
        let (mut from_above, mut from_below) = (Vec::new(), VecDeque::new());
        for at in 0..base.len() {
            let next = from_above
                .last()
                .filter(|_| base[at - 1].hunk == base[at].hunk);
            from_above.push(self.says(at, next.copied()));
        }
        for at in (0..base.len()).rev() {
            let next = from_below
                .front()
                .filter(|_| base[at + 1].hunk == base[at].hunk);
            from_below.push_front(self.says(at, next.copied()));
        }
        let mut left_alone = vec![0];
        for shown in &self.shown {
            let count = left_alone.last().copied().unwrap_or_default();
            left_alone.push(count + usize::from(*shown == Shown::LeftAlone));
        }
        // What the line at `above` and the one at `below` say of the place between them, both of the same hunk.
        let is_known = |above: Option<usize>, below: usize, hunk: usize| {
            let in_hunk = |at: &usize| base.get(*at).is_some_and(|line| line.hunk == hunk);
            let above = above.filter(in_hunk).map(|at| from_above[at]);
            let below = Some(below).filter(in_hunk).map(|at| from_below[at]);
            match (above, below) {
                (Some(Side::Another), _) | (_, Some(Side::Another)) | (None, None) => false,
                (Some(Side::TheSame | Side::WithoutWords), _)
                | (_, Some(Side::TheSame | Side::WithoutWords)) => true,
            }
        };
        let added = self.written.added.iter().map(|line| {
            is_known(line.at.checked_sub(1), line.at, line.hunk).then_some(left_alone[line.at])
        });
        let of_base = base.iter().enumerate();
        let of_base = of_base.map(|(at, line)| is_known(at.checked_sub(1), at + 1, line.hunk));
        (added.collect(), of_base.collect())
    }

    /// What the line at `at` says to whatever stands next to it, when the one beyond it says `next`.
    fn says(&self, at: usize, next: Option<Side>) -> Side {
        match self.shown[at] {
            Shown::InOne => Side::Another,
            Shown::Changed | Shown::LeftAlone if has_a_word(self.written.base[at].text) => {
                Side::TheSame
            }
            Shown::Changed | Shown::LeftAlone => next.unwrap_or(Side::WithoutWords),
        }
    }
}

/// Whether a line says anything of where it is. A brace and an empty line are everywhere.
fn has_a_word(text: &str) -> bool {
    let line = text.lines().next().unwrap_or_default();
    line.chars().any(char::is_alphanumeric)
}

/// The text of each line in the hunks of `patch`, with its line end, and with what git writes below one that has none.
fn texts(patch: &str) -> Vec<&str> {
    let mut places = Vec::new();
    let mut end = 0;
    let mut in_hunks = false;
    for line in patch.split_inclusive('\n') {
        let start = end;
        end += line.len();
        if line.starts_with(HUNK) {
            in_hunks = true;
        } else if line.starts_with('\\') {
            if let Some((_, last)) = places.last_mut() {
                *last = end;
            }
        } else if in_hunks {
            // An empty line around a change may have lost the blank before it.
            places.push((start + usize::from(line.starts_with([' ', '+', '-'])), end));
        }
    }
    places
        .into_iter()
        .map(|(from, to)| &patch[from..to])
        .collect()
}

/// `numbers`, which rise, as runs.
fn runs(numbers: impl Iterator<Item = u32>) -> Vec<LineRange> {
    let mut runs: Vec<LineRange> = Vec::new();
    for number in numbers {
        match runs.last_mut() {
            Some(run) if run.start + run.count == number => run.count += 1,
            _ => runs.push(LineRange {
                start: number,
                count: 1,
            }),
        }
    }
    runs
}
