//! A patch read from text: its files, their hunks and their lines, and what is wrong with a text that is none.

use komrade_review_diff::{FileStatus, Line, LineKind, LineRange, Patch, PatchError};

/// One file with one hunk: a line replaced by two, between two lines that stay.
const GREETING: &str = "\
diff --git a/src/greeting.rs b/src/greeting.rs
index 1a2b3c4..5d6e7f8 100644
--- a/src/greeting.rs
+++ b/src/greeting.rs
@@ -4,3 +4,4 @@ fn greeting() -> String {
     let name = \"world\";
-    format!(\"hello {name}\")
+    let greeting = \"good morning\";
+    format!(\"{greeting} {name}\")
 }
";

fn context(text: &str) -> Line {
    Line {
        kind: LineKind::Context,
        text: text.to_owned(),
    }
}

fn added(text: &str) -> Line {
    Line {
        kind: LineKind::Added,
        text: text.to_owned(),
    }
}

fn removed(text: &str) -> Line {
    Line {
        kind: LineKind::Removed,
        text: text.to_owned(),
    }
}

#[test]
fn a_text_with_no_file_is_a_patch_with_no_file() {
    let patch = Patch::parse("").unwrap();

    assert_eq!(patch, Patch::default());
    assert!(patch.files().is_empty());
}

#[test]
fn a_modified_file_has_its_path_and_its_hunk() {
    let patch: Patch = GREETING.parse().unwrap();

    let [file] = patch.files() else {
        panic!("one file, and not {:?}", patch.files());
    };
    assert_eq!(file.path(), "src/greeting.rs");
    assert_eq!(file.status(), &FileStatus::Modified);
    assert!(!file.is_binary());
    let [hunk] = file.hunks() else {
        panic!("one hunk, and not {:?}", file.hunks());
    };
    assert_eq!(hunk.old_lines(), LineRange { start: 4, count: 3 });
    assert_eq!(hunk.new_lines(), LineRange { start: 4, count: 4 });
    assert_eq!(hunk.section(), "fn greeting() -> String {");
    assert_eq!(
        hunk.lines(),
        [
            context("    let name = \"world\";"),
            removed("    format!(\"hello {name}\")"),
            added("    let greeting = \"good morning\";"),
            added("    format!(\"{greeting} {name}\")"),
            context("}"),
        ]
    );
}

#[test]
fn a_file_counts_the_lines_it_gains_and_loses_over_all_its_hunks() {
    let patch = Patch::parse(
        "\
diff --git a/notes.txt b/notes.txt
--- a/notes.txt
+++ b/notes.txt
@@ -1,2 +1,3 @@
 one
+one and a half
 two
@@ -10,3 +11,2 @@
 ten
-eleven
 twelve
@@ -20,2 +20,3 @@
-twenty
+twenty, or so
+and a bit
 twenty-one
",
    )
    .unwrap();

    let file = &patch.files()[0];
    let per_hunk: Vec<(u32, u32)> = file
        .hunks()
        .iter()
        .map(|hunk| (hunk.added(), hunk.removed()))
        .collect();
    assert_eq!(per_hunk, [(1, 0), (0, 1), (2, 1)]);
    assert_eq!((file.added(), file.removed()), (3, 2));
}

#[test]
fn files_come_in_the_order_of_the_patch() {
    let patch = Patch::parse(
        "\
diff --git a/zebra.txt b/zebra.txt
--- a/zebra.txt
+++ b/zebra.txt
@@ -1 +1 @@
-stripes
+more stripes
diff --git a/apple.txt b/apple.txt
--- a/apple.txt
+++ b/apple.txt
@@ -1 +1 @@
-red
+green
",
    )
    .unwrap();

    let paths: Vec<&str> = patch.files().iter().map(|file| file.path()).collect();
    assert_eq!(paths, ["zebra.txt", "apple.txt"]);
}

#[test]
fn a_range_of_one_line_is_written_without_its_count() {
    let patch = Patch::parse(
        "\
diff --git a/version.txt b/version.txt
--- a/version.txt
+++ b/version.txt
@@ -1 +1 @@
-1.0.0
+1.1.0
",
    )
    .unwrap();

    let hunk = &patch.files()[0].hunks()[0];
    assert_eq!(hunk.old_lines(), LineRange { start: 1, count: 1 });
    assert_eq!(hunk.new_lines(), LineRange { start: 1, count: 1 });
    assert_eq!(hunk.section(), "");
}

#[test]
fn a_new_file_is_added_and_has_no_old_lines() {
    let patch = Patch::parse(
        "\
diff --git a/src/farewell.rs b/src/farewell.rs
new file mode 100644
index 0000000..9a8b7c6
--- /dev/null
+++ b/src/farewell.rs
@@ -0,0 +1,2 @@
+fn farewell() {}
+fn wave() {}
",
    )
    .unwrap();

    let file = &patch.files()[0];
    assert_eq!(file.path(), "src/farewell.rs");
    assert_eq!(file.status(), &FileStatus::Added);
    assert_eq!(
        file.hunks()[0].old_lines(),
        LineRange { start: 0, count: 0 }
    );
    assert_eq!((file.added(), file.removed()), (2, 0));
}

#[test]
fn an_empty_new_file_is_added_and_has_no_hunk() {
    let patch = Patch::parse(
        "\
diff --git a/src/.keep b/src/.keep
new file mode 100644
index 0000000..e69de29
",
    )
    .unwrap();

    let file = &patch.files()[0];
    assert_eq!(file.path(), "src/.keep");
    assert_eq!(file.status(), &FileStatus::Added);
    assert!(file.hunks().is_empty());
}

#[test]
fn a_deleted_file_keeps_the_path_it_had() {
    let patch = Patch::parse(
        "\
diff --git a/src/farewell.rs b/src/farewell.rs
deleted file mode 100644
index 9a8b7c6..0000000
--- a/src/farewell.rs
+++ /dev/null
@@ -1,2 +0,0 @@
-fn farewell() {}
-fn wave() {}
",
    )
    .unwrap();

    let file = &patch.files()[0];
    assert_eq!(file.path(), "src/farewell.rs");
    assert_eq!(file.status(), &FileStatus::Deleted);
    assert_eq!((file.added(), file.removed()), (0, 2));
}

#[test]
fn a_moved_file_says_where_it_was() {
    let patch = Patch::parse(
        "\
diff --git a/src/hello.rs b/src/greeting.rs
similarity index 88%
rename from src/hello.rs
rename to src/greeting.rs
index 1a2b3c4..5d6e7f8 100644
--- a/src/hello.rs
+++ b/src/greeting.rs
@@ -1 +1 @@
-fn hello() {}
+fn greeting() {}
",
    )
    .unwrap();

    let file = &patch.files()[0];
    assert_eq!(file.path(), "src/greeting.rs");
    assert_eq!(
        file.status(),
        &FileStatus::Renamed {
            from: "src/hello.rs".to_owned()
        }
    );
    assert_eq!(file.hunks().len(), 1);
}

#[test]
fn a_file_that_was_only_moved_has_no_hunk() {
    let patch = Patch::parse(
        "\
diff --git a/src/hello.rs b/src/greeting.rs
similarity index 100%
rename from src/hello.rs
rename to src/greeting.rs
",
    )
    .unwrap();

    let file = &patch.files()[0];
    assert_eq!(file.path(), "src/greeting.rs");
    assert_eq!(
        file.status(),
        &FileStatus::Renamed {
            from: "src/hello.rs".to_owned()
        }
    );
    assert!(file.hunks().is_empty());
}

#[test]
fn a_file_is_known_by_the_path_that_the_base_has_it_at() {
    let path_at_base = |patch: &str| {
        let patch = Patch::parse(patch).unwrap();
        patch.files()[0].path_at_base().map(str::to_owned)
    };
    let moved = "diff --git a/old.rs b/new.rs\nrename from old.rs\nrename to new.rs\n";
    let deleted = "diff --git a/old.rs b/old.rs\ndeleted file mode 100644\n";
    let copied = "diff --git a/old.rs b/new.rs\ncopy from old.rs\ncopy to new.rs\n";
    let made = "diff --git a/new.rs b/new.rs\nnew file mode 100644\n";

    assert_eq!(path_at_base(GREETING).as_deref(), Some("src/greeting.rs"));
    assert_eq!(path_at_base(moved).as_deref(), Some("old.rs"));
    assert_eq!(path_at_base(deleted).as_deref(), Some("old.rs"));
    assert_eq!(path_at_base(copied), None);
    assert_eq!(path_at_base(made), None);
}

#[test]
fn a_copied_file_says_what_it_is_a_copy_of() {
    let patch = Patch::parse(
        "\
diff --git a/src/hello.rs b/src/hello_again.rs
similarity index 100%
copy from src/hello.rs
copy to src/hello_again.rs
",
    )
    .unwrap();

    let file = &patch.files()[0];
    assert_eq!(file.path(), "src/hello_again.rs");
    assert_eq!(
        file.status(),
        &FileStatus::Copied {
            from: "src/hello.rs".to_owned()
        }
    );
}

#[test]
fn a_file_whose_mode_changed_is_modified_and_has_no_hunk() {
    let patch = Patch::parse(
        "\
diff --git a/run.sh b/run.sh
old mode 100644
new mode 100755
",
    )
    .unwrap();

    let file = &patch.files()[0];
    assert_eq!(file.path(), "run.sh");
    assert_eq!(file.status(), &FileStatus::Modified);
    assert!(file.hunks().is_empty());
}

#[test]
fn a_file_that_is_no_text_is_binary_and_has_no_hunk() {
    let patch = Patch::parse(
        "\
diff --git a/logo.png b/logo.png
index 1a2b3c4..5d6e7f8 100644
Binary files a/logo.png and b/logo.png differ
",
    )
    .unwrap();

    let file = &patch.files()[0];
    assert_eq!(file.path(), "logo.png");
    assert!(file.is_binary());
    assert!(file.hunks().is_empty());
}

#[test]
fn a_path_that_git_quotes_is_read_without_its_quotes() {
    let patch = Patch::parse(
        "\
diff --git \"a/notes/caf\\303\\251.md\" \"b/notes/caf\\303\\251.md\"
--- \"a/notes/caf\\303\\251.md\"
+++ \"b/notes/caf\\303\\251.md\"
@@ -1 +1 @@
-espresso
+ristretto
",
    )
    .unwrap();

    assert_eq!(patch.files()[0].path(), "notes/café.md");
}

#[test]
fn that_a_file_ends_without_a_newline_is_no_line_of_its_hunk() {
    let patch = Patch::parse(
        "\
diff --git a/version.txt b/version.txt
--- a/version.txt
+++ b/version.txt
@@ -1 +1 @@
-1.0.0
\\ No newline at end of file
+1.1.0
\\ No newline at end of file
",
    )
    .unwrap();

    assert_eq!(
        patch.files()[0].hunks()[0].lines(),
        [removed("1.0.0"), added("1.1.0")]
    );
}

#[test]
fn an_empty_line_of_context_that_lost_its_blank_is_still_a_line() {
    let patch = Patch::parse(
        "\
diff --git a/notes.txt b/notes.txt
--- a/notes.txt
+++ b/notes.txt
@@ -1,3 +1,3 @@
 one

-three
+two
",
    )
    .unwrap();

    assert_eq!(
        patch.files()[0].hunks()[0].lines(),
        [context("one"), context(""), removed("three"), added("two")]
    );
}

#[test]
fn a_line_of_a_hunk_that_looks_like_a_header_is_a_line() {
    // A comment of SQL starts with `--`, so removing one writes `---`, and adding `++ new` writes `+++`.
    let patch = Patch::parse(
        "\
diff --git a/schema.sql b/schema.sql
--- a/schema.sql
+++ b/schema.sql
@@ -1,2 +1,2 @@
--- the old table
+++ new
 create table parcels (id integer);
",
    )
    .unwrap();

    let [file] = patch.files() else {
        panic!("one file, and not {:?}", patch.files());
    };
    assert_eq!(
        file.hunks()[0].lines(),
        [
            removed("-- the old table"),
            added("++ new"),
            context("create table parcels (id integer);"),
        ]
    );
}

#[test]
fn a_patch_of_another_tool_starts_a_file_at_its_two_sides() {
    let patch = Patch::parse(
        "\
--- a/one.txt\t2026-01-01 09:00:00.000000000 +0000
+++ b/one.txt\t2026-01-01 09:05:00.000000000 +0000
@@ -1 +1 @@
-first
+1st
--- a/two.txt\t2026-01-01 09:00:00.000000000 +0000
+++ b/two.txt\t2026-01-01 09:05:00.000000000 +0000
@@ -1 +1 @@
-second
+2nd
",
    )
    .unwrap();

    let paths: Vec<&str> = patch.files().iter().map(|file| file.path()).collect();
    assert_eq!(paths, ["one.txt", "two.txt"]);
}

#[test]
fn what_a_mail_says_around_a_patch_is_left_out() {
    let patch = Patch::parse(
        "\
From 1a2b3c4 Mon Sep 17 00:00:00 2001
Subject: [PATCH] bump the version

---
 version.txt | 2 +-
 1 file changed, 1 insertion(+), 1 deletion(-)

diff --git a/version.txt b/version.txt
--- a/version.txt
+++ b/version.txt
@@ -1 +1 @@
-1.0.0
+1.1.0
--\x20
2.47.0
",
    )
    .unwrap();

    let [file] = patch.files() else {
        panic!("one file, and not {:?}", patch.files());
    };
    assert_eq!(file.path(), "version.txt");
    assert_eq!(file.hunks()[0].lines(), [removed("1.0.0"), added("1.1.0")]);
}

#[test]
fn a_hunk_needs_a_file_before_it() {
    let patch = Patch::parse(
        "\
@@ -1 +1 @@
-first
+1st
",
    );

    assert_eq!(patch, Err(PatchError::HunkWithoutFile { line: 1 }));
}

#[test]
fn a_header_of_a_hunk_names_two_ranges() {
    let patch = Patch::parse(
        "\
diff --git a/one.txt b/one.txt
--- a/one.txt
+++ b/one.txt
@@ -1 @@
-first
",
    );

    assert_eq!(patch, Err(PatchError::NotAHunkHeader { line: 4 }));
}

#[test]
fn a_hunk_of_a_merge_with_three_sides_is_not_read() {
    let patch = Patch::parse(
        "\
diff --cc one.txt
--- a/one.txt
+++ b/one.txt
@@@ -1,1 -1,1 +1,1 @@@
- first
 -1st
++the first
",
    );

    assert_eq!(patch, Err(PatchError::NotAHunkHeader { line: 4 }));
}

#[test]
fn a_hunk_that_ends_before_its_header_says_is_miscounted() {
    let patch = Patch::parse(
        "\
diff --git a/one.txt b/one.txt
--- a/one.txt
+++ b/one.txt
@@ -1,3 +1,3 @@
 first
-second
",
    );

    assert_eq!(patch, Err(PatchError::HunkMiscounted { line: 4 }));
}

#[test]
fn a_hunk_with_more_lines_than_its_header_says_is_miscounted() {
    let patch = Patch::parse(
        "\
diff --git a/one.txt b/one.txt
--- a/one.txt
+++ b/one.txt
@@ -1 +1 @@
-first
+1st
+and one more
",
    );

    assert_eq!(patch, Err(PatchError::HunkMiscounted { line: 4 }));
}

#[test]
fn a_hunk_with_a_line_that_is_none_of_a_diff_is_miscounted() {
    let patch = Patch::parse(
        "\
diff --git a/one.txt b/one.txt
--- a/one.txt
+++ b/one.txt
@@ -1,2 +1,2 @@
-first
what is this
+1st
",
    );

    assert_eq!(patch, Err(PatchError::HunkMiscounted { line: 4 }));
}

#[test]
fn a_file_that_nothing_names_has_no_path() {
    let patch = Patch::parse(
        "\
diff --git a/one.txt b/one.txt
--- a/one.txt
+++ b/one.txt
@@ -1 +1 @@
-first
+1st
diff --git a/hello.rs b/greeting.rs
similarity index 100%
",
    );

    assert_eq!(patch, Err(PatchError::FileWithoutPath { line: 7 }));
}

mod split {
    use super::*;

    /// A file that is new, after [`GREETING`], as one patch of two files.
    const NOTES: &str = "\
diff --git a/NOTES.md b/NOTES.md
new file mode 100644
index 0000000..3e75765
--- /dev/null
+++ b/NOTES.md
@@ -0,0 +1 @@
+notes
";

    #[test]
    fn each_file_comes_with_the_part_of_the_text_that_is_about_it() {
        let text = format!("{GREETING}{NOTES}");

        let files = Patch::split(&text).expect("a patch");

        let parts: Vec<(&str, &str)> = files
            .iter()
            .map(|(file, part)| (file.path(), *part))
            .collect();
        assert_eq!(parts, [("src/greeting.rs", GREETING), ("NOTES.md", NOTES)]);
        let whole = Patch::parse(&text).expect("a patch");
        let split: Vec<_> = files.into_iter().map(|(file, _)| file).collect();
        assert_eq!(whole.files(), split);
    }

    #[test]
    fn the_part_of_a_file_reads_by_itself_as_that_file() {
        let text = format!("{GREETING}{NOTES}");

        for (file, part) in Patch::split(&text).expect("a patch") {
            let alone = Patch::parse(part).expect("a patch");
            assert_eq!(alone.files(), [file]);
        }
    }

    #[test]
    fn what_stands_before_the_first_file_and_after_a_signature_is_in_no_part() {
        let text = format!("From: someone\nSubject: a change\n\n{GREETING}-- \n2.54.0\n");

        let files = Patch::split(&text).expect("a patch");

        let parts: Vec<&str> = files.iter().map(|(_, part)| *part).collect();
        assert_eq!(parts, [GREETING]);
    }

    #[test]
    fn a_part_keeps_the_ends_of_its_lines_and_a_last_line_without_one() {
        let windows = GREETING.replace('\n', "\r\n");
        let unended = NOTES.trim_end();
        let text = format!("{windows}{unended}");

        let files = Patch::split(&text).expect("a patch");

        let parts: Vec<&str> = files.iter().map(|(_, part)| *part).collect();
        assert_eq!(parts, [windows.as_str(), unended]);
    }

    #[test]
    fn a_text_that_is_no_patch_has_no_parts() {
        assert_eq!(Patch::split("no patch at all\n"), Ok(Vec::new()));
        assert_eq!(
            Patch::split("@@ -1 +1 @@\n-one\n+two\n"),
            Err(PatchError::HunkWithoutFile { line: 1 })
        );
    }
}

/// A file of eight lines after the change, whose third line is new and whose sixth replaced another one.
const TWO_PLACES: &str = "\
diff --git a/a.txt b/a.txt
--- a/a.txt
+++ b/a.txt
@@ -2,0 +3 @@
+three
@@ -5 +6 @@
-old six
+six
";

#[test]
fn a_whole_file_is_one_hunk_with_every_line_and_the_changes_among_them() {
    let patch: Patch = TWO_PLACES.parse().expect("a patch");
    let text = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n";

    let whole = patch.files()[0].whole(text).expect("the file");

    let [hunk] = whole.hunks() else {
        panic!("one hunk, and not {:?}", whole.hunks());
    };
    assert_eq!((hunk.old_lines().start, hunk.old_lines().count), (1, 7));
    assert_eq!((hunk.new_lines().start, hunk.new_lines().count), (1, 8));
    let lines: Vec<&str> = hunk.lines().iter().map(|line| line.text.as_str()).collect();
    assert_eq!(
        lines,
        [
            "one", "two", "three", "four", "five", "old six", "six", "seven", "eight"
        ]
    );
    assert_eq!((whole.added(), whole.removed()), (2, 1));
}

#[test]
fn a_whole_file_with_the_line_ends_of_windows_fits_its_patch() {
    let patch: Patch = TWO_PLACES.parse().expect("a patch");
    let text = "one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r";

    let whole = patch.files()[0].whole(text).expect("the file");

    let last = whole.hunks()[0].lines().last().expect("a line");
    assert_eq!(last.text, "six");
}

#[test]
fn a_text_that_is_not_the_file_of_the_patch_is_no_whole_of_it() {
    let patch: Patch = TWO_PLACES.parse().expect("a patch");

    for text in ["", "one\ntwo\n", "one\ntwo\nthree\nfour\nfive\nsicks\n"] {
        assert!(patch.files()[0].whole(text).is_err(), "{text:?}");
    }
}

#[test]
fn a_line_that_stayed_has_its_number_in_the_new_file() {
    let patch: Patch = "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -3,3 +3,4 @@
 c
-d
+D
+D
 e
@@ -10,0 +12,1 @@
+new
@@ -20,2 +22,1 @@
-t
 u
"
    .parse()
    .unwrap();
    let file = &patch.files()[0];
    let numbers = |old: [u32; 9]| old.map(|line| file.new_line_of(line));

    assert_eq!(
        numbers([0, 1, 3, 4, 5, 10, 11, 20, 21]),
        [
            None,
            Some(1),
            Some(3),
            None,
            Some(6),
            Some(11),
            Some(13),
            None,
            Some(22)
        ]
    );
    assert_eq!(file.new_line_of(30), Some(31));

    let removed = |start, count| file.removed_in(LineRange { start, count });
    assert_eq!((removed(3, 1), removed(4, 1), removed(4, 17)), (0, 1, 2));
    assert_eq!(removed(1, u32::MAX), 2);
}

#[test]
fn a_file_on_one_side_alone_has_no_line_that_stayed() {
    let added = "diff --git a/a.rs b/a.rs\nnew file mode 100644\n";
    let deleted = "diff --git a/a.rs b/a.rs\ndeleted file mode 100644\n";

    for text in [added, deleted] {
        let patch: Patch = text.parse().unwrap();
        assert_eq!(patch.files()[0].new_line_of(1), None);
    }
}
