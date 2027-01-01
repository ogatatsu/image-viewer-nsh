//! The app's styled controls over `nsh/base`. Screens compose these and
//! never set colors, radii or fonts themselves.
mod title;
use nsh_base::{
    ButtonElement, ContextMenuElement, SliderValue, button, context_menu, menu_item, menu_separator, radio, radio_group, slider, theme,
};
use nsh_core::element::{AdaptiveColor, ImageSrc, StyleRefinement};
use nsh_core::geometry::Axis;
use nsh_core::keymap::{Key, Keystroke, When};
use nsh_core::prelude::*;
use nsh_core::{KeyCapture, KeyEvent};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The one size scale (DESIGN.md).
pub mod size {
    pub const RADIUS: f32 = 6.;
    /// Inside a control or popup padded by 2 to 4 points.
    pub const RADIUS_INSET: f32 = 4.;
    pub const CONTROL: f32 = 28.;
    pub const TEXT: f32 = 13.;
    pub const SMALL: f32 = 12.;
    pub const TITLE: f32 = 15.;
    pub const LINE: f32 = 18.;
    pub const ICON: f32 = 16.;
    pub const EMPTY_ICON: f32 = 40.;
    /// The strip of tabs, and the reader's bar.
    pub const BAR: f32 = 40.;
    /// Before the first tab.
    pub const INSET_STRIP: f32 = 4.;
    pub const SIDEBAR: f32 = 208.;
    pub const SEARCH: f32 = 240.;
    pub const TAB: f32 = 200.;
    /// Room for the end of its name, which tells volumes apart.
    pub const TAB_MIN: f32 = 144.;
    /// What a tab has beside its name: insets, gaps, icon and close button.
    pub const TAB_REST: f32 = 68.;
    /// The one shelf's tab, which cannot be closed.
    pub const TAB_HOME: f32 = 80.;
    /// How far tabs fade out where the strip has more of them.
    pub const TAB_FADE: f32 = 24.;
    pub const INSET: f32 = 12.;
    pub const RING: f32 = 2.;
    pub const MENU: f32 = 180.;
    pub const PANEL: f32 = 248.;
    pub const PREVIEW: f32 = 260.;
    pub const TOOLTIP: f32 = 280.;
    pub const DIALOG: f32 = 600.;
    pub const DIALOG_TALL: f32 = 680.;
    /// One that asks for one thing.
    pub const DIALOG_SMALL: f32 = 440.;
    /// What is said in a corner of the window.
    pub const CARD: f32 = 360.;
    /// A row of two lines.
    pub const ROW_TALL: f32 = 48.;
    /// A row of a list of settings.
    pub const ROW: f32 = 36.;
    /// What waits for a key.
    pub const RECORDER: f32 = 144.;
    /// The narrowest cover, and a cover's height over its width.
    pub const COVER: f32 = 148.;
    pub const COVER_RATIO: f32 = 1.42;
    pub const CELL_GAP: f32 = 16.;
    /// Around the slider's thumb, while the pointer is on it.
    pub const HALO: f32 = 5.;
    /// The mark of a chosen cover, and the line around it.
    pub const CHOICE: f32 = 24.;
    pub const MARK: f32 = 2.;
    /// Between a cover and its title.
    pub const COVER_GAP: f32 = 6.;
    /// Under a cover: its title's two lines.
    pub const CELL_TEXT: f32 = 2. * LINE;
}
use size::*;

pub const FAST: f32 = 120.;
pub const MEDIUM: f32 = 180.;
const PRESS: f32 = 0.97;

