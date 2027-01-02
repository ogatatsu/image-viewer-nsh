//! The app's styled controls over `nsh/base`. Screens compose these and
//! never set colors, radii or fonts themselves.
mod button;
mod card;
mod cover;
mod dialog;
mod field;
mod icon;
mod key;
mod menu;
mod panel;
mod progress;
mod row;
mod style;
mod tab;
mod text;
mod tip;
mod title;

pub use button::{Tool, danger_button, favorite_label, plain_button, text_button, tool};
pub use card::{card, card_row, corner, no_more, offer};
pub use cover::{Cover, cover};
pub use dialog::{dialog, foot, form_dialog, list_dialog, small_dialog};
pub use field::{field_error, name_field, page_slider, search, segmented};
pub use icon::{Glyph, quiet_icon};
pub use key::{ESCAPE, key_chip, key_recorder};
pub use menu::{Command, with_menu};
pub use panel::{bar, choices, drop_wash, empty, fact, preview, side_panel, tools};
pub use progress::{progress, spinner, spinning};
pub use row::{log_row, nav_row, place_row};
pub use style::{MEDIUM, motion, size, stage_bg};
pub use tab::{Face, strip_tab};
pub use text::{body, caption, heading};
pub use tip::{tip, while_out};

use nsh_core::prelude::*;

/// Runs `then` once the focus has settled: a press, a dialog that opens and a
/// field that is left all move it after their handlers are done.
pub fn after_focus(then: impl FnOnce() + 'static) {
    drop(set_timeout(std::time::Duration::from_millis(30), then))
}
