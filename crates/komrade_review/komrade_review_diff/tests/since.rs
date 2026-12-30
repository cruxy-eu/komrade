//! What is new in a diff since an earlier one of the same change, from the patches that git writes.

use komrade_review_diff::{FileSince, LineRange, NewLines, NewSince};

/// The patch of `path` with `hunks`, a file that the base has too, always the same.
fn modified(path: &str, hunks: &str) -> String {
    modified_on("1a2b3c4", path, hunks)
}

/// The same, on the base whose file has the name `base` in git.
fn modified_on(base: &str, path: &str, hunks: &str) -> String {
    format!(
        "diff --git a/{path} b/{path}\nindex {base}..5d6e7f8 100644\n--- a/{path}\n+++ b/{path}\n{hunks}"
    )
}

/// How a file stands that had the hunks `seen` and has the hunks `now`, first on the same base and then on a newer one.
fn on_both_bases(seen: &str, now: &str) -> [FileSince; 2] {
    let seen = modified("a.rs", seen);
    ["1a2b3c4", "7c8d9e0"].map(|base| one_file(&seen, &modified_on(base, "a.rs", now)))
}

/// The patch of `path`, a file that the change makes with `lines`.
fn made(path: &str, lines: &[&str]) -> String {
    let count = lines.len();
    let lines: String = lines.iter().map(|line| format!("+{line}\n")).collect();
    format!(
        "diff --git a/{path} b/{path}\nnew file mode 100644\nindex 0000000..5d6e7f8\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{count} @@\n{lines}"
    )
}

fn new(added: &[(u32, u32)], removed: &[(u32, u32)]) -> FileSince {
    let ranges = |ranges: &[(u32, u32)]| {
        let ranges = ranges.iter();
        ranges
            .map(|(start, count)| LineRange {
                start: *start,
                count: *count,
            })
            .collect()
    };
    FileSince::New(NewLines {
        added: ranges(added),
        removed: ranges(removed),
    })
}

/// How the one file of `now` stands, which `seen` had too.
fn one_file(seen: &str, now: &str) -> FileSince {
    let since = NewSince::read(seen, now).unwrap();
    assert_eq!(since.left, Vec::<String>::new());
    let [file] = since.files.as_slice() else {
        panic!("one file, and not {since:?}")
    };
    file.clone()
}

const SEEN: &str = "\
@@ -4,3 +4,4 @@ fn greeting() -> String {
     let name = \"world\";