/// A motion's length, or none under reduced motion.
pub fn motion(ms: f32) -> impl Fn() -> f32 + Copy + 'static {
    move || if reduce_motion() { 0. } else { ms }
}
fn role(name: &str, otherwise: fn() -> AdaptiveColor) -> AdaptiveColor {
    theme().color(name).unwrap_or_else(otherwise)
}
pub fn selected_bg() -> AdaptiveColor {
    role("selected", || theme().primary.opacity(0.2))
}
/// The frame and the check of a chosen book, on its cover: seen on white paper
/// and black.
fn mark_bg() -> AdaptiveColor {
    role("mark", || theme().primary)
}
/// The line of a mark not set. The mark is `on_mark` inside, in dark too:
/// it lies on covers, which are mostly white paper.
fn unmarked() -> AdaptiveColor {
    role("unmarked", || theme().muted_foreground)
}
/// Ink on `mark`.
fn on_mark() -> AdaptiveColor {
    role("on-mark", || theme().primary_foreground)
}
/// The badge of a book that has a tab, under `on_mark`. It is not `mark`,
/// which says that a book is chosen.
fn opened_bg() -> AdaptiveColor {
    role("opened", || theme().primary)
}
/// The star of a favorite.
fn favorite_ink() -> AdaptiveColor {
    role("favorite", || theme().primary)
}
/// The surface around the pages.
pub fn stage_bg() -> AdaptiveColor {
    role("stage", || theme().muted)
}
/// What dims the window behind a dialog.
fn scrim() -> AdaptiveColor {
    role("scrim", || theme().foreground.opacity(0.4))
}
fn pressed_bg() -> AdaptiveColor {
    theme().foreground.opacity(0.14)
}
fn clear() -> AdaptiveColor {
    theme().muted.opacity(0.)
}
fn ring(s: StyleRefinement) -> StyleRefinement {
    s.outline(px(RING))
        .outline_offset(px(-1.))
        .outline_color(|| theme().ring)
}
fn surface<S: Styled>(s: S) -> S {
    s.rounded(px(RADIUS))
        .border_1()
        .border_color(|| theme().border)
        .bg(|| theme().popover)
        .shadow_lg()
}

