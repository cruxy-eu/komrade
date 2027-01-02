//! The way to delete a question for good, and what I am asked before.

use gpui::{Div, div, prelude::*, px, transparent_black};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::kbd;

use super::Run;
use super::question::button;
use crate::deleting::{Deletion, DeletionAnswer};
use crate::state::QuestionsCommand;
use crate::words;

pub(super) fn delete(deletion: &Deletion, theme: &Theme, run: &Run) -> Option<Div> {
    let line = || div().flex().flex_wrap().items_center().gap(px(12.));
    let quiet = |says: &'static str| div().text_color(theme.muted).child(says);
    let offer = || {
        let delete = button("delete", QuestionsCommand::Delete, theme, run);
        delete.child(words::DELETE).child(kbd("⌫", theme))
    };
    match deletion {
        Deletion::NotOffered => None,
        Deletion::Offered => Some(line().child(offer())),
        Deletion::IsAsked { at } => {
            let (keep_is, agree_is) = match at {
                DeletionAnswer::KeepIt => (theme.accent, transparent_black()),
                DeletionAnswer::DeleteForGood => (transparent_black(), theme.accent),
            };
            let agree = button(
                "delete-for-good",
                QuestionsCommand::DeleteForGood,
                theme,
                run,
            );
            let agree = agree
                .border_2()
                .border_color(agree_is)
                .text_color(theme.red)
                .child(words::DELETE_FOR_GOOD);
            let keep = button("keep-it", QuestionsCommand::KeepIt, theme, run);
            let keep = keep.border_2().border_color(keep_is);
            let keep = keep.child(words::KEEP_IT).child(kbd("esc", theme));
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(9.))
                    .child(quiet(words::IS_DELETED_FOR_GOOD))
                    .child(line().child(keep).child(agree)),
            )
        }
        Deletion::OnItsWay => Some(line().child(quiet(words::IS_BEING_DELETED))),
        Deletion::NotDeleted { reason } => {
            let says = words::was_not_deleted(reason);
            let says = div().text_color(theme.orange).child(says);
            Some(line().child(offer()).child(says))
        }
    }
}
