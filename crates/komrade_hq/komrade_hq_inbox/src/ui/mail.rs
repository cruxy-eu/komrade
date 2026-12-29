//! The card over the list, for the messages that wait for me and are of no session in it.

use gpui::{Div, FontWeight, div, prelude::*, px};
use komrade_hq_theme::Theme;

use super::tiles::{AROUND, BETWEEN_LINES, LINE, line, sign_icon};
use crate::mail::MailCard;
use crate::signs::Sign;
use crate::words;

/// It has two lines, as high as those of a tile.
pub(super) const HEIGHT: f32 = 2. * AROUND + 2. * LINE + BETWEEN_LINES;

/// It opens nothing: there is no place yet that has the messages.
pub(super) fn card(card: &MailCard, theme: &Theme) -> Div {
    div()
        .h(px(HEIGHT))
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(BETWEEN_LINES))
        .px(px(10.))
        .py(px(AROUND - 1.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.panel_2)
        .child(
            line(Some(sign_icon(Sign::Waits, theme)), theme).child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(theme.text_size)
                    .text_color(theme.text)
                    .font_weight(FontWeight::MEDIUM)
                    .child(words::mail(card)),
            ),
        )
        .child(line(None, theme).child(div().min_w_0().truncate().child(words::mail_from(card))))
}
