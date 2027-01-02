//! Tips under the pointer.
use super::style::size::*;
use super::style::surface;
use super::text::caption;
use nsh_base::theme;
use nsh_core::prelude::*;
use std::rc::Rc;

/// Whether what is made under it is out of sight, as a bar that slid away.
#[derive(Clone)]
struct Away(Rc<dyn Fn() -> bool>);
/// Makes something that goes out of sight with the focus still in it: its tips
/// do not stay behind. A region of its own, as rows and what is there at times
/// are made after `make` returns, and look for `Away` then.
pub fn while_out<E: IntoElement + 'static>(
    out: impl Fn() -> bool + 'static,
    make: impl Fn() -> E + 'static,
) -> impl IntoElement {
    let away = Away(Rc::new(move || !out()));
    dynamic(move || {
        provide_context(away.clone());
        untracked(&make)
    })
}
pub fn tip(label: impl Fn() -> SharedString + 'static) -> impl nsh_core::element::IntoTooltip {
    let away = use_context::<Away>();
    nsh_base::tooltip().disabled(move || away.as_ref().is_some_and(|a| a.0())).child(
        surface(view())
            .max_w(px(TOOLTIP))
            .px_2()
            .py_1()
            .child(caption(label).text_color(|| theme().popover_foreground)),
    )
}
/// A command's name with the keys that do the same, if any.
pub(super) fn with_keys(label: SharedString, keys: SharedString) -> SharedString {
    if keys.is_empty() { label } else { format!("{label}（{keys}）").into() }
}
