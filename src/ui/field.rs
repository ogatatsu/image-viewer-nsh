//! What a value is chosen or written in.
use super::after_focus;
use super::button::cross;
use super::icon::{Glyph, icon_of, quiet_icon};
use super::style::size::*;
use super::style::{FAST, PRESS, clear, motion, ring};
use super::text::{body, caption};
use super::tip::tip;
use nsh_base::{SliderValue, radio, radio_group, slider, theme};
use nsh_core::element::AdaptiveColor;
use nsh_core::geometry::Axis;
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use std::rc::Rc;

/// A small exclusive choice, drawn as one silhouette with the chosen option
/// raised.
pub fn segmented<T: Copy + PartialEq + 'static>(
    label: &'static str,
    options: &'static [(T, &'static str)],
    value: impl Fn() -> T + Copy + 'static,
    change: impl Fn(T) + Copy + 'static,
) -> impl IntoElement {
    radio_group()
        .axis(Axis::Horizontal)
        .accessibility_label(label)
        .flex_row()
        .flex_none()
        .p(px(2.))
        .rounded(px(RADIUS))
        .bg(|| theme().muted)
        .children(options.iter().map(move |&(option, name)| {
            let on = move || value() == option;
            radio()
                .checked(on)
                .on_change(move |_: &bool| change(option))
                .h(px(CONTROL - 4.))
                .px_2()
                .justify_center()
                .rounded(px(RADIUS_INSET))
                .transition_all()
                .duration(motion(FAST))
                .ease_out()
                .bg(move || if on() { theme().background } else { clear() })
                .hover(move |s| {
                    s.bg(move || theme().background.opacity(if on() { 1. } else { 0.5 }))
                })
                .active(|s| s.scale(PRESS))
                .focus_visible(ring)
                .child(caption(name).text_color(move || {
                    if on() { theme().foreground } else { theme().muted_foreground }
                }))
        }))
}

/// The slider through a book's pages, from the first, running the way it is
/// read. `change` hears of the page and whether the pointer drags to it: a key
/// or a screen reader goes one page on or back.
pub fn page_slider(
    value: impl Fn() -> f64 + 'static,
    max: impl Fn() -> f64 + 'static,
    rtl: impl Fn() -> bool + 'static,
    change: impl Fn(f64, bool) + 'static,
) -> impl IntoElement {
    let dragging = stored(false);
    view()
        .flex_1()
        .min_w(px(80.))
        .on_touch(move |e: &nsh_core::TouchEvent| {
            dragging.replace(matches!(
                e.phase,
                nsh_core::TouchPhase::Start | nsh_core::TouchPhase::Move
            ));
        })
        .direction(move || if rtl() { LayoutDirection::Rtl } else { LayoutDirection::Ltr })
        .child(
            slider()
                .accessibility_label("ページ")
                .value(move || Some(SliderValue::Single(value())))
                .min(1.)
                .max(max)
                .on_change(move |v: &SliderValue| {
                    if let SliderValue::Single(v) = v {
                        change(*v, dragging.get())
                    }
                })
                .w_full()
                .track_style(|s| s.h(px(CONTROL)).justify_center())
                .indicator_style(|s| {
                    s.h(px(4.))
                        .rounded_full()
                        .transition_colors()
                        .duration(motion(FAST))
                        .bg(|| theme().foreground.opacity(0.18))
                        .group_hover(|s| s.bg(|| theme().foreground.opacity(0.3)))
                })
                .range_style(|s| s.rounded_full().bg(|| theme().primary))
                .thumb_style(|s| {
                    s.size(px(14.))
                        .rounded_full()
                        .bg(|| theme().background)
                        .border(px(2.))
                        .border_color(|| theme().primary)
                })
                // The thumb's own style has no word for its states.
                .render_thumb(|_| {
                    view()
                        .absolute()
                        .inset_0()
                        .rounded_full()
                        .group_focus_visible(|s| ring(s).outline_offset(px(3.)))
                        .child(
                            view()
                                .absolute()
                                .inset(px(-HALO))
                                .rounded_full()
                                .bg(clear)
                                .transition_colors()
                                .duration(motion(FAST))
                                .group_hover(|s| s.bg(|| theme().foreground.opacity(0.1)))
                                .group_active(|s| s.bg(|| theme().foreground.opacity(0.2))),
                        )
                }),
        )
}

