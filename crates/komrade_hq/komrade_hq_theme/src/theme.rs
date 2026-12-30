//! The look of the window: every colour of the mockup `docs/specs/pr-review-v2.html` as a named token, and its fonts.
//!
//! An element names a token, and never a colour of its own.

use gpui::{App, Global, Hsla, Pixels, Rgba, SharedString, px, rgb, rgba};
use gpui_component::{Theme as ComponentTheme, ThemeMode};

/// The font of the mockup for words, and what stands in for it where it is not installed.
const SANS: [&str; 2] = ["Inter", ".SystemUIFont"];

/// The fonts of the mockup for code and for names, the first that is installed.
const MONO: [&str; 3] = ["JetBrains Mono", "SF Mono", "Menlo"];

/// The colours and the fonts of the window, in the names of the mockup.
#[derive(Debug, Clone)]
pub struct Theme {
    /// Behind the code.
    pub bg: Hsla,
    /// The list, the title bar and the files at the side.
    pub panel: Hsla,
    /// The header of a group, and a key cap.
    pub panel_2: Hsla,
    /// A control under the pointer, and a session.
    pub raised: Hsla,
    /// A row under the pointer.
    pub hover: Hsla,
    /// The selected row.
    pub select: Hsla,
    /// What floats over the window: the command palette.
    pub overlay: Hsla,
    /// What floats over the code and over what floats there: the ring of the stamps, also over their list.
    pub on_top: Hsla,
    /// The overview, which slides over the code.
    pub slide_over: Hsla,
    /// What dims the window under an overlay.
    pub scrim: Hsla,
    /// A line between two parts.
    pub line: Hsla,
    /// The border of a control, and the lines of a tree.
    pub line_2: Hsla,
    pub text: Hsla,
    pub text_2: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    /// Words in the accent: how much is new.
    pub accent_text: Hsla,
    pub accent_soft: Hsla,
    pub green: Hsla,
    pub green_soft: Hsla,
    pub red: Hsla,
    pub red_soft: Hsla,
    pub orange: Hsla,
    pub orange_soft: Hsla,
    pub yellow: Hsla,
    /// What asked me a question.
    pub blue: Hsla,
    /// The ring around an agent that works, behind its part that turns.
    pub ring: Hsla,
    pub purple: Hsla,
    pub purple_soft: Hsla,
    /// Behind an added line of a diff.
    pub added_line: Hsla,
    /// Behind a removed line of a diff.
    pub removed_line: Hsla,
    /// The stripes on the side of a row that has no line, in a diff of two columns.
    pub empty_line: Hsla,
    /// Behind the code I selected: the accent, see-through, so the tint of an added or removed line shows under it.
    pub selected_code: Hsla,
    /// The colours that a program in a terminal names by a number: black, red, green, yellow, blue, magenta, cyan and
    /// white, and then the bright one of each. What the mockup of the main screen draws in a session has its colour.
    pub terminal: [Hsla; 16],
    pub syntax_keyword: Hsla,
    pub syntax_type: Hsla,
    pub syntax_string: Hsla,
    pub syntax_function: Hsla,
    pub syntax_comment: Hsla,
    pub sans: SharedString,
    pub mono: SharedString,
    /// The size of words.
    pub text_size: Pixels,
    /// The size of what stands next to words: a count, a hint, a number.
    pub small_size: Pixels,
    /// The size of what is said under the breath: a session, a badge, a source.
    pub fine_size: Pixels,
    /// The size of code.
    pub code_size: Pixels,
}

impl Global for Theme {}

