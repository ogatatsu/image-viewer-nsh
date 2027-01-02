//! The strip of tabs, in the window's title bar.
use crate::carry;
use crate::keys::Action;
use crate::reader;
use crate::state::{Edge, Place, State, Tab};
use crate::tab::Shelf;
use crate::ui::{self, Command, Face, Glyph, Tool, size};
use nsh_core::FadingEdge;
use nsh_core::desktop::WindowMode;
use nsh_core::element::ScrollEvent;
use nsh_core::element::desktop::{WindowRef, current_window};
use nsh_core::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// The least of the strip that stays free to drag the window by.
const GRIP: f32 = 40.;

/// How the tabs share the strip.
#[derive(Clone, Copy)]
struct Widths {
    /// What the three buttons, the grip and the window's own buttons leave.
    room: Memo<f32>,
    /// The one shelf has no other beside it: its tab cannot be closed.
    alone: Memo<bool>,
    /// Of a tab that can be closed.
    each: Memo<f32>,
    /// Of all tabs together.
    all: Memo<f32>,
}
impl Widths {
    /// In a strip of the width `whole`.
    fn new(s: State, window: WindowRef, whole: Signal<f32>) -> Self {
        let room = computed(move || {
            let exit = if s.full() { size::CONTROL + size::INSET_STRIP } else { 0. };
            let rest = size::INSET_STRIP + 3. * size::CONTROL + GRIP + exit;
            (whole.get() - rest - window.title_bar().right.0).max(0.)
        });
        let alone = computed(move || s.shelves.with(|s| s.len() < 2));
        let home = move || if alone.get() { size::TAB_HOME } else { 0. };
        let closable = computed(move || {
            let count = s.shelves.with(|s| s.len()) + s.tabs.with(|t| t.len());
            count - usize::from(alone.get())
        });
        // The tabs that can be closed share the room, down to a width that
        // still tells them apart. Past that the strip scrolls.
        let each = computed(move || {
            let n = closable.get().max(1) as f32;
            ((room.get() - home()) / n).floor().clamp(size::TAB_MIN, size::TAB)
        });
        let all = computed(move || home() + closable.get() as f32 * each.get());
        Self { room, alone, each, all }
    }
    /// Of the first tab, a shelf's.
    fn first(self) -> f32 {
        if self.alone.get() { size::TAB_HOME } else { self.each.get() }
    }
}

/// The whole strip.
pub fn strip(s: State) -> View {
    let window = current_window();
    let whole = signal(0f32);
    let widths = Widths::new(s, window.clone(), whole);
    view()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .right(px(0.))
        .h(px(size::BAR))
        .flex_row()
        .items_center()
        .pl(px(size::INSET_STRIP))
        .on_layout(move |b: &Bounds<Points>| whole.set(b.size.width.0))
        .bg(|| nsh_base::theme().background)
        .border_b_1()
        .border_color(|| nsh_base::theme().border)
        .translate_y(move || px(if s.bar_out(Edge::Top) { 0. } else { -size::BAR }))
        .transition_transform()
        .duration(ui::motion(ui::MEDIUM))
        .ease_out()
        .window_drag(move || !s.full())
        // Over the shelf too: a book opened from here leaves it out.
        .on_mouse_move(move |_: &MouseEvent| {
            if untracked(|| s.full() && s.peek.get() != Some(Edge::Top)) {
                s.peek.set(Some(Edge::Top))
            }
        })
        // Over a book the page tells how far the pointer goes.
        .on_mouse_leave(move |_: &MouseEvent| {
            if s.active.get_untracked().is_none() {
                s.peek.set(None)
            }
        })
        .child(tabs(s, widths))
        .child(ui::tool(
            Tool::new("新しい本棚タブ", Glyph::Plus).keys(move || s.key_names(Action::NewShelf)),
            move || s.open_shelf(Place::All),
        ))
        .child(ui::tool(
            Tool::new("ファイルを開く…", Glyph::Open).keys(move || s.key_names(Action::OpenFile)),
            move || s.ask_books(),
        ))
        .child(ui::tool(
            Tool::new("ショートカットの設定…", Glyph::Keyboard)
                .keys(move || s.key_names(Action::Shortcuts)),
            move || s.keys_open.set(true),
        ))
        // The window is dragged by what the tabs leave, and its own buttons
        // are drawn at the end.
        .child(grip(s))
        // The window has no buttons in full screen.
        .child(when(
            move || s.full(),
            move || view().flex_none().pr(px(size::INSET_STRIP)).child(reader::full_button(s)),
        ))
        .child(view().flex_none().w(move || window.title_bar().right))
}

