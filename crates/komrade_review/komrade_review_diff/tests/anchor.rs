//! Where the code of an anchor is, when the file has changed since.

use std::collections::BTreeMap;

use komrade_review_diff::{
    Anchor, AnchorError, AnchorParts, AnchoredLines, AtBase, Clue, Columns, FilePatch, FileSides,
    LineRange, Patch, Placed, Sided, Span, Stood,
};

const FILE: &str = "\
use std::fmt;

fn read(feed: &Feed) {
    let data = feed.snapshot();
    send(data);
}

fn write() {
    todo!()
}
";

/// A change of `a.rs` that leaves every line of its text as it is.
fn untouched() -> FilePatch {
    file("diff --git a/a.rs b/a.rs\nold mode 100644\nnew mode 100755\n")
}

fn file(patch: &str) -> FilePatch {
    patch.parse::<Patch>().unwrap().files()[0].clone()
}

fn lines(start: u32, count: u32) -> Span {
    Span {
        lines: LineRange { start, count },
        columns: None,
    }
}

fn part(line: u32, first: u32, last: u32) -> Span {
    Span {
        columns: Some(Columns { first, last }),
        ..lines(line, 1)
    }
}

fn new_text(text: &str) -> FileSides<&str> {
    FileSides {
        old: None,
        new: Some(text),
    }
}

fn anchored(text: &str, span: Span) -> Anchor {
    Anchor::new(&untouched(), Sided::New(span), new_text(text)).unwrap()
}

fn refused(text: &str, span: Span) -> AnchorError {
    Anchor::new(&untouched(), Sided::New(span), new_text(text)).unwrap_err()
}

/// Where an anchor on `span` of `was` is in `now`.
fn placed(was: &str, span: Span, now: &str) -> Placed {
    anchored(was, span).placed_in(&Patch::default(), new_text(now))
}

fn at(span: Span) -> Placed {
    Placed::At(Sided::New(span))
}

/// Where a part of the line `was` is when that line is `now`, as the text that it is on.
fn part_of_line(was: &str, on: &str, now: &str) -> Option<String> {
    let first = was[..was.find(on).unwrap()].chars().count() + 1;
    let last = first + on.chars().count() - 1;
    let span = part(3, first as u32, last as u32);
    let whole = |line: &str| format!("one\ntwo\n{line}\nfour\nfive\nsix\n");
    match placed(&whole(was), span, &whole(now)) {
        Placed::At(Sided::New(Span { lines, columns })) => {
            assert_eq!(lines, LineRange { start: 3, count: 1 });
            let Columns { first, last } = columns.expect("a part");
            let chars = now.chars().skip(first as usize - 1);
            Some(chars.take((last - first + 1) as usize).collect())
        }
        Placed::At(other) => panic!("on the new side, and not {other:?}"),
        Placed::Outdated => None,
        Placed::Gone => panic!("something stands there"),
    }
}

#[test]
fn an_anchor_holds_its_lines_and_those_around_them() {
    let anchor = anchored(FILE, lines(4, 2));

    assert_eq!(anchor.place(), Sided::New(lines(4, 2)));
    let AnchorParts { path, at_base, on } = anchor.parts();
    assert_eq!((path.as_str(), at_base), ("a.rs", &AtBase::SamePath));
    let Sided::New(on) = on else {
        panic!("on the new side");
    };
    assert_eq!(
        on.text,
        ["    let data = feed.snapshot();", "    send(data);"]
    );
    assert_eq!(on.before, ["use std::fmt;", "", "fn read(feed: &Feed) {"]);
    assert_eq!(on.after, ["}", "", "fn write() {"]);
    assert_eq!(on.clues, [Clue::Once, Clue::Place, Clue::Apart].into());
    let once = Stood {
        before: 1,
        after: 1,
    };
    assert_eq!(on.stood, once);
}

#[test]
fn an_anchor_is_made_again_of_its_parts() {
    let texts = FileSides {
        old: Some(OLD),
        new: Some(NEW),
    };
    let both = Sided::Both {
        old: lines(2, 1),
        new: lines(2, 2),
    };
    let anchors = [
        anchored(FILE, lines(4, 2)),
        anchored(FILE, part(4, 9, 12)),
        anchored("one\n", lines(1, 1)),
        anchored("\n\n\n", lines(2, 1)),
        Anchor::new(&file(CHANGE), both, texts).unwrap(),
    ];

    for anchor in anchors {
        let again = Anchor::from_parts(anchor.parts().clone());
        assert_eq!(again, Ok(anchor));
    }
}