impl Theme {
    /// The look of the mockup, with the first of its fonts that `installed` names.
    pub fn of_the_mockup(installed: &[String]) -> Self {
        let first_installed = |families: &[&'static str]| -> SharedString {
            families
                .iter()
                .find(|family| {
                    family.starts_with('.') || installed.iter().any(|name| name == *family)
                })
                .or(families.last())
                .copied()
                .unwrap_or(".SystemUIFont")
                .into()
        };
        Self {
            bg: solid(0x0e0e10),
            panel: solid(0x121214),
            panel_2: solid(0x17171a),
            raised: solid(0x1c1c20),
            hover: solid(0x1f2024),
            select: solid(0x24252b),
            overlay: solid(0x19191d),
            on_top: solid(0x222328),
            slide_over: solid(0x151518),
            scrim: see_through(0x05050759),
            line: solid(0x232428),
            line_2: solid(0x2c2d33),
            text: solid(0xe6e6e9),
            text_2: solid(0xb4b5bb),
            muted: solid(0x7d7f87),
            faint: solid(0x55575e),
            accent: solid(0x6e79d6),
            accent_text: solid(0x929bea),
            accent_soft: see_through(0x6e79d629),
            green: solid(0x4cb782),
            green_soft: see_through(0x4cb78224),
            red: solid(0xeb5757),
            red_soft: see_through(0xeb575724),
            orange: solid(0xf2994a),
            orange_soft: see_through(0xf2994a24),
            yellow: solid(0xf2c94c),
            blue: solid(0x82aaff),
            ring: solid(0x46474f),
            purple: solid(0xa26ef0),
            purple_soft: see_through(0xa26ef024),
            added_line: see_through(0x4cb78217),
            removed_line: see_through(0xeb575717),
            empty_line: see_through(0xffffff05),
            selected_code: see_through(0x6e79d659),
            terminal: [
                0x2c2d33, 0xeb5757, 0x4cb782, 0xf2c94c, 0x6e79d6, 0xa26ef0, 0x56b6c2, 0xb4b5bb,
                0x85878f, 0xff7b7b, 0x6fd3a0, 0xffdb70, 0x929bea, 0xc099f5, 0x7fd1dc, 0xe6e6e9,
            ]
            .map(solid),
            syntax_keyword: solid(0xc792ea),
            syntax_type: solid(0x82aaff),
            syntax_string: solid(0xc3e88d),
            syntax_function: solid(0xffcb6b),
            syntax_comment: solid(0x636a78),
            sans: first_installed(&SANS),
            mono: first_installed(&MONO),
            text_size: px(13.),
            small_size: px(12.),
            fine_size: px(11.5),
            code_size: px(12.),
        }
    }

    /// The look of the window.
    pub fn of(cx: &App) -> &Self {
        cx.global::<Self>()
    }
}

fn solid(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// A colour with its alpha as the last two digits.
fn see_through(hex: u32) -> Hsla {
    let colour: Rgba = rgba(hex);
    colour.into()
}

/// Sets the look of the window, and gives the components of `gpui-component` the same colours and fonts.
pub fn init(cx: &mut App) {
    let theme = Theme::of_the_mockup(&cx.text_system().all_font_names());
    ComponentTheme::change(ThemeMode::Dark, None, cx);
    ComponentTheme::update(cx, |components| {
        components.font_family = theme.sans.clone();
        components.mono_font_family = theme.mono.clone();
        components.font_size = theme.text_size;
        components.mono_font_size = theme.small_size;
        components.colors.background = theme.bg;
        components.colors.foreground = theme.text;
        components.colors.border = theme.line_2;
        components.colors.input = theme.line_2;
        components.colors.muted = theme.raised;
        components.colors.muted_foreground = theme.muted;
        components.colors.primary = theme.accent;
        components.colors.accent = theme.select;
        components.colors.accent_foreground = theme.text;
        components.colors.ring = theme.accent;
        components.colors.caret = theme.accent;
        components.colors.selection = theme.accent_soft;
        components.colors.popover = theme.overlay;
        components.colors.popover_foreground = theme.text;
        components.colors.title_bar = theme.panel;
        components.colors.title_bar_border = theme.line;
        components.colors.scrollbar = theme.panel;
        components.colors.scrollbar_thumb = theme.line_2;
        components.colors.scrollbar_thumb_hover = theme.faint;
    });
    cx.set_global(theme);
}