// Icons and text.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Alert,
    Book,
    Check,
    Close,
    Cover,
    Exit,
    Folder,
    FolderPlus,
    Full,
    History,
    Keyboard,
    Move,
    Open,
    Panel,
    Pencil,
    Plus,
    Refresh,
    Search,
    Shelf,
    /// Past the end on that side.
    SkipLeft,
    SkipRight,
    Star,
    /// The star of something marked.
    Starred,
    Trash,
    Undo,
}
pub fn icon_of(g: Glyph, size: f32, tint: impl Fn() -> AdaptiveColor + 'static) -> Svg {
    // Lucide.
    let d = match g {
        Glyph::Alert => "m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3M12 9v4M12 17h.01",
        Glyph::Book => "M12 7v14M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z",
        Glyph::Check => "M20 6 9 17l-5-5",
        Glyph::Close => "M18 6 6 18M6 6l12 12",
        Glyph::Cover => "M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H19a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H6.5a1 1 0 0 1 0-5H20",
        Glyph::Exit => "M8 3v3a2 2 0 0 1-2 2H3M21 8h-3a2 2 0 0 1-2-2V3M3 16h3a2 2 0 0 1 2 2v3M16 21v-3a2 2 0 0 1 2-2h3",
        Glyph::Folder => "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z",
        Glyph::FolderPlus => "M12 10v6M9 13h6M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z",
        Glyph::Full => "M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3",
        Glyph::History => "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5M12 7v5l4 2",
        Glyph::Move => "M2 9V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-1M2 13h10M9 16l3-3-3-3",
        Glyph::Keyboard => "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2M6 8h.01M10 8h.01M14 8h.01M18 8h.01M8 12h.01M12 12h.01M16 12h.01M7 16h10",
        Glyph::Open => "m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2",
        Glyph::Pencil => "M21.17 6.81a1 1 0 0 0-3.99-3.99L3.84 16.17a2 2 0 0 0-.5.83l-1.32 4.35a.5.5 0 0 0 .62.62l4.35-1.32a2 2 0 0 0 .83-.5zM15 5l4 4",
        Glyph::Plus => "M5 12h14M12 5v14",
        Glyph::Panel => "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2M15 3v18",
        Glyph::Refresh => "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8M21 3v5h-5M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16M8 16H3v5",
        Glyph::Search => "m21 21-4.3-4.3M19 11a8 8 0 1 1-16 0 8 8 0 0 1 16 0",
        Glyph::Trash => "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M10 11v6M14 11v6",
        Glyph::Undo => "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5",
        Glyph::Star | Glyph::Starred => "M12 2.5l2.94 5.95 6.56.96-4.75 4.63 1.12 6.54L12 17.49l-5.87 3.09 1.12-6.54L2.5 9.41l6.56-.96z",
        Glyph::SkipLeft => "M19 20 9 12l10-8zM5 19V5",
        Glyph::SkipRight => "m5 4 10 8-10 8zM19 5v14",
        Glyph::Shelf => "m16 6 4 14M12 6v14M8 8v12M4 4v16",
    };
    let fill = if g == Glyph::Starred { "currentColor" } else { "none" };
    svg(ImageSrc::svg_markup(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{d}" fill="{fill}" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    )))
    .w(px(size))
    .h(px(size))
    .flex_none()
    .text_color(tint)
}
pub fn icon(g: Glyph) -> Svg {
    icon_of(g, ICON, || theme().foreground)
}
pub fn quiet_icon(g: Glyph) -> Svg {
    icon_of(g, ICON, || theme().muted_foreground)
}
pub fn body(label: impl IntoReactive<SharedString>) -> Text {
    text(label)
        .text_size(px(TEXT))
        .line_height(px(LINE))
        .text_color(|| theme().foreground)
}
pub fn caption(label: impl IntoReactive<SharedString>) -> Text {
    text(label)
        .text_size(px(SMALL))
        .line_height(px(LINE))
        .text_color(|| theme().muted_foreground)
}
/// A name on `lines` lines of `width`. Where it is too long the cut leaves
/// its volume, or its end if it has none.
fn name_text(
    name: impl Fn() -> SharedString + 'static,
    width: impl Fn() -> f32 + 'static,
    lines: u32,
) -> Text {
    body(move || -> SharedString {
        title::fit(name().as_str(), width(), lines as usize, char_width).into()
    })
    .number_of_lines(lines)
    .text_overflow(nsh_core::EllipsizeMode::Middle)
}
/// How wide a character of the body text is.
fn char_width(c: char) -> f32 {
    thread_local! {
        static KNOWN: RefCell<HashMap<char, f32>> = RefCell::default();
    }
    KNOWN.with(|k| {
        *k.borrow_mut().entry(c).or_insert_with(|| {
            nsh_core::element::measure_text(&format!("{TEXT}px system-ui"), c.encode_utf8(&mut [0; 4])).0
        })
    })
}
pub fn heading(label: impl IntoReactive<SharedString>) -> Text {
    text(label)
        .role(AccessibilityRole::Header)
        .text_size(px(TITLE))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(|| theme().foreground)
}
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
/// Something that takes a while, of unknown length.
pub fn spinner(label: &'static str) -> impl IntoElement {
    view()
        .role(AccessibilityRole::Progressbar)
        .label(label)
        .items_center()
        .gap_2()
        .child(spinning(|| true))
        .child(caption(label))
}
/// The refresh icon, turning while `on`.
pub fn spinning(on: impl Fn() -> bool + 'static) -> impl IntoElement {
    dynamic(move || {
        let icon = quiet_icon(Glyph::Refresh);
        if on() && !reduce_motion() { icon.animate_spin() } else { icon }
    })
}

// Buttons.

pub fn text_button(
    label: &'static str,
    glyph: Option<Glyph>,
    primary: bool,
    press: impl Fn() + 'static,
) -> ButtonElement {
    let ink = move || if primary { theme().primary_foreground } else { theme().foreground };
    button()
        .h(px(CONTROL))
        .px_3()
        .gap_2()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .transition_all()
        .duration(motion(FAST))
        .ease_out()
        .bg(move || if primary { theme().primary } else { theme().muted })
        .hover(move |s| {
            s.bg(move || {
                if primary { theme().primary.opacity(0.88) } else { theme().foreground.opacity(0.1) }
            })
        })
        .active(|s| s.scale(PRESS))
        .disabled_style(|s| s.opacity(0.5))
        .focus_visible(ring)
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
    button()
        .disabled(move || !enabled())
        .h(px(CONTROL))
        .px_3()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .transition_all()
        .duration(motion(FAST))
        .ease_out()
        .bg(clear)
        .hover(|s| s.bg(|| theme().foreground.opacity(0.08)))
        .active(|s| s.scale(PRESS))
        .disabled_style(|s| s.opacity(0.5))
        .focus_visible(ring)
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
    button()
        .disabled(move || !enabled())
        .h(px(CONTROL))
        .px_3()
        .gap_2()
        .flex_row()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .transition_all()
        .duration(motion(FAST))
        .ease_out()
        .bg(|| theme().destructive.opacity(0.1))
        .hover(|s| s.bg(|| theme().destructive.opacity(0.18)))
        .active(|s| s.scale(PRESS))
        .disabled_style(|s| s.opacity(0.5))
        .focus_visible(ring)
        .on_press(press)
        .child(icon_of(Glyph::Trash, ICON, ink))
        .child(body(label).text_color(ink))
}
/// A command's name with the keys that do the same, if any.
fn with_keys(label: SharedString, keys: SharedString) -> SharedString {
    if keys.is_empty() { label } else { format!("{label}（{keys}）").into() }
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
    pub fn keys(self, keys: impl Fn() -> SharedString + 'static) -> Self {
        Self { keys: Rc::new(keys), ..self }
    }
}
pub fn tool(t: Tool, press: impl Fn() + 'static) -> ButtonElement {
    let Tool { label, keys, glyph, selected, busy } = t;
    let named = label.clone();
    let on = Rc::new(move || selected.as_ref().is_some_and(|s| s()));
    let (on1, on2) = (on.clone(), on.clone());
    button()
        .selected(move || on())
        .accessibility_label(move || named())
        .tooltip(tip(move || with_keys(label(), keys())))
        .size(px(CONTROL))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .transition_all()
        .duration(motion(FAST))
        .ease_out()
        .bg(move || if on1() { selected_bg() } else { clear() })
        .hover(move |s| {
            let on = on2.clone();
            s.bg(move || if on() { selected_bg() } else { theme().foreground.opacity(0.08) })
        })
        .active(|s| s.scale(PRESS))
        .disabled_style(|s| s.opacity(0.5))
        .focus_visible(ring)
        .on_press(press)
        .child(dynamic(move || {
            if busy.as_ref().is_some_and(|b| b()) {
                spinning(|| true).into_element()
            } else {
                icon(glyph()).into_element()
            }
        }))
}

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
        .accessibility_description(if note.is_empty() { path.clone() } else { format!("{note}、{path}") })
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
        .focus(|s| ring(s))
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
            dragging.replace(matches!(e.phase, nsh_core::TouchPhase::Start | nsh_core::TouchPhase::Move));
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
                        drop(set_timeout(std::time::Duration::from_millis(30), down))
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
        .child(when(move || value.with(|v| !v.is_empty()), move || {
            button()
                .accessibility_label("入力を消す")
                .tooltip(tip(|| "入力を消す（Esc）".into()))
                .absolute()
                .right(px(4.))
                .top(px((CONTROL - 20.) / 2.))
                .size(px(20.))
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_INSET))
                .transition_colors()
                .duration(motion(FAST))
                .hover(|s| s.bg(|| theme().foreground.opacity(0.12)))
                .active(|s| s.scale(PRESS))
                .focus_visible(ring)
                .on_press(move || {
                    value.set(String::new());
                    field.focus()
                })
                .child(icon_of(Glyph::Close, 14., || theme().muted_foreground))
        }))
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
    drop(set_timeout(std::time::Duration::from_millis(30), move || {
        field.focus();
        field.set_selection(0, all)
    }));
    let edge = move |other: AdaptiveColor| if wrong() { theme().destructive } else { other };
    let edge = Rc::new(edge);
    let focused = edge.clone();
    // The end is no part of the label a screen reader has for the field.
    let spoken = if suffix.is_empty() { label.to_owned() } else { format!("{label}（{suffix} は変わりません）") };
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
        .child(view().pt(px((LINE - ICON) / 2.)).child(icon_of(Glyph::Alert, ICON, || theme().destructive)))
        .child(
            caption(why)
                .text_color(|| theme().destructive)
                .flex_1()
                .min_w_0()
                .accessibility_live_region(|| nsh_core::LiveRegion::Polite),
        )
}