#[test]
fn parts_that_no_anchor_has_make_none() {
    let made = |change: fn(&mut AnchoredLines)| {
        let mut parts = anchored(FILE, part(4, 9, 12)).parts().clone();
        let Sided::New(on) = &mut parts.on else {
            panic!("on the new side");
        };
        change(on);
        Anchor::from_parts(parts).unwrap_err()
    };

    assert_eq!(made(|on| on.text.clear()), AnchorError::NoLines);
    let no_line = AnchorError::LineNotThere { line: 0 };
    assert_eq!(made(|on| on.first = 0), no_line);
    let no_column = AnchorError::ColumnNotThere { line: 4, column: 0 };
    assert_eq!(
        made(|on| on.columns = Some(Columns { first: 0, last: 1 })),
        no_column
    );
    let turned = AnchorError::EndsBeforeItStarts;
    assert_eq!(
        made(|on| on.columns = Some(Columns { first: 9, last: 8 })),
        turned
    );
    let others: [fn(&mut AnchoredLines); 4] = [
        |on| on.columns = Some(Columns { first: 1, last: 31 }),
        |on| on.first = 2,
        |on| on.after.push("more".to_owned()),
        |on| on.before[0] = "one\ntwo".to_owned(),
    ];
    for change in others {
        assert_eq!(made(change), AnchorError::NotAnAnchor);
    }
}

#[test]
fn an_anchor_has_a_greatest_size() {
    let too_large = AnchorError::TooLarge {
        most_lines: Anchor::MOST_LINES,
        most_bytes: Anchor::MOST_BYTES,
    };
    let most = u32::try_from(Anchor::MOST_LINES).unwrap();
    let file = "line\n".repeat(Anchor::MOST_LINES + 1);
    assert_eq!(
        anchored(&file, lines(1, most)).place(),
        Sided::New(lines(1, most))
    );
    assert_eq!(refused(&file, lines(1, most + 1)), too_large);

    // The long line stands next to the one that it is on.
    let file = format!("one\n{}\n", "x".repeat(Anchor::MOST_BYTES));
    assert_eq!(refused(&file, lines(1, 1)), too_large);
}

#[test]
fn a_place_that_is_not_in_the_file_has_no_anchor() {
    assert_eq!(refused(FILE, lines(1, 0)), AnchorError::NoLines);
    let not_there = |line| AnchorError::LineNotThere { line };
    assert_eq!(refused(FILE, lines(0, 1)), not_there(0));
    assert_eq!(refused(FILE, lines(9, 3)), not_there(11));
    assert_eq!(refused(FILE, lines(20, 1)), not_there(20));
    assert_eq!(refused("", lines(1, 1)), not_there(1));
    let no_column = |line, column| AnchorError::ColumnNotThere { line, column };
    assert_eq!(refused(FILE, part(1, 5, 14)), no_column(1, 14));
    assert_eq!(refused(FILE, part(1, 0, 3)), no_column(1, 0));
    assert_eq!(
        refused(FILE, part(1, 5, 3)),
        AnchorError::EndsBeforeItStarts
    );
}

#[test]
fn a_part_that_leaves_out_only_blanks_is_the_whole_line() {
    assert_eq!(
        anchored(FILE, part(5, 5, 15)).place(),
        Sided::New(lines(5, 1))
    );
    assert_eq!(
        anchored(FILE, part(5, 5, 14)).place(),
        Sided::New(part(5, 5, 14))
    );
}

#[test]
fn a_file_that_did_not_change_has_the_code_where_it_was() {
    assert_eq!(placed(FILE, lines(4, 2), FILE), at(lines(4, 2)));
    assert_eq!(placed(FILE, part(4, 9, 12), FILE), at(part(4, 9, 12)));
}

#[test]
fn lines_added_above_move_it_down() {
    let now = format!("// one\n// two\n{FILE}");

    assert_eq!(placed(FILE, lines(4, 2), &now), at(lines(6, 2)));
    assert_eq!(placed(FILE, part(4, 9, 12), &now), at(part(6, 9, 12)));
}

#[test]
fn a_text_that_stood_once_is_found_elsewhere() {
    let now = "fn other() {\n    let data = feed.snapshot();\n}\n";

    assert_eq!(placed(FILE, lines(4, 1), now), at(lines(2, 1)));
}

