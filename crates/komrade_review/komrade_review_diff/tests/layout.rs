//! A hunk laid out: in one column as the patch has it, and in two with each removed line next to its replacement.

use komrade_review_diff::{Cell, Layout, LineKind, Patch, Row};

/// A hunk that starts at line 38 of both files: one line replaced by four, and further down one replaced by two.
const STREAM: &str = "\
diff --git a/src/stream.rs b/src/stream.rs
--- a/src/stream.rs
+++ b/src/stream.rs
@@ -38,6 +38,10 @@ impl Stream {
     pub fn serve(mut self) {
-        let mut changes = self.feed.subscribe();
+        // Subscribe before the snapshot.
+        let mut changes = self.feed.subscribe();
+        let snapshot = self.feed.snapshot();
+        self.send(snapshot);
         loop {
-            Err(_) => return,
+            Err(Lagged) => self.resync(),
+            Err(Closed) => return,
         }
     }
";

const SERVE: &str = "    pub fn serve(mut self) {";
const SUBSCRIBE: &str = "        let mut changes = self.feed.subscribe();";
const COMMENT: &str = "        // Subscribe before the snapshot.";
const SNAPSHOT: &str = "        let snapshot = self.feed.snapshot();";
const SEND: &str = "        self.send(snapshot);";
const LOOP: &str = "        loop {";
const ERR: &str = "            Err(_) => return,";
const LAGGED: &str = "            Err(Lagged) => self.resync(),";
const CLOSED: &str = "            Err(Closed) => return,";
const END_OF_LOOP: &str = "        }";
const END_OF_SERVE: &str = "    }";

fn unchanged(old: u32, new: u32, text: &str) -> Row<'_> {
    let cell = |number| Cell {
        number,
        kind: LineKind::Context,
        text,
    };
    Row {
        old: Some(cell(old)),
        new: Some(cell(new)),
    }
}

fn removed(number: u32, text: &str) -> Cell<'_> {
    Cell {
        number,
        kind: LineKind::Removed,
        text,
    }
}

fn added(number: u32, text: &str) -> Cell<'_> {
    Cell {
        number,
        kind: LineKind::Added,
        text,
    }
}

fn old_alone(cell: Cell<'_>) -> Row<'_> {
    Row {
        old: Some(cell),
        new: None,
    }
}

fn new_alone(cell: Cell<'_>) -> Row<'_> {
    Row {
        old: None,
        new: Some(cell),
    }
}

#[test]
fn one_column_has_every_line_on_a_row_of_its_own_in_the_order_of_the_patch() {
    let patch = Patch::parse(STREAM).unwrap();

    let rows = patch.files()[0].hunks()[0].laid_out(Layout::Unified);

    assert_eq!(
        rows,
        [
            unchanged(38, 38, SERVE),
            old_alone(removed(39, SUBSCRIBE)),
            new_alone(added(39, COMMENT)),
            new_alone(added(40, SUBSCRIBE)),
            new_alone(added(41, SNAPSHOT)),
            new_alone(added(42, SEND)),
            unchanged(40, 43, LOOP),
            old_alone(removed(41, ERR)),
            new_alone(added(44, LAGGED)),
            new_alone(added(45, CLOSED)),
            unchanged(42, 46, END_OF_LOOP),
            unchanged(43, 47, END_OF_SERVE),
        ]
    );
}

#[test]
fn two_columns_have_a_removed_line_next_to_the_line_that_replaced_it() {
    let patch = Patch::parse(STREAM).unwrap();

    let rows = patch.files()[0].hunks()[0].laid_out(Layout::Split);

    assert_eq!(
        rows,
        [
            unchanged(38, 38, SERVE),
            Row {
                old: Some(removed(39, SUBSCRIBE)),
                new: Some(added(39, COMMENT)),
            },
            new_alone(added(40, SUBSCRIBE)),
            new_alone(added(41, SNAPSHOT)),
            new_alone(added(42, SEND)),
            unchanged(40, 43, LOOP),
            Row {
                old: Some(removed(41, ERR)),
                new: Some(added(44, LAGGED)),
            },
            new_alone(added(45, CLOSED)),
            unchanged(42, 46, END_OF_LOOP),
            unchanged(43, 47, END_OF_SERVE),
        ]
    );
}

#[test]
fn two_columns_leave_the_new_side_empty_next_to_lines_that_nothing_replaced() {
    let patch = Patch::parse(
        "\
diff --git a/list.txt b/list.txt
--- a/list.txt
+++ b/list.txt
@@ -1,3 +1,2 @@
 apples
-pears
-plums
+quinces
",
    )
    .unwrap();

    let rows = patch.files()[0].hunks()[0].laid_out(Layout::Split);

    assert_eq!(
        rows,
        [
            unchanged(1, 1, "apples"),
            Row {
                old: Some(removed(2, "pears")),
                new: Some(added(2, "quinces")),
            },
            old_alone(removed(3, "plums")),
        ]
    );
}

#[test]
fn two_columns_pair_the_lines_of_one_run_whatever_order_the_patch_has_them_in() {
    let patch = Patch::parse(
        "\
diff --git a/list.txt b/list.txt
--- a/list.txt
+++ b/list.txt
@@ -1,2 +1,2 @@
-pears
+quinces
-plums
+cherries
",
    )
    .unwrap();
    let hunk = &patch.files()[0].hunks()[0];

    assert_eq!(
        hunk.laid_out(Layout::Split),
        [
            Row {
                old: Some(removed(1, "pears")),
                new: Some(added(1, "quinces")),
            },
            Row {
                old: Some(removed(2, "plums")),
                new: Some(added(2, "cherries")),
            },
        ]
    );
    assert_eq!(
        hunk.laid_out(Layout::Unified),
        [
            old_alone(removed(1, "pears")),
            new_alone(added(1, "quinces")),
            old_alone(removed(2, "plums")),
            new_alone(added(2, "cherries")),
        ]
    );
}

#[test]
fn a_new_file_has_nothing_on_its_old_side_in_either_layout() {
    let patch = Patch::parse(
        "\
diff --git a/list.txt b/list.txt
new file mode 100644
--- /dev/null
+++ b/list.txt
@@ -0,0 +1,2 @@
+apples
+pears
",
    )
    .unwrap();
    let hunk = &patch.files()[0].hunks()[0];

    let rows = [new_alone(added(1, "apples")), new_alone(added(2, "pears"))];
    assert_eq!(hunk.laid_out(Layout::Unified), rows);
    assert_eq!(hunk.laid_out(Layout::Split), rows);
}

#[test]
fn a_hunk_counts_the_rows_of_each_layout_as_laying_it_out_gives_them() {
    let ends_on_a_run = "\
diff --git a/list.txt b/list.txt
--- a/list.txt
+++ b/list.txt
@@ -1,3 +1,4 @@
 apples
-pears
-plums
+quinces
+cherries
+figs
";
    for text in [STREAM, ends_on_a_run] {
        let patch = Patch::parse(text).unwrap();
        let hunk = &patch.files()[0].hunks()[0];

        for layout in [Layout::Unified, Layout::Split] {
            assert_eq!(hunk.row_count(layout), hunk.laid_out(layout).len());
        }
    }
}
