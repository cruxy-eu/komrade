//! The hash of what a change does to a file: what keeps it, and what does not.

use komrade_review_diff::{PatchHash, PatchHashError};

const SEEN: &str = "\
diff --git a/greeting.rs b/greeting.rs
index 1a2b3c4..5d6e7f8 100644
--- a/greeting.rs
+++ b/greeting.rs
@@ -4,3 +4,3 @@ fn greeting() -> String {
     let name = \"world\";
-    format!(\"hello {name}\")
+    format!(\"good morning {name}\")
 }
";

/// `SEEN` with `from` as `to`.
fn with(from: &str, to: &str) -> PatchHash {
    assert!(SEEN.contains(from), "{from}");
    PatchHash::of(&SEEN.replace(from, to))
}

#[test]
fn a_file_that_only_stands_elsewhere_on_a_newer_base_keeps_its_hash() {
    let seen = PatchHash::of(SEEN);

    assert_eq!(PatchHash::of(SEEN), seen);
    assert_eq!(with("@@ -4,3 +4,3 @@", "@@ -24,3 +25,3 @@"), seen);
    assert_eq!(with("fn greeting() ->", "fn greeting(name: &str) ->"), seen);
    assert_eq!(with("1a2b3c4..5d6e7f8", "aaaaaaa..bbbbbbb"), seen);
}

#[test]
fn whatever_i_would_see_of_it_otherwise_changes_its_hash() {
    let seen = PatchHash::of(SEEN);

    assert_ne!(with("good morning", "good evening"), seen);
    assert_ne!(with("+    format", "+   format"), seen);
    assert_ne!(with("world", "everybody"), seen, "a line around it");
    assert_ne!(with("b/greeting.rs", "b/hello.rs"), seen);
    assert_ne!(
        with("index", "old mode 100644\nnew mode 100755\nindex"),
        seen
    );
    assert_ne!(with(" }\n", " }\r\n"), seen);
    assert_ne!(with(" }\n", " }\n\\ No newline at end of file\n"), seen);
}

#[test]
fn two_hunks_are_not_one() {
    let two = SEEN.replace("-    format", "@@ -30,2 +30,2 @@\n-    format");

    assert_ne!(PatchHash::of(&two), PatchHash::of(SEEN));
}

#[test]
fn a_picture_has_another_hash_with_other_content() {
    let picture = |blobs: &str| {
        PatchHash::of(&format!(
            "diff --git a/one.png b/one.png\nindex {blobs} 100644\nBinary files a/one.png and b/one.png differ\n"
        ))
    };

    assert_eq!(picture("1a2b3c4..5d6e7f8"), picture("1a2b3c4..5d6e7f8"));
    assert_ne!(picture("1a2b3c4..5d6e7f8"), picture("1a2b3c4..aaaaaaa"));
}

#[test]
fn a_text_that_lost_its_bytes_has_another_hash_with_other_content() {
    // Both an `é` and an `è` that are no UTF-8 are read as the same sign.
    let lost = SEEN.replace("good morning", "caf\u{fffd}");
    let other_content = lost.replace("5d6e7f8", "9f8e7d6");

    assert_eq!(PatchHash::of(&lost), PatchHash::of(&lost));
    assert_ne!(PatchHash::of(&lost), PatchHash::of(&other_content));
}

#[test]
fn a_hash_is_kept_as_its_digits_and_nothing_else_is_one() {
    let hash = PatchHash::of(SEEN);

    let written = hash.to_string();
    assert_eq!(written.len(), 64);
    assert_eq!(written.parse(), Ok(hash));
    for text in ["", "5d6e7f8", "not a hash"] {
        let refused = PatchHashError::NotAHash {
            hash: text.to_owned(),
        };
        assert_eq!(PatchHash::new(text), Err(refused));
    }
}

#[test]
fn a_hash_that_was_kept_is_the_one_that_is_made_again() {
    // Marks are kept from one komrade to the next. When this changes, each file that I viewed is not viewed any more.
    let hash = PatchHash::of("diff --git a/a b/a\n@@ -1 +1 @@\n-a\n+b\n");

    assert_eq!(
        hash.to_string(),
        "51f1125e2de235693bc5ce836e2c22a6bcc959c9457874895ccabb8322491f3a"
    );
}