// Menus.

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
    let mut menu = context_menu()
        .popup_style(|s| surface(s).p_1().min_w(px(MENU)))
        .trigger(trigger);
    for c in commands {
        if c.apart {
            let shown = c.shown.clone();
            let line = || menu_separator().h(px(1.)).my_1().bg(|| theme().border);
            menu = menu.child(when(move || shown(), line));
        }
        let shown = c.shown;
        let (run, label, keys, enabled) = (c.run, c.label, c.keys, c.enabled);
        let item = move || {
            let (run, label, keys, enabled) = (run.clone(), label.clone(), keys.clone(), enabled.clone());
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

// Keys.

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
        .child(
            button()
                .accessibility_label(spoken)
                .tooltip(tip(move || tipped.clone()))
                .size(px(18.))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_INSET))
                .transition_colors()
                .duration(motion(FAST))
                .hover(|s| s.bg(|| theme().foreground.opacity(0.12)))
                .active(|s| s.scale(PRESS))
                .focus_visible(ring)
                .on_press(remove)
                .child(icon_of(Glyph::Close, 12., || theme().muted_foreground)),
        )
}
/// Takes the focus and every key pressed, the window's own too. `left` as
/// the focus goes elsewhere.
pub fn key_recorder(key: impl Fn(&KeyEvent) + 'static, left: impl Fn() + 'static) -> View {
    let handle = element_ref();
    // Once the press that brought it is over: it moves the focus too.
    drop(set_timeout(std::time::Duration::from_millis(30), move || handle.focus()));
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

// Whole surfaces.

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
pub fn card(leaving: impl Fn() -> bool + 'static, spoken: Option<String>) -> nsh_base::ToastElement {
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
                view()
                    .flex_row()
                    .child(body(label).flex_none())
                    .child(name_text(move || name.clone().into(), move || room, 1).flex_1().min_w_0()),
            )
            .child(caption(how)),
    ))
}
/// The same where nothing lies past the end.
pub fn no_more(text: &'static str) -> View {
    // As wide as what it says, with its border.
    let width = text.chars().map(char_width).sum::<f32>().ceil() + 2. * INSET + 4.;
    low(card(|| false, Some(text.into())).max_w(px(width)).self_center().child(body(text).text_center()))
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
/// How far something is, from 0 to 100.
pub fn progress(label: &'static str, value: impl Fn() -> f32 + 'static) -> impl IntoElement {
    nsh_base::progress()
        .accessibility_label(Some(label.into()))
        .value(value)
        .py_1()
        .track_style(|s| {
            s.h(px(4.)).rounded_full().overflow_hidden().bg(|| theme().foreground.opacity(0.18))
        })
        .indicator_style(|s| {
            s.h(px(4.)).rounded_full().bg(|| theme().primary).transition_all().duration(motion(FAST))
        })
}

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

/// The foot of a dialog, on the dialog's own color.
pub fn foot() -> View {
    bar().bg(clear)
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
            picture().map(|file| {
                image(file).absolute().inset_0().object_fit(ResizeMode::Contain)
            })
        }))
}
/// One thing known, under its name.
pub fn fact(name: &'static str, value: impl Fn() -> SharedString + 'static) -> View {
    view().child(caption(name)).child(body(value))
}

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
/// What pressing the star does.
pub fn favorite_label(on: bool) -> &'static str {
    if on { "お気に入りから外す" } else { "お気に入りに追加" }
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

