//! What says that something takes a while.
use super::icon::{Glyph, quiet_icon};
use super::style::{FAST, motion};
use super::text::caption;
use nsh_base::theme;
use nsh_core::prelude::*;

/// Something that takes a while, of unknown length.
pub fn spinner(label: &'static str) -> impl IntoElement {
    view()
        .role(AccessibilityRole::Progressbar)
        .label(label)
        .items_center()
        .gap_2()
        .child(spinning(|| true))
        .child(caption(label))
}
/// The refresh icon, turning while `on`.
pub fn spinning(on: impl Fn() -> bool + 'static) -> impl IntoElement {
    dynamic(move || {
        let icon = quiet_icon(Glyph::Refresh);
        if on() && !reduce_motion() { icon.animate_spin() } else { icon }
    })
}
/// How far something is, from 0 to 100.
pub fn progress(label: &'static str, value: impl Fn() -> f32 + 'static) -> impl IntoElement {
    nsh_base::progress()
        .accessibility_label(Some(label.into()))
        .value(value)
        .py_1()
        .track_style(|s| {
            s.h(px(4.)).rounded_full().overflow_hidden().bg(|| theme().foreground.opacity(0.18))
        })
        .indicator_style(|s| {
            s.h(px(4.))
                .rounded_full()
                .bg(|| theme().primary)
                .transition_all()
                .duration(motion(FAST))
        })
}
