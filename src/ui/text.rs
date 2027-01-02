//! Text, and names cut to fit.
use super::style::size::*;
use super::title;
use nsh_base::theme;
use nsh_core::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;

pub fn body(label: impl IntoReactive<SharedString>) -> Text {
    text(label).text_size(px(TEXT)).line_height(px(LINE)).text_color(|| theme().foreground)
}
pub fn caption(label: impl IntoReactive<SharedString>) -> Text {
    text(label).text_size(px(SMALL)).line_height(px(LINE)).text_color(|| theme().muted_foreground)
}
/// A name on `lines` lines of `width`. Where it is too long the cut leaves
/// its volume, or its end if it has none.
pub(super) fn name_text(
    name: impl Fn() -> SharedString + 'static,
    width: impl Fn() -> f32 + 'static,
    lines: u32,
) -> Text {
    body(move || -> SharedString {
        title::fit(name().as_str(), width(), lines as usize, char_width).into()
    })
    .number_of_lines(lines)
    .text_overflow(nsh_core::EllipsizeMode::Middle)
}
/// How wide a character of the body text is.
pub(super) fn char_width(c: char) -> f32 {
    thread_local! {
        static KNOWN: RefCell<HashMap<char, f32>> = RefCell::default();
    }
    KNOWN.with(|k| {
        *k.borrow_mut().entry(c).or_insert_with(|| {
            nsh_core::element::measure_text(
                &format!("{TEXT}px system-ui"),
                c.encode_utf8(&mut [0; 4]),
            )
            .0
        })
    })
}
pub fn heading(label: impl IntoReactive<SharedString>) -> Text {
    text(label)
        .role(AccessibilityRole::Header)
        .text_size(px(TITLE))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(|| theme().foreground)
}