-    format!(\"hello {name}\")
+    let greeting = \"good morning\";
+    format!(\"{greeting} {name}\")
 }
";

#[test]
fn the_same_diff_has_nothing_new() {
    let seen = modified("greeting.rs", SEEN) + &made("new.rs", &["one", "two"]);

    let since = NewSince::read(&seen, &seen).unwrap();

    assert_eq!(since.files, [FileSince::Same, FileSince::Same]);
    assert!(since.left.is_empty());
}

#[test]
fn a_newer_base_makes_nothing_new() {
    let hunk = |header: &str, first: &str| {
        format!(
            "{header}\n {first}\n     let name = \"world\";\n-    format!(\"hello {{name}}\")\n+    let greeting = \"good morning\";\n+    format!(\"{{greeting}} {{name}}\")\n }}\n \n fn main() {{\n"
        )
    };
    let seen = hunk("@@ -4,6 +4,7 @@ use std::fmt;", "fn greeting() -> String {");
    // The base has twenty lines more before it, and changed the line above the one next to it.
    let now = hunk(
        "@@ -24,6 +24,7 @@ use std::io;",
        "fn greeting(who: Who) -> String {",
    );

    let now = modified_on("7c8d9e0", "greeting.rs", &now);
    assert_eq!(
        one_file(&modified("greeting.rs", &seen), &now),
        FileSince::Same
    );
}

#[test]
fn what_an_agent_changed_since_is_new_by_the_numbers_of_its_lines() {
    let now = "\
@@ -4,4 +4,6 @@ fn greeting() -> String {
     let name = \"world\";
-    format!(\"hello {name}\")
-    // The end.
+    let greeting = \"good evening\";
+    format!(\"{greeting} {name}\")
+    // Done.
+    // Really.
 }
";

    let stands = one_file(
        &modified("greeting.rs", SEEN),
        &modified("greeting.rs", now),
    );

    assert_eq!(stands, new(&[(5, 1), (7, 2)], &[(6, 1)]));
}

#[test]
fn a_line_that_the_change_does_not_touch_any_more_leaves_nothing_new() {
    let now = "\
@@ -5,2 +5,2 @@ fn greeting() -> String {
-    format!(\"hello {name}\")
+    format!(\"{greeting} {name}\")
 }
";

    let stands = one_file(
        &modified("greeting.rs", SEEN),
        &modified("greeting.rs", now),
    );

    assert_eq!(stands, FileSince::Same);
}

#[test]
fn a_line_that_moved_past_one_that_stayed_is_new() {
    let seen = "@@ -1,4 +1,5 @@\n open();\n+check();\n delete();\n close();\n done();\n";
    let moved = "@@ -1,4 +1,5 @@\n open();\n delete();\n+check();\n close();\n done();\n";
    assert_eq!(
        on_both_bases(seen, moved),
        [new(&[(3, 1)], &[]), new(&[(3, 1)], &[])]
    );
    assert_eq!(
        on_both_bases(seen, seen),
        [FileSince::Same, FileSince::Same]
    );

    // The base has the line twice, and the change removes the other one now.
    let seen = "@@ -1,4 +1,3 @@\n one();\n-release();\n two();\n release();\n";
    let other = "@@ -1,4 +1,3 @@\n one();\n release();\n two();\n-release();\n";
    assert_eq!(
        on_both_bases(seen, other),
        [new(&[], &[(4, 1)]), new(&[], &[(4, 1)])]
    );
}

#[test]
fn a_line_that_moved_to_another_part_of_the_file_is_new() {
    let seen = "@@ -10,4 +10,5 @@ fn one() {\n first();\n second();\n+return Ok(());\n }\n \n";
    let now = "@@ -80,4 +80,5 @@ fn two() {\n third();\n fourth();\n+return Ok(());\n }\n \n";
    assert_eq!(
        on_both_bases(seen, now),
        [new(&[(82, 1)], &[]), new(&[(82, 1)], &[])]
    );

    let seen = "@@ -10,3 +10,2 @@ fn one() {\n first();\n-release();\n }\n";
    let now = "@@ -80,3 +80,2 @@ fn two() {\n third();\n-release();\n }\n";
    assert_eq!(
        on_both_bases(seen, now),
        [new(&[], &[(81, 1)]), new(&[], &[(81, 1)])]
    );

    let at_the_start = "@@ -1,3 +1,4 @@\n+use one;\n first();\n second();\n third();\n";
    let at_the_end = "@@ -48,3 +48,4 @@\n eighth();\n ninth();\n tenth();\n+use one;\n";
    assert_eq!(
        on_both_bases(at_the_start, at_the_end),
        [new(&[(51, 1)], &[]), new(&[(51, 1)], &[])]
    );
}

#[test]
fn a_change_that_reaches_further_than_before_is_new_only_where_it_does() {
    let seen = "@@ -4,5 +4,4 @@\n before();\n-one();\n-two();\n+first();\n after();\n last();\n";
    let now = "@@ -4,5 +4,4 @@\n before();\n-one();\n-two();\n-after();\n+first();\n+second();\n last();\n";

    assert_eq!(
        on_both_bases(seen, now),
        [new(&[(6, 1)], &[(7, 1)]), new(&[(6, 1)], &[(7, 1)])]
    );
}

#[test]
fn on_a_newer_base_a_line_is_new_when_the_one_next_to_it_is_another_on_either_side() {
    let hunk = |above: &str, below: &str| {
        format!("@@ -30,3 +30,4 @@\n {above}();\n+check();\n {below}();\n last();\n")
    };
    let is_new = |seen: &str, now: &str| on_both_bases(seen, now)[1] != FileSince::Same;
    let seen = hunk("log", "delete");

    // It may stand in another function now, which has one of the two lines as well.
    assert!(is_new(&seen, &hunk("log", "insert")));
    assert!(is_new(&seen, &hunk("open", "delete")));
    assert!(is_new(&seen, &hunk("open", "insert")));
    assert!(!is_new(&seen, &seen));
}

#[test]
fn on_a_newer_base_a_line_with_only_braces_around_it_is_there_as_before() {
    let nothing_new = |seen: &str, now: &str| on_both_bases(seen, now)[1] == FileSince::Same;
    let at_the_end = |at: u32| {
        format!("@@ -{at},3 +{at},6 @@\n         }}\n     }}\n }}\n+\n+fn two() {{\n+}}\n")
    };
    assert!(nothing_new(&at_the_end(40), &at_the_end(60)));
}

#[test]
fn a_changed_line_end_and_a_lost_last_newline_are_new() {
    let seen = "@@ -1,2 +1,3 @@\n one\n+two\n three\n";
    let with_a_return = "@@ -1,2 +1,3 @@\n one\n+two\r\n three\n";
    assert_eq!(
        on_both_bases(seen, with_a_return),
        [new(&[(2, 1)], &[]), new(&[(2, 1)], &[])]
    );

    let seen = "@@ -1,1 +1,2 @@\n one\n+two\n";
    let without_newline = "@@ -1,1 +1,2 @@\n one\n+two\n\\ No newline at end of file\n";
    assert_eq!(
        on_both_bases(seen, without_newline),
        [new(&[(2, 1)], &[]), new(&[(2, 1)], &[])]
    );
    assert_eq!(
        on_both_bases(without_newline, without_newline),
        [FileSince::Same, FileSince::Same]
    );
}

#[test]
fn a_line_that_lost_its_bytes_is_there_as_before_only_in_the_same_file() {
    // Both an `é` and an `è` that are no UTF-8 are read as the same sign.
    let patch = |blobs: &str| {
        format!(
            "diff --git a/a.txt b/a.txt\nindex {blobs} 100644\n--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,3 @@\n one\n-t\u{fffd}\n+caf\u{fffd}\n three\n"
        )
    };
    let seen = patch("1a2b3c4..5d6e7f8");

    assert_eq!(one_file(&seen, &seen), FileSince::Same);
    assert_eq!(
        one_file(&seen, &patch("1a2b3c4..9f8e7d6")),
        new(&[(2, 1)], &[])
    );
    assert_eq!(
        one_file(&seen, &patch("7c8d9e0..5d6e7f8")),
        new(&[], &[(2, 1)])
    );
    assert_eq!(
        one_file(&seen, &patch("7c8d9e0..9f8e7d6")),
        new(&[(2, 1)], &[(2, 1)])
    );
}

#[test]
fn a_file_that_was_emptied_and_is_deleted_now_is_new() {
    let emptied = modified("a.rs", "@@ -1,1 +0,0 @@\n-one\n");
    let deleted = "diff --git a/a.rs b/a.rs\ndeleted file mode 100644\nindex 1a2b3c4..0000000\n--- a/a.rs\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-one\n";

    assert_eq!(one_file(&emptied, deleted), new(&[], &[]));
    assert_eq!(one_file(deleted, deleted), FileSince::Same);
}

#[test]
fn a_file_that_the_change_makes_out_of_another_one_now_is_new() {
    let made_out_of = |how: &str, from: &str| {
        format!(
            "diff --git a/{from} b/new.rs\nsimilarity index 100%\n{how} from {from}\n{how} to new.rs\n"
        )
    };
    let only_where_from = new(&[], &[]);

    // The other file stayed, and is gone now.
    let copied = made_out_of("copy", "old.rs");
    let renamed = made_out_of("rename", "old.rs");
    assert_eq!(one_file(&copied, &renamed), only_where_from);
    assert_eq!(
        one_file(&renamed, &made_out_of("rename", "other.rs")),
        only_where_from
    );
    assert_eq!(
        one_file(&made("new.rs", &["one"]), &renamed),
        only_where_from
    );
    assert_eq!(one_file(&renamed, &renamed), FileSince::Same);
}

#[test]
fn a_file_that_the_change_did_not_touch_is_new_and_one_that_left_is_named() {
    let seen = modified("greeting.rs", SEEN) + &made("gone.rs", &["one"]);
    let now = made("added.rs", &["one", "two"]) + &modified("greeting.rs", SEEN);

    let since = NewSince::read(&seen, &now).unwrap();

    assert_eq!(since.files, [new(&[(1, 2)], &[]), FileSince::Same]);
    assert_eq!(since.left, ["gone.rs"]);
    let nothing_then = NewSince::read("", &now).unwrap();
    assert_eq!(
        nothing_then.files,
        [new(&[(1, 2)], &[]), new(&[(5, 2)], &[(5, 1)])]
    );
}

#[test]
fn a_file_that_the_change_moved_since_is_the_same_file_under_a_new_name() {
    let moved = |to: &str| {
        format!(
            "diff --git a/greeting.rs b/{to}\nsimilarity index 80%\nrename from greeting.rs\nrename to {to}\nindex 1a2b3c4..5d6e7f8 100644\n--- a/greeting.rs\n+++ b/{to}\n{SEEN}"
        )
    };
    let only_its_name = new(&[], &[]);

    let in_place = modified("greeting.rs", SEEN);
    assert_eq!(one_file(&in_place, &moved("hello.rs")), only_its_name);
    assert_eq!(one_file(&moved("hello.rs"), &moved("hi.rs")), only_its_name);
    assert_eq!(one_file(&moved("hello.rs"), &in_place), only_its_name);
    assert_eq!(one_file(&moved("hi.rs"), &moved("hi.rs")), FileSince::Same);
}

#[test]
fn what_has_no_lines_is_new_when_its_content_or_its_mode_is_another() {
    let picture = |blob: &str| {
        format!(
            "diff --git a/one.png b/one.png\nindex 1a2b3c4..{blob} 100644\nBinary files a/one.png and b/one.png differ\n"
        )
    };
    let script = "diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n";
    let changed = |hunks: &str| {
        format!("{script}index 1a2b3c4..5d6e7f8\n--- a/run.sh\n+++ b/run.sh\n{hunks}")
    };

    assert_eq!(
        one_file(&picture("aaaaaaa"), &picture("aaaaaaa")),
        FileSince::Same
    );
    assert_eq!(
        one_file(&picture("aaaaaaa"), &picture("bbbbbbb")),
        new(&[], &[])
    );
    assert_eq!(
        one_file(&modified("run.sh", SEEN), &changed(SEEN)),
        new(&[], &[])
    );
    assert_eq!(one_file(&changed(SEEN), script), FileSince::Same);
    let on_a_newer_base = picture("aaaaaaa").replace("1a2b3c4", "ccccccc");
    assert_eq!(
        one_file(&picture("aaaaaaa"), &on_a_newer_base),
        FileSince::Same
    );
    let as_before = modified("run.sh", SEEN);
    assert_eq!(one_file(&changed(SEEN), &as_before), FileSince::Same);
}

#[test]
fn a_file_that_became_a_link_is_compared_with_both_of_what_it_was() {
    let taken = "diff --git a/one b/one\ndeleted file mode 100644\nindex 5d6e7f8..0000000\n--- a/one\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-text\n";
    let linked = |to: &str| {
        format!(
            "diff --git a/one b/one\nnew file mode 120000\nindex 0000000..5d6e7f8\n--- /dev/null\n+++ b/one\n@@ -0,0 +1,1 @@\n+{to}\n"
        )
    };
    let seen = taken.to_owned() + &linked("two");

    let since = NewSince::read(&seen, &(taken.to_owned() + &linked("three"))).unwrap();
    assert_eq!(since.files, [FileSince::Same, new(&[(1, 1)], &[])]);
    let only_taken = NewSince::read(&seen, taken).unwrap();
    assert_eq!(only_taken.files, [FileSince::Same]);
    assert!(only_taken.left.is_empty(), "its path is still there");
}

#[test]
fn a_text_that_is_no_diff_has_nothing_that_could_be_compared() {
    assert!(NewSince::read("@@ -1 +1 @@\n", "").is_err());
    assert!(NewSince::read("", "@@ -1 +1 @@\n").is_err());
}