#[test]
fn a_line_that_changed_is_outdated_and_one_with_nothing_in_its_place_is_gone() {
    let changed = FILE.replace("feed.snapshot()", "feed.resync()");
    let gone = FILE.replace("    let data = feed.snapshot();\n", "");

    assert_eq!(placed(FILE, lines(4, 1), &changed), Placed::Outdated);
    assert_eq!(placed(FILE, lines(4, 2), &changed), Placed::Outdated);
    assert_eq!(placed(FILE, lines(4, 1), &gone), Placed::Gone);
    assert_eq!(placed(FILE, part(4, 9, 12), &gone), Placed::Gone);
}

#[test]
fn nothing_stands_in_an_empty_file_nor_in_one_that_is_not_there() {
    let anchor = anchored(FILE, part(4, 9, 12));

    assert_eq!(
        anchor.placed_in(&Patch::default(), new_text("")),
        Placed::Gone
    );
    assert_eq!(
        anchor.placed_in(&Patch::default(), FileSides::default()),
        Placed::Gone
    );
}

#[test]
fn a_file_that_the_change_made_may_have_another_name_when_it_is_not_there() {
    for made in [ADDED, COPIED] {
        let on = Sided::New(lines(4, 1));
        let anchor = Anchor::new(&file(made), on, new_text(FILE)).unwrap();

        assert_eq!(
            anchor.placed_in(&Patch::default(), FileSides::default()),
            Placed::Outdated
        );
        let gone = FILE.replace("    let data = feed.snapshot();\n", "");
        assert_eq!(
            anchor.placed_in(&Patch::default(), new_text(&gone)),
            Placed::Gone
        );
    }
}

#[test]
fn only_blank_lines_in_its_place_are_nothing() {
    let was = "a();\n\nb();\n\nc();\n";

    assert_eq!(placed(was, lines(3, 1), "a();\n\nc();\n"), Placed::Gone);
    assert_eq!(placed(was, lines(3, 1), "a();\nc();\n"), Placed::Gone);
    assert_eq!(
        placed(was, lines(3, 1), "a();\nx();\nc();\n"),
        Placed::Outdated
    );
}

#[test]
fn a_line_at_the_start_or_the_end_is_gone_when_the_file_starts_or_ends_there() {
    let was = "a\nb\nc\nd\ne\n";

    assert_eq!(placed(was, lines(1, 1), "b\nc\nd\ne\n"), Placed::Gone);
    assert_eq!(placed(was, lines(5, 1), "a\nb\nc\nd\n"), Placed::Gone);
    let other = placed(was, lines(1, 1), "x\nb\nc\nd\ne\n");
    assert_eq!(other, Placed::Outdated);
    let other = placed(was, lines(5, 1), "a\nb\nc\nd\nx\n");
    assert_eq!(other, Placed::Outdated);
}

#[test]
fn it_is_not_gone_because_its_neighbours_stand_together_elsewhere() {
    let was = "a\nb\nc\nsame\nd\ne\nf\na\nb\nc\nd\ne\nf\n";
    let now = was.replace("same", "other");

    assert_eq!(placed(was, lines(4, 1), &now), Placed::Outdated);
}

/// Two functions with the same end, and the same lines after it.
const TWINS: &str = "\
#[test]
fn a() {
    one();
    Ok(())
}

#[test]
fn b() {
    two();
    Ok(())
}

#[test]
fn c() {}
";

#[test]
fn it_never_goes_to_the_end_of_another_function() {
    let end = lines(4, 1);
    assert_eq!(placed(TWINS, end, TWINS), at(end));

    let changed = TWINS.replace("one();\n    Ok(())", "one();\n    Err(e)");
    assert_eq!(placed(TWINS, end, &changed), Placed::Outdated);
    let without_end = TWINS.replace("one();\n    Ok(())\n", "one();\n");
    assert_eq!(placed(TWINS, end, &without_end), Placed::Outdated);
    let without_a = TWINS.split_once("}\n\n").unwrap().1;
    // What stood around it went too, so nothing says where it was.
    assert_eq!(placed(TWINS, end, without_a), Placed::Outdated);
    let with_blank = TWINS.replacen("#[test]\nfn a", "mod x;\n\n#[test]\nfn a", 1);
    let without_a = with_blank.replace("#[test]\nfn a() {\n    one();\n    Ok(())\n}\n\n", "");
    assert_eq!(placed(&with_blank, lines(3, 6), &without_a), Placed::Gone);
}

