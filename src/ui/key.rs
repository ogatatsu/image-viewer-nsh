//! The keys of commands, as they are shown and changed.
use super::after_focus;
use super::button::cross;
use super::style::size::*;
use super::text::caption;
use super::tip::tip;
use nsh_base::theme;
use nsh_core::keymap::{Key, Keystroke};
use nsh_core::prelude::*;
use nsh_core::{KeyCapture, KeyEvent};

pub const ESCAPE: Keystroke = Keystroke {
    modifiers: nsh_core::keymap::Modifiers {
        ctrl: false,
        alt: false,
        shift: false,
        cmd: false,
        alt_graph: false,
    },
    key: Key::Escape,
};
/// A key of a command, and a button to take it away.
pub fn key_chip(label: String, remove: impl Fn() + 'static) -> View {
    let spoken = format!("{label} を外す");
    let tipped: SharedString = spoken.clone().into();
    view()
        .h(px(24.))
        .pl_2()
        .pr(px(2.))
        .gap_1()
        .flex_row()
        .flex_none()
        .items_center()
        .rounded(px(RADIUS))
        .border_1()
        .border_color(|| theme().border)
        .bg(|| theme().muted)
        .child(caption(label).text_color(|| theme().foreground))
        .child(cross(spoken, 18., 12., remove).tooltip(tip(move || tipped.clone())))
}
/// Takes the focus and every key pressed, the window's own too. `left` as
/// the focus goes elsewhere.
pub fn key_recorder(key: impl Fn(&KeyEvent) + 'static, left: impl Fn() + 'static) -> View {
    let handle = element_ref();
    // Once the press that brought it is over: it moves the focus too.
    after_focus(move || handle.focus());
    view()
        .element_ref(&handle)
        .role(AccessibilityRole::Button)
        .label("割り当てるキーを押してください。Escでやめます。")
        .focusable(true)
        .capture_keys(KeyCapture::All)
        .on_blur(move |_: &()| left())
        .on_key_down(move |e: &KeyEvent| {
            if !e.repeat {
                key(e)
            }
        })
        .w(px(RECORDER))
        .h(px(CONTROL))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .outline(px(RING))
        .outline_offset(px(-1.))
        .outline_color(|| theme().ring)
        .child(caption("キーを押してください"))
}
