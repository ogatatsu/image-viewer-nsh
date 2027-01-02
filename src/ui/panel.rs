//! Bars, panels and what fills a surface.
use super::icon::{Glyph, icon_of};
use super::style::size::*;
use super::style::{FAST, motion, stage_bg};
use super::text::{body, caption, heading};
use nsh_base::theme;
use nsh_core::prelude::*;
use std::rc::Rc;

/// What a surface says when it has nothing to show, and what to do then.
pub fn empty(
    glyph: Glyph,
    title: impl IntoReactive<SharedString>,
    detail: impl IntoReactive<SharedString>,
    actions: Vec<AnyElement>,
) -> View {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_3()
        .p_6()
        .child(icon_of(glyph, EMPTY_ICON, || theme().muted_foreground))
        .child(heading(title).text_center())
        .child(caption(detail).text_center().max_w(px(420.)))
        .child(choices(actions).pt_2())
}
/// What can be done where there is nothing to show, side by side.
pub fn choices(actions: Vec<AnyElement>) -> View {
    view().flex_row().flex_wrap().justify_center().gap_2().children(actions)
}
/// A bar along an edge of the window.
pub fn bar() -> View {
    view()
        .h(px(BAR))
        .flex_none()
        .flex_row()
        .items_center()
        .gap_2()
        .px(px(INSET))
        .bg(|| theme().background)
}

/// Tools of a bar that come and go together.
pub fn tools() -> View {
    view().flex_none().flex_row().items_center().gap_2()
}

/// A panel along the right side, which scrolls by itself.
pub fn side_panel(label: &'static str) -> SidePanel {
    SidePanel(label)
}
pub struct SidePanel(&'static str);
impl SidePanel {
    pub fn child(self, content: impl IntoElement) -> View {
        view()
            .role(AccessibilityRole::Group)
            .label(self.0)
            .w(px(PANEL))
            .flex_none()
            .border_l_1()
            .border_color(|| theme().border)
            .child(scroll().flex_1().child(view().p(px(INSET)).child(content)))
    }
}
/// A picture shown whole, on the ground the pages have; `failed` when it
/// could not be made.
pub fn preview(
    picture: impl Fn() -> Option<String> + 'static,
    failed: impl Fn() -> bool + 'static,
) -> View {
    view()
        .w_full()
        .h(px(PREVIEW))
        .rounded(px(RADIUS))
        .overflow_hidden()
        .bg(stage_bg)
        .items_center()
        .justify_center()
        .child(dynamic(move || {
            let glyph = if failed() { Glyph::Alert } else { Glyph::Book };
            icon_of(glyph, 24., || theme().muted_foreground.opacity(0.6))
        }))
        .child(dynamic(move || {
            picture().map(|file| image(file).absolute().inset_0().object_fit(ResizeMode::Contain))
        }))
}
/// One thing known, under its name.
pub fn fact(name: &'static str, value: impl Fn() -> SharedString + 'static) -> View {
    view().child(caption(name)).child(body(value))
}
/// Over the window while files are dragged onto it.
pub fn drop_wash(
    on: impl Fn() -> bool + 'static,
    label: impl Fn() -> SharedString + 'static,
) -> impl IntoElement {
    let (on, label) = (Rc::new(on), Rc::new(label));
    let shown = on.clone();
    view()
        .absolute()
        .inset_0()
        // Over the strip of tabs too.
        .z_index(1)
        .pointer_events(nsh_core::PointerEvents::None)
        .items_center()
        .justify_center()
        .bg(|| theme().background.opacity(0.8))
        .opacity(move || if shown() { 1_f32 } else { 0. })
        .transition_opacity()
        .duration(motion(FAST))
        .child(when(
            move || on(),
            move || {
                let label = label.clone();
                heading(move || label())
            },
        ))
}