/// Those that say something, with `gap` between them.
fn joined(parts: &[SharedString], gap: &str) -> SharedString {
    let parts: Vec<&str> = parts.iter().map(|p| p.as_ref()).filter(|p: &&str| !p.is_empty()).collect();
    parts.join(gap).into()
}
/// What tells a tab from the others.
#[derive(Clone)]
pub struct Face {
    pub glyph: Glyph,
    pub name: Rc<dyn Fn() -> SharedString>,
    /// The folder it is about, for the tip; may be empty.
    pub place: Rc<dyn Fn() -> SharedString>,
    /// The page it is at, where another tab has the same book, or nothing.
    pub page: Rc<dyn Fn() -> SharedString>,
    /// Another has the same name: the place is read out too.
    pub alike: Rc<dyn Fn() -> bool>,
}
/// A tab of the strip. It takes the strip's whole height, so that the pointer
/// finds it at the very top of the screen; what is drawn is inside. `close` is
/// `None` for one that stays. The strip says how wide it is.
pub fn strip_tab(
    face: Face,
    selected: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
    close: Option<Rc<dyn Fn()>>,
    close_keys: impl Fn() -> SharedString + 'static,
    width: impl Fn() -> f32 + Clone + 'static,
) -> impl IntoElement {
    let Face { glyph, name, place, page, alike } = face;
    let (shown, tipped, at, on) = (name.clone(), name.clone(), place.clone(), page.clone());
    let tipped = move || joined(&[tipped(), at(), on()], "\n");
    let fixed = close.is_none();
    let room = width.clone();
    let middle = close.clone();
    let spoken = move || -> SharedString {
        let (keys, at) = (close_keys(), if alike() { place() } else { "".into() });
        let keys = if fixed || keys.is_empty() { "".into() } else { format!("{keys} で閉じます").into() };
        joined(&[at, page(), keys], "、")
    };
    let pill = view()
        .w_full()
        .h(px(CONTROL))
        .pl_2()
        .pr(px(if fixed { 12. } else { 4. }))
        .gap_2()
        .flex_row()
        .items_center()
        .rounded(px(RADIUS))
        .transition_colors()
        .duration(motion(FAST))
        .ease_out()
        .bg(move || if selected() { selected_bg() } else { clear() })
        .group_hover(move |s| {
            s.bg(move || if selected() { selected_bg() } else { theme().foreground.opacity(0.08) })
        })
        .group_active(|s| s.bg(pressed_bg))
        .group_focus_visible(ring)
        .child(quiet_icon(glyph))
        .child(name_text(move || shown(), move || room() - TAB_REST, 1).flex_1().min_w_0());
    let t = nsh_base::tab()
        .selected(selected)
        .group()
        .accessibility_label(move || name())
        .accessibility_description(spoken)
        .tooltip(tip(tipped))
        .on_press(move |_: &()| press())
        .on_mouse_up(move |e: &MouseEvent| {
            if let (Some(nsh_core::MouseButton::Middle), Some(close)) = (e.button, &middle) {
                close()
            }
        })
        .h(px(BAR))
        .flex_none()
        .w(move || px(width()))
        .px(px(2.))
        .justify_center();
    match close {
        None => t.child(pill),
        Some(close) => t.child(pill.child(
            button()
                .accessibility_label("タブを閉じる")
                .size(px(20.))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_INSET))
                .transition_colors()
                .duration(motion(FAST))
                .hover(|s| s.bg(|| theme().foreground.opacity(0.12)))
                .active(|s| s.scale(PRESS))
                .focus_visible(ring)
                .on_press(move || close())
                .child(icon_of(Glyph::Close, 14., || theme().muted_foreground)),
        )),
    }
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
        .child(when(move || on(), move || {
            let label = label.clone();
            heading(move || label())
        }))
}
