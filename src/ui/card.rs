//! What is said over the window without a question.
use super::style::size::*;
use super::style::{FAST, MEDIUM, clear, motion, pressed_bg, surface};
use super::text::{body, caption, char_width, name_text};
use nsh_base::{button, theme};
use nsh_core::prelude::*;

/// Where cards show over the window, clear of the bar a book has there.
pub fn corner(over_bar: impl Fn() -> bool + 'static) -> View {
    view()
        .absolute()
        .right(px(INSET))
        .bottom(move || px(if over_bar() { BAR + INSET } else { INSET }))
        .w(px(CARD))
        .pointer_events(nsh_core::PointerEvents::BoxNone)
        .gap_2()
}
/// Something said over the window without a question. `spoken` is read out
/// as it shows; it fades while `leaving`.
pub fn card(
    leaving: impl Fn() -> bool + 'static,
    spoken: Option<String>,
) -> nsh_base::ToastElement {
    use nsh_base::ToastTransitionStatus as Status;
    surface(nsh_base::toast())
        .role(Some(AccessibilityRole::Status))
        .accessibility_label(spoken.map(SharedString::from))
        .swipe_direction(None)
        .transition_status(move || if leaving() { Status::Ending } else { Status::Starting })
        .starting_class(Some("opacity-0 translate-y-2".into()))
        .ending_class(Some("opacity-0".into()))
        .transition_all()
        .duration(motion(MEDIUM))
        .ease_out()
        .w_full()
        .px(px(INSET))
        .py_2()
        .gap_1()
}
/// What a card says, with its buttons at the end.
pub fn card_row() -> View {
    view().flex_row().items_center().gap_2().min_h(px(CONTROL))
}
/// What lies past the end of what is on screen, low in its middle: its kind
/// and name, and how to get there. A press goes there too.
pub fn offer(
    kind: &'static str,
    name: String,
    how: &'static str,
    press: impl Fn() + 'static,
    over: impl Fn(bool) + Copy + 'static,
) -> View {
    let spoken = format!("{kind}: {name}。{how}");
    let label = format!("{kind}: ");
    let room = CARD - 2. * INSET - label.chars().map(char_width).sum::<f32>() - 4.;
    low(card(|| false, Some(spoken)).p_0().overflow_hidden().child(
        button()
            // The keys that turn the pages go there: it is no stop of Tab.
            .focusable(false)
            .accessibility_label(format!("{kind}を開く"))
            .w_full()
            .px(px(INSET))
            .py_2()
            .transition_colors()
            .duration(motion(FAST))
            .ease_out()
            .bg(clear)
            .hover(|s| s.bg(|| theme().foreground.opacity(0.08)))
            .active(|s| s.bg(pressed_bg))
            .on_press(press)
            .on_mouse_enter(move |_: &MouseEvent| over(true))
            .on_mouse_leave(move |_: &MouseEvent| over(false))
            .child(
                view().flex_row().child(body(label).flex_none()).child(
                    name_text(move || name.clone().into(), move || room, 1).flex_1().min_w_0(),
                ),
            )
            .child(caption(how)),
    ))
}
/// The same where nothing lies past the end.
pub fn no_more(text: &'static str) -> View {
    // As wide as what it says, with its border.
    let width = text.chars().map(char_width).sum::<f32>().ceil() + 2. * INSET + 4.;
    low(card(|| false, Some(text.into()))
        .max_w(px(width))
        .self_center()
        .child(body(text).text_center()))
}
fn low(card: impl IntoElement) -> View {
    view()
        .absolute()
        .left(px(INSET))
        .right(px(INSET))
        .bottom(px(BAR + INSET))
        .items_center()
        .pointer_events(nsh_core::PointerEvents::BoxNone)
        .child(view().w_full().max_w(px(CARD)).child(card))
}