#[test]
fn copies_that_were_not_told_apart_are_not_when_one_is_left() {
    let one = "a\nb\nc\nsame\nd\ne\nf\n";
    let was = one.repeat(2);

    assert_eq!(placed(&was, lines(4, 1), one), Placed::Outdated);
    let first_changed = was.replacen("same", "other", 1);
    assert_eq!(placed(&was, lines(4, 1), &first_changed), Placed::Outdated);
}

#[test]
fn a_part_does_not_go_to_a_line_that_stood_between_the_same_lines_before() {
    let was = "a\nb\nc\nx: send(a)\nd\ne\nf\na\nb\nc\nx: load(a)\nd\ne\nf\n";
    let now = "a\nb\nc\nx: load(a)\nd\ne\nf\n";

    assert_eq!(placed(was, part(4, 4, 7), now), Placed::Outdated);
}

#[test]
fn one_side_alone_does_not_decide_when_a_copy_is_missing() {
    let was = "p\nq\nsame\nx\nsame\nt\nu\nv\n";
    let now = "p\nq\nsame\nt\nu\nv\n";

    // The one that is left has the lines after it that the other one had.
    assert_eq!(placed(was, lines(5, 1), now), Placed::Outdated);
}

#[test]
fn no_line_after_it_is_not_the_same_line() {
    let was = "fn a() {\n    one();\n}\n\nfn b() {\n    two();\n}\n";
    let last = lines(7, 1);
    let now = was.replace("two();", "three();") + "\nfn c() {\n    four();\n}\n";

    assert_eq!(placed(was, last, was), at(last));
    assert_eq!(placed(was, last, &now), Placed::Outdated);
}

#[test]
fn an_old_place_far_past_the_end_is_refused_at_once() {
    let texts = FileSides {
        old: Some(OLD),
        new: Some(NEW),
    };
    let of = |start, count| Anchor::new(&file(CHANGE), Sided::Old(lines(start, count)), texts);

    let error = AnchorError::LineNotThere { line: 6 };
    assert_eq!(of(3, u32::MAX), Err(error));
    let far = AnchorError::LineNotThere { line: u32::MAX };
    assert_eq!(of(u32::MAX, u32::MAX), Err(far));
}

#[test]
fn a_file_with_the_line_ends_of_windows_has_the_same_lines() {
    let now = FILE.replace('\n', "\r\n");

    assert_eq!(placed(FILE, lines(4, 2), &now), at(lines(4, 2)));
}

#[test]
fn a_copy_needs_the_same_lines_before_it_and_after_it() {
    let was = "a\nb\nc\nsame\nd\ne\nf\ng\nh\ni\nsame\nj\nk\nl\n";
    let second = lines(11, 1);
    assert_eq!(placed(was, second, was), at(second));
    let moved = format!("x\nsame\ny\n{was}");
    assert_eq!(placed(was, second, &moved), at(lines(14, 1)));

    for other in [("i\nsame", "x\nsame"), ("same\nj", "same\nx")] {
        let now = was.replace(other.0, other.1);
        assert_eq!(placed(was, second, &now), Placed::Outdated);
    }
}

#[test]
fn a_new_copy_under_it_does_not_get_the_thread() {
    let was = "fn b() {\n    one();\n    Ok(())\n}\n\nfn c() {}\n";
    let changed = was.replace("one()", "two()");
    let now = changed.replace("fn c", "fn n() {\n    new();\n    Ok(())\n}\n\nfn c");

    assert_eq!(placed(was, lines(3, 1), &now), Placed::Outdated);
}

#[test]
fn code_that_ends_as_the_code_before_it_now_is_not_gone() {
    let was = "fn a() {\n    one();\n    Ok(())\n}\n\nfn b() {\n    two()\n}\n\nfn c() {}\n";
    let now = was.replace("two()", "two();\n    Ok(())");

    assert_eq!(placed(was, lines(6, 3), &now), Placed::Outdated);
}

#[test]
fn another_copy_that_got_the_same_lines_around_it_does_not_get_the_thread() {
    let was = "a\nb\nc\nsame\nd\ne\nf\n--\na\nb\nc\nsame\nd\ne\ng\n";
    let now = "a\nb\nc\nd\ne\nf\n--\na\nb\nc\nsame\nd\ne\nf\n";
    assert_eq!(placed(was, lines(4, 1), now), Placed::Outdated);

    // The file started next to it.
    let was = "same\na\nb\nc\n--\nsame\n";
    let now = "other\nx\nb\nc\n--\nsame\na\nb\nc\n";
    assert_eq!(placed(was, lines(1, 1), now), Placed::Outdated);
}

