//! Whom a typed address means.

mod common;

use common::{book, not_read};
use komrade_kernel::WorkspaceAddress;
use komrade_walkie_talkie::{Ended, FindAddressError};

fn near(address: &str) -> Option<WorkspaceAddress> {
    Some(address.parse().unwrap())
}

fn found(typed: &str, near: Option<WorkspaceAddress>) -> String {
    match book().find(typed, near.as_ref()) {
        Ok(address) => address.to_string(),
        Err(error) => panic!("`{typed}`: {error}"),
    }
}

fn refused(typed: &str, near: Option<WorkspaceAddress>) -> FindAddressError {
    book()
        .find(typed, near.as_ref())
        .expect_err("it means nobody")
}

fn unknown(typed: &str, nearest: &[&str]) -> FindAddressError {
    FindAddressError::Unknown {
        address: typed.to_owned(),
        nearest: nearest.iter().map(|it| it.parse().unwrap()).collect(),
    }
}

#[test]
fn a_full_address_is_itself_and_an_alias_becomes_the_name_of_its_project() {
    assert_eq!(found("tom", None), "tom");
    assert_eq!(found("claude@kp/0.19/api", None), "claude@kp/0.19/api");
    assert_eq!(
        found("claude@platform/0.19/api", None),
        "claude@kp/0.19/api"
    );
    assert_eq!(found("platform/0.19/api", None), "kp/0.19/api");
}

#[test]
fn a_short_form_is_looked_for_in_the_folder_of_the_sender_and_then_in_its_project() {
    assert_eq!(
        found("claude@main", near("kp/0.19/api")),
        "claude@kp/0.19/main"
    );
    assert_eq!(
        found("claude@main", near("kp/0.20/docs")),
        "claude@kp/0.20/main"
    );
    assert_eq!(
        found("writer@docs", near("kp/0.19/api")),
        "writer@kp/0.20/docs"
    );
    assert_eq!(found("claude@login", None), "claude@gadgets/login");
    // An alias of the project of the workspace that I am in.
    assert_eq!(
        found("claude@api", near("platform/0.19/main")),
        "claude@kp/0.19/api"
    );
}

#[test]
fn a_dot_is_the_workspace_of_the_sender() {
    assert_eq!(
        found("reviewer@.", near("kp/0.19/main")),
        "reviewer@kp/0.19/main"
    );
    assert_eq!(found(".", near("kp/0.19/main")), "kp/0.19/main");
    assert_eq!(refused("claude@.", None), unknown("claude@.", &[]));
}

#[test]
fn several_that_may_be_meant_are_refused_with_each_of_them() {
    let ambiguous = |typed: &str, matches: &[&str]| FindAddressError::Ambiguous {
        address: typed.to_owned(),
        matches: matches.iter().map(|it| it.parse().unwrap()).collect(),
    };
    // An archived one of that name is not meant.
    assert_eq!(
        refused("claude@main", near("kp/old")),
        ambiguous(
            "claude@main",
            &["claude@kp/0.19/main", "claude@kp/0.20/main"]
        )
    );
    assert_eq!(
        refused("claude@docs", None),
        ambiguous(
            "claude@docs",
            &["claude@kp/0.20/docs", "claude@gadgets/docs"]
        )
    );
}

#[test]
fn an_address_that_nobody_has_is_refused_with_the_nearest_ones() {
    assert_eq!(
        refused("codex@kp/0.19/main", None),
        unknown(
            "codex@kp/0.19/main",
            &["claude@kp/0.19/main", "reviewer@kp/0.19/main"]
        )
    );
    assert_eq!(
        refused("reviewer@kp/0.19/mian", None),
        unknown(
            "reviewer@kp/0.19/mian",
            &[
                "reviewer@kp/0.19/main",
                "claude@kp/0.19/main",
                "claude@kp/0.20/main"
            ]
        ),
        "those with the name that was typed come first, and none of a workspace that ended"
    );
    assert_eq!(
        refused("writer", None),
        unknown("writer", &["writer@kp/0.20/docs"])
    );
    for typed in [
        "",
        "yuri",
        "claude@nowhere/main",
        "Claude@kp/0.19/main",
        "a b",
        "@",
        "/",
        "x@",
    ] {
        assert_eq!(refused(typed, None), unknown(typed, &[]), "`{typed}`");
    }
}

#[test]
fn a_workspace_that_ended_is_refused_and_says_how() {
    let gone = |workspace: &str, how| FindAddressError::WorkspaceGone {
        workspace: workspace.parse().unwrap(),
        how,
    };
    assert_eq!(
        refused("claude@kp/0.18/main", None),
        gone("kp/0.18/main", Ended::Archived)
    );
    assert_eq!(
        refused("claude@old", near("kp/0.19/api")),
        gone("kp/old", Ended::Removed)
    );
}

#[test]
fn a_project_that_was_not_read_is_never_said_to_have_no_such_address() {
    let mut book = book();
    book.projects.push(not_read());
    let is_not_known = |typed: &str, near: Option<WorkspaceAddress>| {
        let found = book.find(typed, near.as_ref());
        matches!(found, Err(FindAddressError::NotKnownNow { .. }))
    };

    assert!(is_not_known("claude@far/main", None));
    assert!(
        is_not_known("claude@login", None),
        "it may have another one"
    );
    assert!(!is_not_known("claude@main", near("kp/0.19/api")));
}

#[test]
fn an_address_in_full_needs_nobody_there() {
    let in_full = |typed: &str| book().in_full(typed).map(|it| it.to_string());

    assert_eq!(
        in_full("gone@platform/0.19/main").as_deref(),
        Some("gone@kp/0.19/main")
    );
    assert_eq!(in_full("claude@main"), None);
}

#[test]
fn a_refusal_names_what_can_be_written_instead() {
    let refused = |typed: &str| refused(typed, None).to_string();

    assert_eq!(
        refused("codex@kp/0.19/main"),
        "mail cannot be sent to `codex@kp/0.19/main`. There is: `claude@kp/0.19/main`, `reviewer@kp/0.19/main`"
    );
    assert_eq!(refused("yuri"), "mail cannot be sent to `yuri`");
    assert_eq!(
        refused("claude@docs"),
        "`claude@docs` can mean several: `claude@kp/0.20/docs`, `claude@gadgets/docs`"
    );
    assert_eq!(
        refused("claude@kp/old"),
        "the workspace `kp/old` was removed, so nobody reads mail there"
    );
}