/// The tabs, which scroll where they have no room.
fn tabs(s: State, widths: Widths) -> impl IntoElement {
    let (view_ref, offset) = (element_ref(), signal(0f32));
    keep_in_view(s, widths, view_ref, offset);
    scroll()
        .horizontal()
        .scrollbar(false)
        .fading_edge_length(|| FadingEdge::both(px(size::TAB_FADE)))
        .test_id("tabs")
        .element_ref(&view_ref)
        .on_scroll(move |e: &ScrollEvent| offset.set(e.offset.x.0))
        .flex_none()
        .h_full()
        .w(move || px(widths.all.get().min(widths.room.get())))
        .child(
            nsh_base::tabs()
                .orientation(nsh_core::geometry::Axis::Horizontal)
                .accessibility_label("タブ")
                .flex_row()
                .child(each(
                    s.shelves,
                    |h: &Shelf| h.id,
                    move |h, _| shelf_tab(s, widths, h.get_untracked()),
                ))
                .child(each(
                    s.tabs,
                    |t: &Tab| t.id,
                    move |t, _| book_tab(s, widths, t.get_untracked()),
                )),
        )
}
/// Scrolls to the tab shown, whatever chose it. `offset` is how far the tabs
/// are scrolled.
fn keep_in_view(s: State, widths: Widths, tabs: ElementRef, offset: Signal<f32>) {
    effect(move || {
        let books = s.shelves.with(|s| s.len());
        let at = match s.active.get() {
            Some(id) => s.tabs.with(|t| t.iter().position(|t| t.id == id)).map(|i| books + i),
            None => s.shelves.with(|h| h.iter().position(|h| h.id == s.shelf.get())),
        };
        let (wide, room, all) = (widths.each.get(), widths.room.get(), widths.all.get());
        let first = widths.first();
        let Some(at) = at else { return };
        let (start, end) = match at {
            0 => (0., first),
            _ => (first + (at - 1) as f32 * wide, first + at as f32 * wide),
        };
        // Once the strip is laid out with the tab in it.
        drop(set_timeout(Duration::ZERO, move || {
            let from = offset.get_untracked();
            let last = (all - room).max(0.);
            // Clear of the fade, where there is more beyond.
            let to =
                from.max(end + size::TAB_FADE - room).min(start - size::TAB_FADE).clamp(0., last);
            if (to - from).abs() > 0.5 {
                tabs.scroll_to(point(px(to), px(0.)), !reduce_motion())
            }
        }))
    })
}
/// What a tab's menu does, with the one that closes it where it can be.
fn commands(s: State, close: Option<Rc<dyn Fn()>>) -> Vec<Command> {
    let close = close.map(|close| {
        Command::new("タブを閉じる", move || close()).keys(move || s.key_name(Action::CloseTab))
    });
    let reopen = Command::new(Action::ReopenTab.name(), move || s.reopen_closed())
        .keys(move || s.key_name(Action::ReopenTab))
        .enabled(move || s.can_reopen());
    close.into_iter().chain([reopen]).collect()
}
fn shelf_tab(s: State, widths: Widths, h: Shelf) -> impl IntoElement {
    let name = computed(move || h.name());
    let face = Face {
        glyph: Glyph::Shelf,
        name: Rc::new(move || name.get().into()),
        place: Rc::new(move || h.whereabouts().into()),
        page: Rc::new(|| "".into()),
        alike: Rc::new(move || {
            s.shelves.with(|all| all.iter().any(|o| o.id != h.id && o.name() == name.get()))
        }),
    };
    dynamic(move || {
        let close =
            (!widths.alone.get()).then(|| Rc::new(move || s.close_shelf(h.id)) as Rc<dyn Fn()>);
        let tab = ui::strip_tab(
            face.clone(),
            move || h.showing(),
            move || s.show_shelf(h.id),
            close.clone(),
            move || s.key_names(Action::CloseTab),
            move || widths.first(),
        );
        ui::with_menu(tab, commands(s, close))
    })
}
fn book_tab(s: State, widths: Widths, t: Tab) -> impl IntoElement {
    let close: Rc<dyn Fn()> = Rc::new(move || s.close(t.id));
    let (path, own, name) = (t.path.clone(), t.path.clone(), t.name.clone());
    let place: SharedString =
        path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default().into();
    let face = Face {
        glyph: Glyph::Book,
        name: Rc::new(move || t.name.clone().into()),
        place: Rc::new(move || place.clone()),
        page: Rc::new(move || s.page_apart(t.id, &own)),
        alike: Rc::new(move || {
            s.tabs.with(|all| all.iter().any(|o| o.id != t.id && o.name == name))
        }),
    };
    let tab = ui::strip_tab(
        face,
        move || s.active.get() == Some(t.id),
        move || s.active.set(Some(t.id)),
        Some(close.clone()),
        move || s.key_names(Action::CloseTab),
        move || widths.each.get(),
    );
    let there = path.clone();
    let mut commands = commands(s, Some(close));
    commands.extend([
        Command::new(Action::DuplicateTab.name(), move || s.duplicate(t.id))
            .keys(move || s.key_name(Action::DuplicateTab)),
        Command::new("エクスプローラーで表示", move || s.reveal(there.clone())).apart(),
        reader::rename_command(s, path.clone()),
        reader::move_command(s, path),
    ]);
    ui::with_menu(tab, commands)
}

