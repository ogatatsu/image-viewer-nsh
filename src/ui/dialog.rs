//! Dialogs over the window.
use super::button::{Tool, tool};
use super::icon::Glyph;
use super::panel::bar;
use super::style::{clear, scrim, surface};
use super::style::size::*;
use super::text::heading;
use nsh_base::theme;
use nsh_core::prelude::*;

/// A dialog over the window: a title, contents that scroll and a bar.
pub fn dialog(
    title: &'static str,
    close: impl Fn() + Copy + 'static,
    content: impl IntoElement,
    bar: impl IntoElement,
) -> impl IntoElement {
    let content = scroll().flex_1().child(view().px(px(INSET)).py_4().child(content));
    framed(title.into(), close, DIALOG, true, content, bar)
}
/// The same for contents that scroll by themselves, such as a list.
pub fn list_dialog(
    title: &'static str,
    close: impl Fn() + Copy + 'static,
    content: impl IntoElement,
    bar: impl IntoElement,
) -> impl IntoElement {
    framed(title.into(), close, DIALOG, true, content, bar)
}
/// A small one, no taller than what it asks takes.
pub fn small_dialog(
    title: String,
    close: impl Fn() + Copy + 'static,
    content: impl IntoElement,
    bar: impl IntoElement,
) -> impl IntoElement {
    let content = scroll().flex_shrink(1.).min_h_0().child(view().p_2().child(content));
    framed(title.into(), close, DIALOG_SMALL, false, content, bar)
}
/// One with a field for a long text: as wide as the large ones, and no taller
/// than what it holds.
pub fn form_dialog(
    title: String,
    close: impl Fn() + Copy + 'static,
    content: impl IntoElement,
    bar: impl IntoElement,
) -> impl IntoElement {
    framed(title.into(), close, DIALOG, false, view().p_2().child(content), bar)
}
fn framed(
    title: SharedString,
    close: impl Fn() + Copy + 'static,
    width: f32,
    tall: bool,
    content: impl IntoElement,
    bar: impl IntoElement,
) -> impl IntoElement {
    let frame = surface(view()).max_w(px(width));
    let frame = if tall { frame.flex_1() } else { frame };
    nsh_base::dialog()
        .animation(nsh_core::ModalAnimation::Fade)
        .label(title.clone())
        .on_cancel(move |_: &()| close())
        .flex_1()
        .items_center()
        .justify_center()
        .p_6()
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(scrim)
                .accessibility_elements_hidden(true)
                .focusable(false)
                .on_press(move |_: &()| close()),
        )
        .child(
            frame
                .test_id("dialog")
                .w_full()
                .max_h(px(DIALOG_TALL))
                .overflow_hidden()
                .child(
                    self::bar()
                        .bg(clear)
                        .border_b_1()
                        .border_color(|| theme().border)
                        .child(heading(title).flex_1().min_w_0().truncate())
                        .child(tool(Tool::new("閉じる", Glyph::Close), close)),
                )
                .child(content)
                .child(
                    view().border_t_1().border_color(|| theme().border).py_1().child(bar),
                ),
        )
}

/// The foot of a dialog, on the dialog's own color.
pub fn foot() -> View {
    bar().bg(clear)
}
