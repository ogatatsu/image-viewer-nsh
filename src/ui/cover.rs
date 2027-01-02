//! A cover on the shelf.
use super::button::favorite_label;
use super::icon::{Glyph, icon_of};
use super::style::{FAST, MEDIUM, PRESS, favorite_ink, mark_bg, motion, on_mark, opened_bg, ring, unmarked};
use super::style::size::*;
use super::text::{caption, name_text};
use super::tip::{tip, with_keys};
use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;
use std::rc::Rc;

/// A cover on the shelf, by what its cell shows now.
pub struct Cover {
    pub title: Rc<dyn Fn() -> SharedString>,
    pub picture: Rc<dyn Fn() -> Option<String>>,
    /// The picture could not be made.
    pub failed: Rc<dyn Fn() -> bool>,
    /// Whether it is chosen, while books are being chosen.
    pub chosen: Rc<dyn Fn() -> Option<bool>>,
    /// Whether a tab has it.
    pub opened: Rc<dyn Fn() -> bool>,
    pub favorite: Rc<dyn Fn() -> bool>,
    pub flip_favorite: Rc<dyn Fn()>,
    pub favorite_keys: Rc<dyn Fn() -> SharedString>,
    pub width: Memo<f32>,
    /// The grid's one stop of the keyboard focus.
    pub stop: Rc<dyn Fn() -> bool>,
}
pub fn cover(c: Cover, handle: &ElementRef) -> View {
    let Cover {
        title,
        picture,
        failed,
        chosen,
        opened,
        favorite,
        flip_favorite,
        favorite_keys,
        width,
        stop,
    } = c;
    let spoken = opened.clone();
    let (c1, c2) = (chosen.clone(), chosen.clone());
    let named = title.clone();
    // A view rather than a button: a press says the keys held with it.
    view()
        .role(AccessibilityRole::Button)
        .element_ref(handle)
        .group()
        .focusable(move || stop())
        .label(move || named())
        .accessibility_description(move || SharedString::from(if spoken() { OPENED } else { "" }))
        .accessibility_state(move || nsh_core::AccessibilityState {
            selected: c1() == Some(true),
            ..Default::default()
        })
        .w(move || px(width.get()))
        .gap(px(COVER_GAP))
        .transition_transform()
        .duration(motion(FAST))
        .ease_out()
        .active(|s| s.scale(PRESS))
        // After a click too: it says which book the keys act on.
        .focus(|s| {
            ring(s)
                .outline_offset(px(4.))
                .outline_color(|| theme().foreground)
                .rounded(px(RADIUS))
        })
        .child(
            view()
                .w_full()
                .h(move || px(width.get() * COVER_RATIO))
                .rounded(px(RADIUS))
                .overflow_hidden()
                .border_1()
                .border_color(|| theme().border)
                .bg(|| theme().muted)
                .items_center()
                .justify_center()
                .child(dynamic(move || {
                    let glyph = if failed() { Glyph::Alert } else { Glyph::Book };
                    icon_of(glyph, 24., || theme().muted_foreground.opacity(0.6))
                }))
                .child(dynamic(move || {
                    picture().map(|file| {
                        image(file)
                            .absolute()
                            .inset_0()
                            .object_fit(ResizeMode::Cover)
                            .fade_duration(motion(MEDIUM))
                    })
                }))
                // Hovering lifts the cover a step, whatever its colors.
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .bg(|| theme().foreground)
                        .opacity(0.)
                        .transition_opacity()
                        .duration(motion(FAST))
                        .group_hover(|s| s.opacity(0.1)),
                )
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .rounded(px(RADIUS))
                        .border(px(MARK))
                        .border_color(mark_bg)
                        .opacity(move || if c2() == Some(true) { 1f32 } else { 0. })
                        .transition_opacity()
                        .duration(motion(FAST)),
                )
                .child(star(favorite, chosen.clone(), flip_favorite, favorite_keys))
                .child(choice(chosen))
                .child(when(move || opened(), opened_badge)),
        )
        .child(
            view()
                .h(px(CELL_TEXT))
                .w_full()
                .child(name_text(move || title(), move || width.get(), 2)),
        )
}