/// The strip's empty part. In full screen, dragging it takes the window out.
fn grip(s: State) -> View {
    /// How far a press moves before it drags, in points.
    const SLOP: f32 = 4.;
    let window = current_window();
    // Where the pointer last was over it with no button down: a drag that
    // began elsewhere has no such place.
    let from = Rc::new(Cell::new(None::<nsh_core::geometry::Point<Points>>));
    let held = Rc::new(Cell::new(None::<carry::Grip>));
    effect({
        let held = held.clone();
        move || {
            if !s.full()
                && let Some(grip) = held.take()
            {
                grip.carry()
            }
        }
    });
    let take = {
        let from = from.clone();
        move || {
            from.set(None);
            held.set(carry::Grip::take());
            window.set_mode(WindowMode::Normal)
        }
    };
    let taken = take.clone();
    let over = from.clone();
    let drags = move |e: &MouseEvent| {
        e.pressed_button == Some(MouseButton::Left)
            && from.get().is_some()
            && untracked(|| s.full())
    };
    let left = drags.clone();
    view()
        .test_id("grip")
        .flex_1()
        .min_w(px(GRIP))
        .h_full()
        // A quick drag is out of the strip by the next event.
        .on_mouse_leave({
            let over = over.clone();
            move |e: &MouseEvent| {
                if left(e) {
                    taken()
                }
                over.set(None)
            }
        })
        .on_mouse_move(move |e: &MouseEvent| {
            let at = e.page_position;
            if e.pressed_button.is_none() {
                over.set(Some(at))
            } else if drags(e)
                && over.get().is_some_and(|was| {
                    (at.x.0 - was.x.0).abs().max((at.y.0 - was.y.0).abs()) > SLOP
                })
            {
                take()
            }
        })
}
