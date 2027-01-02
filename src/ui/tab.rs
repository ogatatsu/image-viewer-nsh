//! The tabs of the strip.
use super::button::cross;
use super::icon::{Glyph, quiet_icon};
use super::style::size::*;
use super::style::{FAST, clear, motion, pressed_bg, ring, selected_bg};
use super::text::name_text;
use super::tip::tip;
use nsh_base::theme;
use nsh_core::prelude::*;
use std::rc::Rc;

/// Those that say something, with `gap` between them.
fn joined(parts: &[SharedString], gap: &str) -> SharedString {
    let parts: Vec<&str> =
        parts.iter().map(|p| p.as_ref()).filter(|p: &&str| !p.is_empty()).collect();
    parts.join(gap).into()
}
/// What tells a tab from the others.
#[derive(Clone)]
pub struct Face {
    pub glyph: Glyph,
    pub name: Rc<dyn Fn() -> SharedString>,
    /// The folder it is about, for the tip; may be empty.
    pub place: Rc<dyn Fn() -> SharedString>,
    /// The page it is at, where another tab has the same book, or nothing.
    pub page: Rc<dyn Fn() -> SharedString>,
    /// Another has the same name: the place is read out too.
    pub alike: Rc<dyn Fn() -> bool>,
}
/// A tab of the strip. It takes the strip's whole height, so that the pointer
/// finds it at the very top of the screen; what is drawn is inside. `close` is
/// `None` for one that stays. The strip says how wide it is.
pub fn strip_tab(
    face: Face,
    selected: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
    close: Option<Rc<dyn Fn()>>,
    close_keys: impl Fn() -> SharedString + 'static,
    width: impl Fn() -> f32 + Clone + 'static,
) -> impl IntoElement {
    let Face { glyph, name, place, page, alike } = face;
    let (shown, tipped, at, on) = (name.clone(), name.clone(), place.clone(), page.clone());
    let tipped = move || joined(&[tipped(), at(), on()], "\n");
    let fixed = close.is_none();
    let room = width.clone();
    let middle = close.clone();
    let spoken = move || -> SharedString {
        let (keys, at) = (close_keys(), if alike() { place() } else { "".into() });
        let keys = if fixed || keys.is_empty() {
            "".into()
        } else {
            format!("{keys} で閉じます").into()
        };
        joined(&[at, page(), keys], "、")
    };
    let pill = view()
        .w_full()
        .h(px(CONTROL))
        .pl_2()
        .pr(px(if fixed { 12. } else { 4. }))
        .gap_2()
        .flex_row()
        .items_center()
        .rounded(px(RADIUS))
        .transition_colors()
        .duration(motion(FAST))
        .ease_out()
        .bg(move || if selected() { selected_bg() } else { clear() })
        .group_hover(move |s| {
            s.bg(move || if selected() { selected_bg() } else { theme().foreground.opacity(0.08) })
        })
        .group_active(|s| s.bg(pressed_bg))
        .group_focus_visible(ring)
        .child(quiet_icon(glyph))
        .child(name_text(move || shown(), move || room() - TAB_REST, 1).flex_1().min_w_0());
    let t = nsh_base::tab()
        .selected(selected)
        .group()
        .accessibility_label(move || name())
        .accessibility_description(spoken)
        .tooltip(tip(tipped))
        .on_press(move |_: &()| press())
        .on_mouse_up(move |e: &MouseEvent| {
            if let (Some(nsh_core::MouseButton::Middle), Some(close)) = (e.button, &middle) {
                close()
            }
        })
        .h(px(BAR))
        .flex_none()
        .w(move || px(width()))
        .px(px(2.))
        .justify_center();
    match close {
        None => t.child(pill),
        Some(close) => t.child(pill.child(cross("タブを閉じる", 20., 14., move || close()))),
    }
}