/// A search field with its icon, and a button to clear it once there is text.
/// `down` leaves it for what it found; so does Escape, which clears it.
pub fn search(
    label: &'static str,
    handle: &ElementRef,
    value: Signal<String>,
    down: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    let field = *handle;
    // On Windows a field of one line tells nobody of the arrows: they are
    // bound while it has the focus.
    let typing = signal(false);
    field.on_focus_in(move || typing.set(true));
    field.on_focus_out(move || typing.set(false));
    effect(move || {
        if typing.get() {
            let options = KeyOptions { when: When::Always, ..Default::default() };
            on_key_with("down", options, move |_| down())
        }
    });
    view()
        .w(px(SEARCH))
        .flex_shrink(1.)
        .min_w(px(120.))
        .child(
            nsh_core::element::input()
                .element_ref(handle)
                .label(label)
                .value(move || value.get())
                .on_change(move |v: &str| value.set(v.to_owned()))
                .on_key_press(move |key: &str| {
                    if key == "Escape" {
                        value.set(String::new());
                        // Once the field has let go of the focus.
                        after_focus(down)
                    }
                })
                .placeholder(label)
                .auto_correct(false)
                .placeholder_color(|| color(theme().muted_foreground))
                .w_full()
                .h(px(CONTROL))
                .pl(px(ICON + 14.))
                .pr(px(CONTROL))
                .text_size(px(TEXT))
                .text_color(|| theme().foreground)
                .bg(|| theme().background)
                .rounded(px(RADIUS))
                .border_1()
                .border_color(|| theme().input)
                .transition_colors()
                .duration(motion(FAST))
                .focus(|s| s.border_color(|| theme().ring)),
        )
        .child(
            view()
                .absolute()
                .left(px(8.))
                .top(px((CONTROL - ICON) / 2.))
                .pointer_events(nsh_core::PointerEvents::None)
                .child(quiet_icon(Glyph::Search)),
        )
        .child(when(
            move || value.with(|v| !v.is_empty()),
            move || {
                let clear = move || {
                    value.set(String::new());
                    field.focus()
                };
                cross("入力を消す", 20., 14., clear)
                    .tooltip(tip(|| "入力を消す（Esc）".into()))
                    .absolute()
                    .right(px(4.))
                    .top(px((CONTROL - 20.) / 2.))
            },
        ))
}

/// A field for a file's name under its label, all of it chosen at first, with
/// the end of the name that stays after it. `edited` hears of each change,
/// `submit` of Enter.
pub fn name_field(
    label: &'static str,
    suffix: String,
    value: Signal<String>,
    held: impl Fn() -> bool + 'static,
    wrong: impl Fn() -> bool + 'static,
    edited: impl Fn() + 'static,
    submit: impl Fn() + 'static,
) -> impl IntoElement {
    let field = element_ref();
    // On Windows a field that has the focus as it comes does not choose its
    // text by itself.
    let all = value.with_untracked(|v| v.encode_utf16().count()) as u32;
    after_focus(move || {
        field.focus();
        field.set_selection(0, all)
    });
    let edge = move |other: AdaptiveColor| if wrong() { theme().destructive } else { other };
    let edge = Rc::new(edge);
    let focused = edge.clone();
    // The end is no part of the label a screen reader has for the field.
    let spoken = if suffix.is_empty() {
        label.to_owned()
    } else {
        format!("{label}（{suffix} は変わりません）")
    };
    view().gap_1().child(caption(label).accessibility_elements_hidden(true)).child(
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(
                nsh_core::element::input()
                    .element_ref(&field)
                    .label(spoken)
                    .test_id("name")
                    .auto_focus(true)
                    // A name that cannot be is written on.
                    .submit_behavior(nsh_core::SubmitBehavior::Submit)
                    .value(move || value.get())
                    .readonly(held)
                    .on_change(move |v: &str| {
                        if value.with_untracked(|was| was != v) {
                            edited();
                            value.set(v.to_owned())
                        }
                    })
                    .on_submit(move |_: &str| submit())
                    .auto_correct(false)
                    .flex_1()
                    .min_w_0()
                    .h(px(CONTROL))
                    .px_2()
                    .text_size(px(TEXT))
                    .text_color(|| theme().foreground)
                    .bg(|| theme().background)
                    .rounded(px(RADIUS))
                    .border_1()
                    .border_color(move || edge(theme().input))
                    .transition_colors()
                    .duration(motion(FAST))
                    .focus(move |s| s.border_color(move || focused(theme().ring))),
            )
            .children((!suffix.is_empty()).then(|| body(suffix).flex_none())),
    )
}
/// Why what is in a field cannot be, under it.
pub fn field_error(why: &'static str) -> View {
    view()
        .flex_row()
        .gap_2()
        .child(
            view()
                .pt(px((LINE - ICON) / 2.))
                .child(icon_of(Glyph::Alert, ICON, || theme().destructive)),
        )
        .child(
            caption(why)
                .text_color(|| theme().destructive)
                .flex_1()
                .min_w_0()
                .accessibility_live_region(|| nsh_core::LiveRegion::Polite),
        )
}