#[test]
fn a_line_that_moved_is_not_gone() {
    let was = "a\nb\nc\nsend\nd\ne\nf\ng\nsend\nh\n";
    let now = "a\nb\nc\nd\ne\nf\nsend\ng\nsend\nh\n";

    assert_eq!(placed(was, lines(4, 1), now), Placed::Outdated);
}

#[test]
fn a_line_that_moved_out_of_a_loop_is_not_gone() {
    let line = "    let n = xs.len();\n";
    let was = format!("for x in xs {{\n    a(x);\n    b(x);\n{line}    c(x, n);\n    d(x);\n}}\n");
    let without = was.replace(line, "");
    let now = format!("{}{without}", line.trim_start());

    assert_eq!(placed(&was, lines(4, 1), &now), Placed::Outdated);
    assert_eq!(placed(&was, lines(4, 1), &without), Placed::Gone);
}

#[test]
fn a_function_that_moved_into_an_impl_is_not_gone() {
    let was = "use a;\n\nfn b() {\n    one();\n\n    two();\n}\n\nimpl C {\n    fn d() {}\n}\n";
    let without = "use a;\n\nimpl C {\n    fn d() {}\n}\n";
    let now = "use a;\n\nimpl C {\n    fn d() {}\n\n    fn b() {\n        one();\n\n        two();\n    }\n}\n";

    assert_eq!(placed(was, lines(3, 5), now), Placed::Outdated);
    assert_eq!(placed(was, lines(3, 5), without), Placed::Gone);
}

#[test]
fn a_file_that_is_not_there_is_not_gone_when_the_change_made_another_one() {
    let anchor = anchored(FILE, lines(4, 1));
    let placed = |now: &str| anchor.placed_in(&now.parse().unwrap(), FileSides::default());

    assert_eq!(placed(DELETED), Placed::Gone);
    for made in [ADDED, COPIED] {
        assert_eq!(placed(&format!("{DELETED}{made}")), Placed::Outdated);
    }
}