const OPENED: &str = "開いています";
/// Says on a cover that a tab has the book, in the corner the star and the
/// mark of a chosen one leave free.
fn opened_badge() -> View {
    view()
        .absolute()
        .bottom(px(8.))
        .left(px(8.))
        .h(px(CHOICE))
        .px_2()
        .gap_1()
        .flex_row()
        .items_center()
        .rounded(px(CHOICE / 2.))
        .bg(opened_bg)
        // The pointer is for the cover, and the cover says it aloud.
        .pointer_events(nsh_core::PointerEvents::None)
        .accessibility_elements_hidden(true)
        .child(icon_of(Glyph::Book, 14., on_mark))
        .child(caption(OPENED).text_color(on_mark))
}

/// The star in a cover's corner: always there on a favorite, and under the
/// pointer on the others. While books are chosen it only shows.
fn star(
    on: Rc<dyn Fn() -> bool>,
    chosen: Rc<dyn Fn() -> Option<bool>>,
    flip: Rc<dyn Fn()>,
    keys: Rc<dyn Fn() -> SharedString>,
) -> ButtonElement {
    let choosing = Rc::new(move || chosen().is_some());
    let (on1, on2, on3) = (on.clone(), on.clone(), on.clone());
    let (c1, c2) = (choosing.clone(), choosing);
    let label = move || SharedString::from(favorite_label(on()));
    let named = label.clone();
    button()
        // The grid is one stop of Tab: a key does this on a cover.
        .focusable(false)
        .accessibility_label(named)
        .tooltip(tip(move || with_keys(label(), keys())))
        .absolute()
        .top(px(8.))
        .right(px(8.))
        .size(px(CHOICE))
        .rounded(px(CHOICE / 2.))
        .items_center()
        .justify_center()
        .bg(|| theme().background)
        .pointer_events(move || {
            if c1() { nsh_core::PointerEvents::None } else { nsh_core::PointerEvents::Auto }
        })
        .opacity(move || if on1() { 1f32 } else { 0. })
        .group_hover(move |s| {
            s.opacity(move || if on2() || !c2() { 1f32 } else { 0. })
        })
        .transition_all()
        .duration(motion(FAST))
        .ease_out()
        .active(|s| s.scale(PRESS))
        .on_press(move || flip())
        .child(dynamic(move || {
            if on3() {
                icon_of(Glyph::Starred, 14., favorite_ink)
            } else {
                icon_of(Glyph::Star, 14., || theme().muted_foreground)
            }
        }))
}

/// The mark in a cover's corner that says whether it is chosen.
fn choice(chosen: Rc<dyn Fn() -> Option<bool>>) -> View {
    let (on, shown) = (chosen.clone(), chosen.clone());
    let tick = move || if chosen() == Some(true) { 1f32 } else { 0. };
    view()
        .absolute()
        .top(px(8.))
        .left(px(8.))
        .size(px(CHOICE))
        .rounded(px(CHOICE / 2.))
        .items_center()
        .justify_center()
        .border(px(MARK))
        .border_color(move || if on() == Some(true) { mark_bg() } else { unmarked() })
        .bg(on_mark)
        .opacity(move || if shown().is_some() { 1f32 } else { 0. })
        .transition_all()
        .duration(motion(FAST))
        .child(
            view()
                .absolute()
                .inset_0()
                .rounded(px(CHOICE / 2.))
                .items_center()
                .justify_center()
                .bg(mark_bg)
                .opacity(tick)
                .transition_opacity()
                .duration(motion(FAST))
                .child(icon_of(Glyph::Check, 14., on_mark)),
        )
}
