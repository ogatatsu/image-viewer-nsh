//! The icons.
use super::style::size::*;
use nsh_base::theme;
use nsh_core::element::{AdaptiveColor, ImageSrc};
use nsh_core::prelude::*;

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
        Glyph::Alert => {
            "m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3M12 9v4M12 17h.01"
        }
        Glyph::Book => {
            "M12 7v14M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z"
        }
        Glyph::Check => "M20 6 9 17l-5-5",
        Glyph::Close => "M18 6 6 18M6 6l12 12",
        Glyph::Cover => {
            "M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H19a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H6.5a1 1 0 0 1 0-5H20"
        }
        Glyph::Exit => {
            "M8 3v3a2 2 0 0 1-2 2H3M21 8h-3a2 2 0 0 1-2-2V3M3 16h3a2 2 0 0 1 2 2v3M16 21v-3a2 2 0 0 1 2-2h3"
        }
        Glyph::Folder => {
            "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"
        }
        Glyph::FolderPlus => {
            "M12 10v6M9 13h6M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"
        }
        Glyph::Full => {
            "M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3"
        }
        Glyph::History => "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5M12 7v5l4 2",
        Glyph::Move => {
            "M2 9V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-1M2 13h10M9 16l3-3-3-3"
        }
        Glyph::Keyboard => {
            "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2M6 8h.01M10 8h.01M14 8h.01M18 8h.01M8 12h.01M12 12h.01M16 12h.01M7 16h10"
        }
        Glyph::Open => {
            "m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"
        }
        Glyph::Pencil => {
            "M21.17 6.81a1 1 0 0 0-3.99-3.99L3.84 16.17a2 2 0 0 0-.5.83l-1.32 4.35a.5.5 0 0 0 .62.62l4.35-1.32a2 2 0 0 0 .83-.5zM15 5l4 4"
        }
        Glyph::Plus => "M5 12h14M12 5v14",
        Glyph::Panel => {
            "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2M15 3v18"
        }
        Glyph::Refresh => {
            "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8M21 3v5h-5M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16M8 16H3v5"
        }
        Glyph::Search => "m21 21-4.3-4.3M19 11a8 8 0 1 1-16 0 8 8 0 0 1 16 0",
        Glyph::Trash => {
            "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M10 11v6M14 11v6"
        }
        Glyph::Undo => "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5",
        Glyph::Star | Glyph::Starred => {
            "M12 2.5l2.94 5.95 6.56.96-4.75 4.63 1.12 6.54L12 17.49l-5.87 3.09 1.12-6.54L2.5 9.41l6.56-.96z"
        }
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