/// What an edit makes of a file. Each line has the number that it had at first, and a new one has none.
#[derive(Debug, Clone, Copy)]
enum Edit {
    Insert(usize, &'static str),
    Delete(usize),
    Change(usize, &'static str),
    Move(usize, usize),
    /// Gives a line another indentation.
    Indent(usize),
}

type Line = (Option<u32>, &'static str);

fn edits(length: usize, texts: &[&'static str]) -> Vec<Edit> {
    let each = |edit: fn(usize, &'static str) -> Edit, places| {
        let all = (0..places).flat_map(move |at| texts.iter().map(move |text| edit(at, text)));
        all.collect::<Vec<_>>()
    };
    let mut edits = each(Edit::Insert, length + 1);
    edits.extend(each(Edit::Change, length));
    edits.extend((0..length).map(Edit::Delete));
    edits.extend((0..length).map(Edit::Indent));
    edits.extend((0..length).flat_map(|from| (0..length).map(move |to| Edit::Move(from, to))));
    edits
}

fn edited(file: &[Line], edit: Edit) -> Vec<Line> {
    let mut file = file.to_vec();
    match edit {
        Edit::Insert(at, text) => file.insert(at, (None, text)),
        Edit::Delete(at) => drop(file.remove(at)),
        Edit::Change(at, text) => file[at].1 = text,
        Edit::Move(from, to) => {
            let line = file.remove(from);
            file.insert(to, line);
        }
        Edit::Indent(at) => {
            file[at].1 = match file[at].1 {
                "a" => "  a",
                "b" => "  b",
                "x" => "  x",
                "y" => "  y",
                "}" => "  }",
                other => other.trim_start(),
            }
        }
    }
    file
}

/// Each file that edits lead to, by its texts, with the lines that it may have: several edits can lead to the same one,
/// and nobody can tell from it which they were.
type Ways = BTreeMap<Vec<&'static str>, Vec<Vec<Line>>>;

fn add_way(ways: &mut Ways, lines: Vec<Line>) {
    let texts = lines.iter().map(|line| line.1).collect();
    ways.entry(texts).or_default().push(lines);
}

/// Places a thread on each line of `was` in each file, and holds that it is on that line in one of the ways to there,
/// or gone in one of them. `is_gone` says that of a line with the text that it had and the one that it has.
fn hold(was: &[Line], ways: &Ways, is_gone: fn(&str, &str) -> bool) {
    let text: String = was.iter().map(|line| format!("{}\n", line.1)).collect();
    for (line, (id, marked)) in (1..).zip(was) {
        let anchor = anchored(&text, lines(line, 1));
        let is_only = was.iter().filter(|line| line.1 == *marked).count() == 1;
        for (now, ways) in ways {
            let mut ways = ways.iter();
            let is_right = match anchor.placed_in(&Patch::default(), new_text(&now.join("\n"))) {
                Placed::At(Sided::New(span)) => {
                    let at = span.lines.start as usize - 1;
                    // A text that stood once and does so again is the same one, wherever it is.
                    is_only && now[at] == *marked || ways.any(|way| way[at].0 == *id)
                }
                Placed::At(other) => panic!("on the new side, and not {other:?}"),
                Placed::Gone => ways.any(|way| {
                    let own = way.iter().find(|line| line.0 == *id);
                    own.is_none_or(|line| is_gone(marked, line.1))
                }),
                Placed::Outdated => true,
            };
            assert!(is_right, "line {line} of {text:?} in {now:?}");
        }
    }
}

#[test]
fn no_two_edits_send_it_to_another_line_or_say_that_it_is_gone_while_it_is_there() {
    let texts = ["a", "b", "}", ""];
    let files: [&[&'static str]; 4] = [
        &["a", "b", "}", "", "a", "b", "}"],
        &["x", "a", "}", "", "y", "a", "}"],
        &["a", "a", "a", "b", "a", "a"],
        &["x", "b", "}", "a", "", "}", "b"],
    ];
    for file in files {
        let was: Vec<Line> = (1..).map(Some).zip(file.iter().copied()).collect();
        let mut ways = Ways::new();
        for edit in edits(was.len(), &texts) {
            add_way(&mut ways, edited(&was, edit));
        }
        // A line that is another one now is still there.
        hold(&was, &ways, |_, now| now.is_empty());
        for once in ways.clone().into_values().flatten() {
            for edit in edits(once.len(), &texts) {
                add_way(&mut ways, edited(&once, edit));
            }
        }
        // That one may have moved or gone as well, so what is left has its place closed.
        hold(&was, &ways, |was, now| {
            now.is_empty() || now.trim() != was.trim()
        });
    }
}

#[test]
fn it_never_jumps_to_another_copy() {
    let was = "a\nb\nc\nsame\nd\ne\nf\ng\nh\ni\nsame\nj\nk\nl\n";
    let one_left = was.replace("i\nsame\n", "i\n");
    // Which of them is left cannot be told.
    assert_eq!(placed(was, lines(11, 1), &one_left), Placed::Outdated);

    // It stood once, and a copy of it has the lines after it now.
    let once = "a\nb\nc\nsame\nd\ne\nf\n";
    let torn = "a\nb\nc\nsame\nx\ny\nz\nsame\nd\ne\nf\n";
    assert_eq!(placed(once, lines(4, 1), torn), Placed::Outdated);
}

#[test]
fn a_copy_with_the_same_lines_on_both_sides_goes_before_one_that_has_them_on_one() {
    let was = "a\nb\nc\nsame\nd\ne\nf\na\nb\nc\nsame\nx\ny\nz\nq\nsame\nd\ne\nf\n";

    assert_eq!(placed(was, lines(4, 1), was), at(lines(4, 1)));
}

#[test]
fn copies_with_the_same_lines_around_them_are_not_told_apart() {
    let was = "a\nb\nc\nsame\nd\ne\nf\na\nb\nc\nsame\nd\ne\nf\n";

    assert_eq!(placed(was, lines(4, 1), was), Placed::Outdated);
}

#[test]
fn a_part_goes_along_to_what_stands_in_its_place() {
    let on = |now| part_of_line("let data = feed();", "data", now);

    assert_eq!(on("let resync = feed();").as_deref(), Some("resync"));
    assert_eq!(on("let (data, end) = feed();").as_deref(), Some("data"));
    assert_eq!(on("let data_data = feed();").as_deref(), Some("data_data"));
    let whole = |line: &str| format!("one\n{line}\ntwo\n");
    for nothing in ["let  = feed();", "let = feed();"] {
        let was = whole("let data = feed();");
        assert_eq!(placed(&was, part(2, 5, 8), &whole(nothing)), Placed::Gone);
    }
}

#[test]
fn a_part_is_the_same_one_of_its_line_counted_from_the_left() {
    let was = "send(data, data);";
    let whole = |line: &str| format!("one\n{line}\ntwo\n");
    let now = placed(&whole(was), part(2, 12, 15), &whole("repost(data, data)?;"));
    assert_eq!(now, at(part(2, 14, 17)));
    let one_left = placed(&whole(was), part(2, 12, 15), &whole("repost(data)?;"));
    assert_eq!(one_left, at(part(2, 8, 11)));
    let more = placed(
        &whole(was),
        part(2, 12, 15),
        &whole("to(data, data, data)?;"),
    );
    assert_eq!(more, Placed::Outdated);
}

#[test]
fn a_part_goes_to_no_other_word_when_the_whole_line_is_another() {
    assert_eq!(part_of_line("let data = feed();", "data", "return;"), None);
}

#[test]
fn blanks_and_punctuation_around_a_part_do_not_say_where_it_is() {
    let on = |now| part_of_line("    todo!();", "todo!()", now);

    assert_eq!(on("    return Err(e);"), None);
    assert_eq!(on("    dbg!(todo!());").as_deref(), Some("todo!()"));
}

#[test]
fn a_part_that_was_a_word_is_found_as_a_word() {
    let on = |now| part_of_line("get(id);", "id", now);

    assert_eq!(on("get(uuid);").as_deref(), Some("uuid"));
    assert_eq!(on("get(uuid, id);").as_deref(), Some("id"));
    assert_eq!(on("fetch(uuid, id)?;").as_deref(), Some("id"));
    assert_eq!(on("fetch(uuid)?;"), None);
    // A part of a word may stand in another one.
    let on = |now| part_of_line("get(uuid);", "id", now);
    assert_eq!(on("fetch(width)?;").as_deref(), Some("id"));
}

#[test]
fn a_part_needs_the_same_lines_around_its_line() {
    let now = FILE
        .replace("let data =", "let resync =")
        .replace("send(data)", "send(resync)");

    assert_eq!(placed(FILE, part(4, 9, 12), &now), Placed::Outdated);
}

#[test]
fn a_column_is_a_code_point() {
    let on = |now| part_of_line("\tlet größe = \"é\";", "größe", now);

    assert_eq!(on("\tlet übung = \"é\";").as_deref(), Some("übung"));
    let anchor = anchored("\tä = b;\n", part(1, 6, 6));
    assert_eq!(anchor.place(), Sided::New(part(1, 6, 6)));
}

#[test]
fn a_part_of_several_lines_is_placed_as_lines_are() {
    let span = Span {
        columns: Some(Columns { first: 9, last: 8 }),
        ..lines(4, 2)
    };
    let moved = Span {
        lines: LineRange { start: 5, count: 2 },
        ..span
    };

    assert_eq!(placed(FILE, span, &format!("//\n{FILE}")), at(moved));
    let changed = FILE.replace("let data", "let resync");
    assert_eq!(placed(FILE, span, &changed), Placed::Outdated);
}

const OLD: &str = "a\nb\nc\nd\ne\n";
const NEW: &str = "a\nx\nB\nc\nd\ny\ne\n";
/// From [`OLD`] to [`NEW`].
const CHANGE: &str = "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -1,5 +1,7 @@
 a
-b
+x
+B
 c
 d
+y
 e
";

fn on_old(span: Span) -> Anchor {
    let texts = FileSides {
        old: Some(OLD),
        new: Some(NEW),
    };
    Anchor::new(&file(CHANGE), Sided::Old(span), texts).unwrap()
}

#[test]
fn an_old_line_that_did_not_change_is_named_by_its_new_one() {
    assert_eq!(on_old(lines(3, 2)).place(), Sided::New(lines(4, 2)));

    assert_eq!(on_old(lines(2, 1)).place(), Sided::Old(lines(2, 1)));
    // One of them was taken out, or a line was put between them.
    assert_eq!(on_old(lines(2, 2)).place(), Sided::Old(lines(2, 2)));
    assert_eq!(on_old(lines(4, 2)).place(), Sided::Old(lines(4, 2)));
}

#[test]
fn an_old_line_is_placed_in_the_file_at_the_base() {
    let anchor = on_old(lines(2, 1));
    let rebased = FileSides {
        old: Some("one more\na\nb\nc\nd\ne\n"),
        new: Some("b\n"),
    };

    let there = Placed::At(Sided::Old(lines(3, 1)));
    assert_eq!(anchor.placed_in(&Patch::default(), rebased), there);
    let gone = FileSides {
        old: Some("a\nc\nd\ne\n"),
        new: Some("b\n"),
    };
    assert_eq!(anchor.placed_in(&Patch::default(), gone), Placed::Gone);
}

#[test]
fn the_new_lines_decide_for_an_anchor_on_both_sides() {
    let sides = |old, new| FileSides {
        old: Some(old),
        new: Some(new),
    };
    let both = Sided::Both {
        old: lines(2, 1),
        new: lines(2, 2),
    };
    let anchor = Anchor::new(&file(CHANGE), both, sides(OLD, NEW)).unwrap();

    assert_eq!(
        anchor.placed_in(&Patch::default(), sides(OLD, NEW)),
        Placed::At(both)
    );
    let old_gone = anchor.placed_in(&Patch::default(), sides("a\nc\n", NEW));
    assert_eq!(old_gone, Placed::At(Sided::New(lines(2, 2))));
    let new_gone = anchor.placed_in(&Patch::default(), sides(OLD, "a\nc\n"));
    assert_eq!(new_gone, Placed::Outdated);
    let only_new_gone = anchor.placed_in(&Patch::default(), sides(OLD, "a\nc\nd\ny\ne\n"));
    assert_eq!(only_new_gone, Placed::Gone);
}

fn paths(of: &str, now: &str) -> (Option<String>, Option<String>) {
    let anchor = Anchor::new(&file(of), Sided::New(lines(1, 1)), new_text("a\n")).unwrap();
    let patch: Patch = now.parse().unwrap();
    let FileSides { old, new } = anchor.paths_in(&patch);
    (old.map(str::to_owned), new.map(str::to_owned))
}

fn both(old: &str, new: &str) -> (Option<String>, Option<String>) {
    (Some(old.to_owned()), Some(new.to_owned()))
}

const MODIFIED: &str = "diff --git a/a.rs b/a.rs\nold mode 100644\nnew mode 100755\n";
const TO_B: &str = "diff --git a/a.rs b/b.rs\nrename from a.rs\nrename to b.rs\n";
const TO_C: &str = "diff --git a/a.rs b/c.rs\nrename from a.rs\nrename to c.rs\n";
const COPIED: &str = "diff --git a/a.rs b/c.rs\ncopy from a.rs\ncopy to c.rs\n";
const DELETED: &str = "diff --git a/a.rs b/a.rs\ndeleted file mode 100644\n";
const ADDED: &str = "diff --git a/n.rs b/n.rs\nnew file mode 100644\n";

#[test]
fn an_anchor_follows_its_file_to_another_name() {
    assert_eq!(paths(MODIFIED, MODIFIED), both("a.rs", "a.rs"));
    assert_eq!(paths(MODIFIED, TO_B), both("a.rs", "b.rs"));
    assert_eq!(paths(TO_B, TO_B), both("a.rs", "b.rs"));
    assert_eq!(paths(TO_B, TO_C), both("a.rs", "c.rs"));
    assert_eq!(paths(TO_B, MODIFIED), both("a.rs", "a.rs"));
    // Git does not call it a rename any more.
    let two = "diff --git a/b.rs b/b.rs\nnew file mode 100644\n";
    assert_eq!(
        paths(TO_B, &format!("{DELETED}{two}")),
        both("a.rs", "b.rs")
    );
}

#[test]
fn a_copy_is_not_the_file_under_another_name() {
    assert_eq!(paths(MODIFIED, COPIED), both("a.rs", "a.rs"));
    assert_eq!(paths(COPIED, COPIED), both("a.rs", "c.rs"));
}

#[test]
fn a_file_that_is_on_one_side_has_one_path() {
    assert_eq!(paths(MODIFIED, DELETED), (Some("a.rs".to_owned()), None));
    assert_eq!(paths(ADDED, ADDED), (None, Some("n.rs".to_owned())));
}

#[test]
fn a_file_that_the_change_left_is_read_where_the_base_has_it() {
    assert_eq!(paths(MODIFIED, ADDED), both("a.rs", "a.rs"));
    assert_eq!(paths(TO_B, ADDED), both("a.rs", "a.rs"));
}
