//! Buttons.
use super::icon::{Glyph, icon, icon_of};
use super::progress::spinning;
use super::style::size::*;
use super::style::{FAST, PRESS, clear, motion, ring, selected_bg};
use super::text::body;
use super::tip::{tip, with_keys};
use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;
use std::rc::Rc;

/// What all buttons of a control's height have in common.
fn pressable() -> ButtonElement {
    button()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .transition_all()
        .duration(motion(FAST))
        .ease_out()
        .active(|s| s.scale(PRESS))
        .disabled_style(|s| s.opacity(0.5))
        .focus_visible(ring)
}
/// One with room for an icon and a label.
fn labelled() -> ButtonElement {
    pressable().h(px(CONTROL)).px_3().gap_2().flex_row()
}
/// The cross in the corner of something, `size` wide, that takes it away.
pub(super) fn cross(
    label: impl Into<SharedString>,
    size: f32,
    glyph: f32,
    press: impl Fn() + 'static,
) -> ButtonElement {
    button()
        .accessibility_label(label.into())
        .size(px(size))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_INSET))
        .transition_colors()
        .duration(motion(FAST))
        .hover(|s| s.bg(|| theme().foreground.opacity(0.12)))
        .active(|s| s.scale(PRESS))
        .focus_visible(ring)
        .on_press(press)
        .child(icon_of(Glyph::Close, glyph, || theme().muted_foreground))
}
pub fn text_button(
    label: &'static str,
    glyph: Option<Glyph>,
    primary: bool,
    press: impl Fn() + 'static,
) -> ButtonElement {
    let ink = move || if primary { theme().primary_foreground } else { theme().foreground };
    labelled()
        .bg(move || if primary { theme().primary } else { theme().muted })
        .hover(move |s| {
            s.bg(move || {
                if primary {
                    theme().primary.opacity(0.88)
                } else {
                    theme().foreground.opacity(0.1)
                }
            })
        })
        .on_press(press)
        .children(glyph.map(|g| icon_of(g, ICON, ink)))
        .child(body(label).text_color(ink))
}
/// A button in the background's own color, off while there is nothing to do.
pub fn plain_button(
    label: &'static str,
    enabled: impl Fn() -> bool + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    labelled()
        .disabled(move || !enabled())
        .flex_none()
        .bg(clear)
        .hover(|s| s.bg(|| theme().foreground.opacity(0.08)))
        .on_press(press)
        .child(body(label))
}
/// A button that takes something away, off while there is nothing to take.
pub fn danger_button(
    label: &'static str,
    enabled: impl Fn() -> bool + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    let ink = || theme().destructive;
    labelled()
        .disabled(move || !enabled())
        .flex_none()
        .bg(|| theme().destructive.opacity(0.1))
        .hover(|s| s.bg(|| theme().destructive.opacity(0.18)))
        .on_press(press)
        .child(icon_of(Glyph::Trash, ICON, ink))
        .child(body(label).text_color(ink))
}
/// An icon button named `label`; its tip adds the `keys` that do the same.
pub struct Tool {
    pub label: Rc<dyn Fn() -> SharedString>,
    pub keys: Rc<dyn Fn() -> SharedString>,
    pub glyph: Rc<dyn Fn() -> Glyph>,
    /// A tool that stays on, and says so.
    pub selected: Option<Rc<dyn Fn() -> bool>>,
    /// At work: its icon gives way to one that turns.
    pub busy: Option<Rc<dyn Fn() -> bool>>,
}
impl Tool {
    pub fn new(label: &'static str, glyph: Glyph) -> Self {
        Self {
            label: Rc::new(move || label.into()),
            keys: Rc::new(SharedString::default),
            glyph: Rc::new(move || glyph),
            selected: None,
            busy: None,
        }
    }
    /// The star of something that is a favorite while `on`.
    pub fn favorite(on: impl Fn() -> bool + Clone + 'static) -> Self {
        let named = on.clone();
        Self {
            label: Rc::new(move || favorite_label(named()).into()),
            glyph: Rc::new(move || if on() { Glyph::Starred } else { Glyph::Star }),
            ..Self::new("", Glyph::Star)
        }
    }
    pub fn keys(self, keys: impl Fn() -> SharedString + 'static) -> Self {
        Self { keys: Rc::new(keys), ..self }
    }
}
pub fn tool(t: Tool, press: impl Fn() + 'static) -> ButtonElement {
    let Tool { label, keys, glyph, selected, busy } = t;
    let named = label.clone();
    let on = Rc::new(move || selected.as_ref().is_some_and(|s| s()));
    let (on1, on2) = (on.clone(), on.clone());
    pressable()
        .selected(move || on())
        .accessibility_label(move || named())
        .tooltip(tip(move || with_keys(label(), keys())))
        .size(px(CONTROL))
        .flex_none()
        .bg(move || if on1() { selected_bg() } else { clear() })
        .hover(move |s| {
            let on = on2.clone();
            s.bg(move || if on() { selected_bg() } else { theme().foreground.opacity(0.08) })
        })
        .on_press(press)
        .child(dynamic(move || {
            if busy.as_ref().is_some_and(|b| b()) {
                spinning(|| true).into_element()
            } else {
                icon(glyph()).into_element()
            }
        }))
}
/// What pressing the star does.
pub fn favorite_label(on: bool) -> &'static str {
    if on { "お気に入りから外す" } else { "お気に入りに追加" }
}
