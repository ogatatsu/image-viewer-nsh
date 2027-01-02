//! Commands, and the menus that list them.
use super::style::size::*;
use super::style::{pressed_bg, surface};
use super::text::{body, caption};
use super::tip::with_keys;
use nsh_base::{ContextMenuElement, context_menu, menu_item, menu_separator, theme};
use nsh_core::prelude::*;
use std::rc::Rc;

pub struct Command {
    pub label: Rc<dyn Fn() -> SharedString>,
    /// The key that does the same.
    pub keys: Rc<dyn Fn() -> SharedString>,
    /// Apart from the commands before it.
    pub apart: bool,
    pub enabled: Rc<dyn Fn() -> bool>,
    /// Whether it is there at all.
    pub shown: Rc<dyn Fn() -> bool>,
    pub run: Rc<dyn Fn()>,
}
impl Command {
    pub fn new(label: &'static str, run: impl Fn() + 'static) -> Self {
        Self::named(move || label.into(), run)
    }
    /// One whose name says what it does now.
    pub fn named(label: impl Fn() -> SharedString + 'static, run: impl Fn() + 'static) -> Self {
        Self {
            label: Rc::new(label),
            keys: Rc::new(SharedString::default),
            apart: false,
            enabled: Rc::new(|| true),
            shown: Rc::new(|| true),
            run: Rc::new(run),
        }
    }
    pub fn keys(self, keys: impl Fn() -> SharedString + 'static) -> Self {
        Self { keys: Rc::new(keys), ..self }
    }
    pub fn enabled(self, enabled: impl Fn() -> bool + 'static) -> Self {
        Self { enabled: Rc::new(enabled), ..self }
    }
    pub fn shown(self, shown: impl Fn() -> bool + 'static) -> Self {
        Self { shown: Rc::new(shown), ..self }
    }
    pub fn apart(self) -> Self {
        Self { apart: true, ..self }
    }
}
/// `trigger` with its commands on a right click or the menu key.
pub fn with_menu(trigger: impl IntoElement, commands: Vec<Command>) -> ContextMenuElement {
    let mut menu =
        context_menu().popup_style(|s| surface(s).p_1().min_w(px(MENU))).trigger(trigger);
    for c in commands {
        if c.apart {
            let shown = c.shown.clone();
            let line = || menu_separator().h(px(1.)).my_1().bg(|| theme().border);
            menu = menu.child(when(move || shown(), line));
        }
        let shown = c.shown;
        let (run, label, keys, enabled) = (c.run, c.label, c.keys, c.enabled);
        let item = move || {
            let (run, label, keys, enabled) =
                (run.clone(), label.clone(), keys.clone(), enabled.clone());
            let (named, held) = (label.clone(), keys.clone());
            menu_item()
                .disabled(move || !enabled())
                .disabled_style(|s| s.opacity(0.5))
                .on_select(move || run())
                .accessibility_label(move || with_keys(named(), held()))
                .h(px(CONTROL))
                .px_2()
                .justify_center()
                .rounded(px(RADIUS_INSET))
                .hover(|s| s.bg(|| theme().muted))
                .focus(|s| s.bg(|| theme().muted))
                .active(|s| s.bg(pressed_bg))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_6()
                        .child(body(move || label()).flex_1())
                        .child(caption(move || keys())),
                )
        };
        menu = menu.child(when(move || shown(), item));
    }
    menu
}
