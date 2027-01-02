//! The app's sizes, colors and motion, and what its controls draw alike.
use size::*;
use nsh_base::theme;
use nsh_core::element::{AdaptiveColor, StyleRefinement};
use nsh_core::prelude::*;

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

pub const FAST: f32 = 120.;
pub const MEDIUM: f32 = 180.;
pub(super) const PRESS: f32 = 0.97;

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
pub(super) fn mark_bg() -> AdaptiveColor {
    role("mark", || theme().primary)
}
/// The line of a mark not set. The mark is `on_mark` inside, in dark too:
/// it lies on covers, which are mostly white paper.
pub(super) fn unmarked() -> AdaptiveColor {
    role("unmarked", || theme().muted_foreground)
}
/// Ink on `mark`.
pub(super) fn on_mark() -> AdaptiveColor {
    role("on-mark", || theme().primary_foreground)
}
/// The badge of a book that has a tab, under `on_mark`. It is not `mark`,
/// which says that a book is chosen.
pub(super) fn opened_bg() -> AdaptiveColor {
    role("opened", || theme().primary)
}
/// The star of a favorite.
pub(super) fn favorite_ink() -> AdaptiveColor {
    role("favorite", || theme().primary)
}
/// The surface around the pages.
pub fn stage_bg() -> AdaptiveColor {
    role("stage", || theme().muted)
}
/// What dims the window behind a dialog.
pub(super) fn scrim() -> AdaptiveColor {
    role("scrim", || theme().foreground.opacity(0.4))
}
pub(super) fn pressed_bg() -> AdaptiveColor {
    theme().foreground.opacity(0.14)
}
pub(super) fn clear() -> AdaptiveColor {
    theme().muted.opacity(0.)
}
pub(super) fn ring(s: StyleRefinement) -> StyleRefinement {
    s.outline(px(RING))
        .outline_offset(px(-1.))
        .outline_color(|| theme().ring)
}
pub(super) fn surface<S: Styled>(s: S) -> S {
    s.rounded(px(RADIUS))
        .border_1()
        .border_color(|| theme().border)
        .bg(|| theme().popover)
        .shadow_lg()
}
