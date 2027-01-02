//! Rows of lists.
use super::icon::{Glyph, quiet_icon};
use super::style::size::*;
use super::style::{FAST, clear, motion, pressed_bg, ring, selected_bg};
use super::text::{body, caption};
use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;
use std::rc::Rc;

/// A row of a list of places: an icon, a name and a trailing note.
pub fn nav_row(
    glyph: Glyph,
    name: impl Fn() -> SharedString + 'static,
    note: impl Fn() -> SharedString + 'static,
    selected: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> ButtonElement {
    let name = Rc::new(name);
    let named = name.clone();
    button()
        .selected(selected)
        .accessibility_label(move || named())
        .w_full()
        .h(px(CONTROL))
        .px_2()
        .gap_2()
        .flex_row()
        .items_center()
        .rounded(px(RADIUS))
        .transition_colors()
        .duration(motion(FAST))
        .ease_out()
        .bg(move || if selected() { selected_bg() } else { clear() })
        .hover(move |s| {
            s.bg(move || if selected() { selected_bg() } else { theme().foreground.opacity(0.08) })
        })
        .active(|s| s.bg(pressed_bg))
        .focus_visible(ring)
        .on_press(press)
        .child(quiet_icon(glyph))
        .child(body(move || name()).flex_1().min_w_0().truncate())
        .child(caption(note).flex_none())
}

/// A folder to choose, with the path that tells it from others of its name
/// and why it cannot be chosen, if so.
pub fn place_row(
    name: String,
    path: String,
    note: &'static str,
    press: impl Fn() + 'static,
) -> ButtonElement {
    button()
        .accessibility_label(name.clone())
        .accessibility_description(if note.is_empty() {
            path.clone()
        } else {
            format!("{note}、{path}")
        })
        .w_full()
        .h(px(ROW_TALL))
        .px_2()
        .gap_2()
        .flex_row()
        .items_center()
        .rounded(px(RADIUS))
        .transition_colors()
        .duration(motion(FAST))
        .ease_out()
        .bg(clear)
        .hover(|s| s.bg(|| theme().foreground.opacity(0.08)))
        .active(|s| s.bg(pressed_bg))
        .disabled_style(|s| s.opacity(0.5))
        // After a press of a key or a click: Enter takes the one with it.
        .focus(ring)
        .on_press(press)
        .child(quiet_icon(Glyph::Folder))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .child(body(name).truncate())
                .child(caption(path).truncate().text_overflow(nsh_core::EllipsizeMode::Middle)),
        )
        .children((!note.is_empty()).then(|| caption(note).flex_none()))
}
/// A line of a record: what became of a thing, when, why and where.
pub fn log_row(
    glyph: impl Fn() -> Glyph + 'static,
    name: impl Fn() -> SharedString + 'static,
    time: impl Fn() -> SharedString + 'static,
    what: impl Fn() -> SharedString + 'static,
    why: impl Fn() -> SharedString + Copy + 'static,
    place: impl Fn() -> SharedString + 'static,
) -> View {
    view()
        .flex_row()
        .gap_3()
        .px(px(INSET))
        .py_2()
        .border_b_1()
        .border_color(|| theme().border)
        .child(view().pt(px((LINE - ICON) / 2.)).child(dynamic(move || quiet_icon(glyph()))))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .child(
                    view()
                        .flex_row()
                        .gap_3()
                        .child(body(name).flex_1().min_w_0().truncate())
                        .child(caption(time).flex_none().tabular_nums()),
                )
                .child(caption(what).text_color(|| theme().foreground))
                .child(when(move || !why().is_empty(), move || caption(why)))
                .child(caption(place)),
        )
}
