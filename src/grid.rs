//! The books of a shelf as a grid of covers, and the keyboard focus in it.
use crate::data::library::Item;
use crate::keys::{self, Action};
use crate::shelf::nothing;
use crate::tab::Shelf;
use crate::ui::{self, Command, Cover, size};
use nsh_core::element::ViewableItems;
use nsh_core::prelude::*;
use nsh_core::{AuxClickButton, AuxClickEvent};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// How long the covers may be without the focus and still get it back, as they
/// are laid out anew.
const MOMENT: Duration = Duration::from_millis(60);

/// Where a key goes from a book.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Left,
    Right,
    Up,
    Down,
    First,
    Last,
    PageUp,
    PageDown,
}
const WAYS: [(&str, Way); 8] = [
    ("left", Way::Left),
    ("right", Way::Right),
    ("up", Way::Up),
    ("down", Way::Down),
    ("home", Way::First),
    ("end", Way::Last),
    ("pageup", Way::PageUp),
    ("pagedown", Way::PageDown),
];
impl Way {
    /// The book there from that `at`, in rows of `columns` up to the `last`
    /// one, with those from `visible.0` to `visible.1` in view.
    fn from(self, at: usize, columns: usize, last: usize, visible: (usize, usize)) -> usize {
        // The rows in view but for one, which stays to go on from.
        let page = || {
            let rows = (visible.1 + 1).saturating_sub(visible.0) / columns;
            rows.saturating_sub(1).max(1) * columns
        };
        match self {
            Self::Left => at.saturating_sub(1),
            Self::Right => (at + 1).min(last),
            Self::Up => at.checked_sub(columns).unwrap_or(at),
            Self::Down => {
                if at + columns <= last {
                    at + columns
                } else {
                    at
                }
            }
            Self::First => 0,
            Self::Last => last,
            Self::PageUp => at.checked_sub(page()).unwrap_or(at % columns),
            Self::PageDown => (at + page()).min(last),
        }
    }
}

pub fn books(h: Shelf, room: Memo<f32>) -> View {
    let g = Grid::new(h, room);
    g.ask_for_covers();
    g.hold_the_book();
    g.start_at_the_top();
    g.keep_the_focus();
    g.take_the_focus();
    g.bind_keys();
    view()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .on_layout(move |b: &Bounds<Points>| {
            if b.size.width.0 > 0. {
                g.height.set(b.size.height.0)
            }
        })
        // Not before the room is known: made in a single column and at once in
        // another number, the list would lose a book (NSH 0.12.0 drops what is
        // left to make after so many rounds, and never makes it again; mended in
        // longbridge/nsh#9176, after that release).
        .child(
            when(
                move || g.count() > 0,
                move || when(move || room.get() > 0., move || dynamic(move || g.covers())),
            )
            .otherwise(move || nothing(h)),
        )
}

#[derive(Clone, Copy)]
struct Grid {
    h: Shelf,
    shown: Memo<Rc<Vec<Item>>>,
    columns: Memo<u32>,
    /// Of a cover.
    width: Memo<f32>,
    /// The first and the last book in view.
    visible: Signal<(usize, usize)>,
    /// The list's height.
    height: Signal<f32>,
    /// The book the keys act on, and the one to give the focus.
    current: Signal<usize>,
    focus_to: Signal<Option<usize>>,
    list: ElementRef,
    /// Whether the covers have the focus.
    within: Signal<bool>,
    /// Whether they had it until a moment ago, or are about to.
    keeps: Signal<bool>,
    /// Counts the times the book in focus got another place.
    moved: Signal<u64>,
    /// Whether the chosen books are all favorites.
    marked: Memo<bool>,
}
impl Grid {
    fn new(h: Shelf, room: Memo<f32>) -> Self {
        let s = h.state;
        let shown = computed(move || h.shown());
        // As many columns as fit at the narrowest cover, sharing what is left.
        let columns = computed(move || {
            let room = room.get() - 2. * size::INSET;
            (((room + size::CELL_GAP) / (size::COVER + size::CELL_GAP)) as u32).max(1)
        });
        let width = computed(move || {
            let n = columns.get() as f32;
            let room = room.get() - 2. * size::INSET;
            ((room - (n - 1.) * size::CELL_GAP) / n).floor().max(1.)
        });
        let marked = computed(move || {
            shown.with(|b| {
                h.chosen.with(|c| {
                    b.iter().filter(|i| c.contains(&i.path)).all(|i| s.is_favorite(&i.path))
                })
            })
        });
        Self {
            h,
            shown,
            columns,
            width,
            visible: signal((0, 0)),
            height: signal(0.),
            current: signal(0),
            focus_to: signal_with(None, SignalEquals::Never),
            list: element_ref(),
            within: signal(false),
            keeps: signal(false),
            moved: signal(0),
            marked,
        }
    }
    fn count(self) -> usize {
        self.shown.with(|b| b.len())
    }
    /// The book the keys act on, or the last if there are fewer by now.
    fn at(self) -> usize {
        untracked(|| self.current.get().min(self.count().saturating_sub(1)))
    }

    /// The thumbnails of the books in view, and of those around them.
    fn ask_for_covers(self) {
        effect(move || {
            if !self.h.showing() {
                return;
            }
            let (from, to) = self.visible.get();
            let books = self.shown.get();
            let n = self.columns.get() as usize;
            let from = from.saturating_sub(n).min(books.len());
            let to = (to + 1 + 2 * n).max(5 * n).clamp(from, books.len());
            self.h.state.in_view(&books[from..to])
        })
    }
    /// Keeps the keys on the same book as others come before it, the order
    /// changes or it gets another name.
    fn hold_the_book(self) {
        let Self { h, shown, current, .. } = self;
        effect(move || {
            let (books, at) = (shown.get(), current.get());
            if let Some((was, path)) = h.held.get()
                && was == at
                && books.get(at).is_none_or(|b| b.path != path)
                && let Some(to) = books.iter().position(|b| b.path == path)
            {
                h.held.replace(Some((to, path)));
                h.focused.set(books.get(to).cloned());
                untracked(|| {
                    self.moved.update(|n| *n += 1);
                    current.set(to)
                });
                return;
            }
            // One that is gone leaves its place to the next.
            let book = books.get(at.min(books.len().saturating_sub(1))).cloned();
            if let Some(book) = &book {
                h.held.replace(Some((at, book.path.clone())));
            }
            h.focused.set(book)
        })
    }
    /// Another list starts at its top.
    fn start_at_the_top(self) {
        let Self { h, shown, .. } = self;
        effect(move || {
            h.place.get();
            h.query.get();
            h.sort.get();
            untracked(|| {
                h.held.replace(shown.with(|b| b.first().map(|b| (0, b.path.clone()))));
                self.current.set(0);
                if shown.with(|b| !b.is_empty()) {
                    self.list.scroll_to_index(0, percentage(0.), px(size::INSET), false)
                }
            })
        })
    }
    /// The covers keep the focus they have as the list makes them anew.
    fn keep_the_focus(self) {
        let Self { h, within, keeps, focus_to, .. } = self;
        self.list.on_focus_in(move || {
            within.set(true);
            keeps.set(true)
        });
        self.list.on_focus_out(move || {
            within.set(false);
            drop(set_timeout(MOMENT, move || keeps.set(within.get_untracked())))
        });
        // The list keeps the cell of the book in focus out of view, hidden, and
        // makes others as it scrolls to them: neither takes the focus until it
        // shows. One still waiting for it is told again then.
        effect(move || {
            let (from, to) = self.visible.get();
            untracked(|| {
                if let Some(at) = focus_to.get()
                    && h.showing()
                    && (from..=to).contains(&at)
                {
                    focus_to.set(Some(at))
                }
            })
        });
        // Laid out anew at another width, in another order, or with books gone
        // from among them, they get back the focus they had.
        let many = computed(move || self.count());
        effect(move || {
            self.columns.get();
            many.get();
            self.moved.get();
            if keeps.get_untracked() {
                drop(set_timeout(MOMENT, move || {
                    if untracked(|| h.showing()) {
                        self.enter()
                    }
                }))
            }
        })
    }
    /// The covers take the focus from elsewhere, and leave it to the search.
    fn take_the_focus(self) {
        let h = self.h;
        // The keys work as soon as the shelf shows. It is where it was scrolled to
        // when another tab took its place, or a dialog came over it.
        effect(move || {
            h.back.get();
            if h.showing() {
                untracked(|| self.settle())
            }
        });
        // The search takes it from covers still waiting for it.
        h.search.on_focus_in(move || {
            self.keeps.set(false);
            self.focus_to.set(None)
        });
        // And they take it from the search when asked.
        let asked = Cell::new(h.to_covers.get_untracked());
        effect(move || {
            let n = h.to_covers.get();
            if asked.replace(n) != n && untracked(|| h.showing()) {
                untracked(|| self.enter())
            }
        });
        // The bar changes as choosing begins and ends, and the button pressed goes
        // with it: its focus comes to the covers. They are not scrolled for it.
        let was = Cell::new(h.choosing.get_untracked());
        effect(move || {
            let on = h.choosing.get();
            if was.replace(on) == on {
                return;
            }
            untracked(|| {
                if h.showing() && !self.within.get() {
                    self.settle()
                }
            })
        })
    }

    /// Gives the focus to the book the keys act on, scrolled to it.
    fn enter(self) {
        let to = self.at();
        self.reveal();
        self.keeps.set(true);
        self.focus_to.set(Some(to))
    }
    /// The focus without a scroll: only where the book is in view. Elsewhere
    /// the first arrow goes to it.
    fn settle(self) {
        let at = self.at();
        let (from, to) = self.visible.get_untracked();
        if (from..=to).contains(&at) {
            self.keeps.set(true);
            self.focus_to.set(Some(at))
        }
    }
    /// Scrolls no more than it takes to have the whole cover of the book the
    /// keys act on in view, and not at all when it is. The list only guesses
    /// the height of rows it has not shown yet, so how far it is scrolled says
    /// nothing about which are in view: it is asked for the row at its top.
    fn reveal(self) {
        /// Layout rounds to whole pixels.
        const SLACK: f32 = 2.;
        let list = self.list;
        drop(spawn(async move {
            let Some(first) = list.measure_scroll_position().await else { return };
            // Of keys in quick succession the last one counts.
            let to = self.at();
            let n = self.columns.get_untracked() as usize;
            let tall =
                self.width.get_untracked() * size::COVER_RATIO + size::COVER_GAP + size::CELL_TEXT;
            let rows = (to / n) as f32 - (first.index as usize / n) as f32;
            let top = rows * (tall + size::CELL_GAP) - first.offset.0;
            if top + SLACK < size::INSET {
                list.scroll_to_index(to as u32, percentage(0.), px(size::INSET), false)
            } else if top + tall + size::INSET > self.height.get_untracked() + SLACK {
                list.scroll_to_index(to as u32, percentage(1.), px(-size::INSET), false)
            }
        }))
    }
    /// Takes the focus a key's way.
    fn go(self, way: Way, ctrl: bool, shift: bool) {
        // The first arrow comes back to the book there was.
        if !self.within.get_untracked() {
            return self.enter();
        }
        let at = self.current.get_untracked();
        let books = self.shown.get_untracked();
        let to = way.from(
            at,
            self.columns.get_untracked() as usize,
            books.len().saturating_sub(1),
            self.visible.get_untracked(),
        );
        let (Some(from), Some(book)) = (books.get(at), books.get(to)) else { return };
        batch(|| {
            // As in Explorer: Shift chooses up to there, Ctrl only moves.
            if shift {
                self.h.choose_to(&from.path, &book.path, &books, ctrl)
            } else if !ctrl {
                self.h.anchor(&book.path)
            }
            self.current.set(to);
            self.focus_to.set(Some(to))
        });
        self.reveal()
    }

    fn bind_keys(self) {
        let h = self.h;
        effect(move || {
            if !h.showing() || h.state.in_dialog() {
                return;
            }
            let options = KeyOptions { repeat: true, ..Default::default() };
            for (key, way) in WAYS {
                for (held, ctrl, shift) in [
                    ("", false, false),
                    ("shift+", false, true),
                    ("ctrl+", true, false),
                    ("ctrl+shift+", true, true),
                ] {
                    on_key_with(&format!("{held}{key}"), options, move |_| {
                        self.go(way, ctrl, shift)
                    })
                }
            }
            self.bind(Action::Toggle, |h, item| h.toggle(&item.path));
            self.bind(Action::ShelfFavorite, |h, item| {
                if untracked(|| h.chosen_shown().is_empty()) {
                    h.state.flip_favorite(&item.path)
                } else {
                    h.flip_chosen()
                }
            });
            // With books chosen the key is theirs, wherever the focus is.
            if !h.choosing.get() {
                self.bind(Action::ShelfDelete, delete);
                self.bind(Action::ShelfRename, |h, item| h.state.rename(item));
                self.bind(Action::ShelfMove, take_away)
            }
        })
    }
    /// Binds a command for the book in focus, while the covers have it.
    fn bind(self, action: Action, run: fn(Shelf, Item)) {
        for key in self.h.state.keys.with(|k| keys::of(k, action)) {
            on_key(&key.to_string(), move |_| {
                let at = self.current.get_untracked();
                if self.within.get_untracked()
                    && let Some(item) = self.shown.with_untracked(|b| b.get(at).cloned())
                {
                    run(self.h, item)
                }
            })
        }
    }

    fn covers(self) -> impl IntoElement {
        let Self { shown, visible, .. } = self;
        list(move || self.count(), move |at| CoverCell::new(self, at).view())
            .columns(self.columns.get())
            .keys(move || shown.with(|b| b.iter().map(|i| i.path.clone()).collect::<Vec<_>>()))
            .estimated_item_size(px(size::COVER * size::COVER_RATIO
                + size::CELL_TEXT
                + size::COVER_GAP))
            .content_padding(px(size::INSET))
            .column_gap(px(size::CELL_GAP))
            .row_gap(px(size::CELL_GAP))
            // The one place that gets long: a fast wheel goes far.
            .wheel_momentum(true)
            .on_viewable_items_change(move |v: &ViewableItems| {
                if let Some(range) = v.viewable {
                    visible.set(range)
                }
            })
            .label("本の一覧")
            .test_id("shelf")
            .element_ref(&self.list)
            .flex_1()
    }
}
/// Deletes a book, or if it is a chosen one all that are chosen.
fn delete(h: Shelf, item: Item) {
    if h.chosen.with_untracked(|c| c.contains(&item.path)) {
        h.delete_chosen()
    } else {
        h.state.delete(vec![item], None)
    }
}
/// The same for taking books to another folder.
fn take_away(h: Shelf, item: Item) {
    if h.chosen.with_untracked(|c| c.contains(&item.path)) {
        h.move_chosen()
    } else {
        h.state.pick(vec![item], None)
    }
}

/// A cell of the grid. The list uses it again for other books, so all it
/// shows and does is read from where it is now.
#[derive(Clone, Copy)]
struct CoverCell {
    g: Grid,
    at: Position,
    item: Memo<Option<Item>>,
}
impl CoverCell {
    fn new(g: Grid, at: Position) -> Self {
        Self { g, at, item: computed(move || g.shown.with(|b| b.get(at.index()).cloned())) }
    }
    /// Whether the book there is such a one.
    fn is(self, such: impl Fn(&Item) -> bool) -> bool {
        self.item.with(|i| i.as_ref().is_some_and(such))
    }
    fn is_chosen(self) -> bool {
        self.is(|i| self.g.h.chosen.with(|c| c.contains(&i.path)))
    }
    fn is_favorite(self) -> bool {
        self.is(|i| self.g.h.state.is_favorite(&i.path))
    }
    /// Does something with the book that is there now.
    fn with(self, run: impl FnOnce(Shelf, Item)) {
        if let Some(item) = self.item.get_untracked() {
            run(self.g.h, item)
        }
    }
    fn open(self, behind: bool) {
        self.with(|h, item| h.open(&item.path, behind))
    }
    fn flip_favorite(self) {
        self.with(|h, item| h.state.flip_favorite(&item.path))
    }

    fn view(self) -> impl IntoElement {
        let handle = element_ref();
        self.take_focus(handle);
        let cover = ui::cover(self.cover(), &handle)
            .on_press(move |e: &PressEvent| self.press(e))
            .on_aux_click(move |e: &AuxClickEvent| {
                if e.button == AuxClickButton::Middle {
                    self.open(true)
                }
            });
        ui::with_menu(cover, self.commands())
    }
    fn take_focus(self, handle: ElementRef) {
        let Self { g: Grid { current, focus_to, .. }, at, .. } = self;
        let focused = signal(false);
        handle.on_focus_in(move || {
            focused.set(true);
            focus_to.set(None);
            current.set(at.index())
        });
        handle.on_focus_out(move || focused.set(false));
        effect(move || {
            if focus_to.get() == Some(at.index()) {
                // It has it already, and will not be told of it again. Left
                // waiting, it would go to the next cover made in this place,
                // from the search that brought that one.
                if focused.get_untracked() {
                    focus_to.set(None);
                    return;
                }
                // `reveal` scrolls: the focus would again, for a margin of its own.
                handle.focus_in_place()
            }
        })
    }
    fn cover(self) -> Cover {
        let Self { g: Grid { h, current, width, .. }, at, item } = self;
        let s = h.state;
        let file = computed(move || item.with(|i| i.as_ref().map(|i| s.cover_file(i))));
        let made = computed(move || {
            file.with(|f| f.as_ref().and_then(|f| s.covers.with(|c| c.get(f).copied())))
        });
        Cover {
            title: Rc::new(move || {
                item.with(|i| i.as_ref().map(|i| i.name.clone().into()).unwrap_or_default())
            }),
            picture: Rc::new(move || {
                (made.get() == Some(true))
                    .then(|| file.with(|f| f.as_ref().map(|f| f.to_string_lossy().into_owned())))
                    .flatten()
            }),
            failed: Rc::new(move || made.get() == Some(false)),
            chosen: Rc::new(move || h.choosing.get().then(|| self.is_chosen())),
            opened: Rc::new(move || self.is(|i| s.is_open(&i.path))),
            favorite: Rc::new(move || self.is_favorite()),
            flip_favorite: Rc::new(move || self.flip_favorite()),
            favorite_keys: Rc::new(move || s.key_names(Action::ShelfFavorite)),
            width,
            stop: Rc::new(move || {
                current.get().min(self.g.count().saturating_sub(1)) == at.index()
            }),
        }
    }
    fn press(self, e: &PressEvent) {
        let Self { g: Grid { h, shown, current, focus_to, .. }, at, item } = self;
        let Some(path) = item.get_untracked().map(|i| i.path) else { return };
        // With Ctrl or Shift, Space and Enter are keys of their own or none.
        if e.clicks == 0 && (e.modifiers.ctrl || e.modifiers.shift) {
            return;
        }
        if e.modifiers.shift {
            let books = shown.get_untracked();
            let at = books.get(current.get_untracked()).map_or(&path, |i| &i.path);
            h.choose_to(at, &path, &books, e.modifiers.ctrl)
        } else if h.choosing.get_untracked() || e.modifiers.ctrl {
            h.toggle(&path)
        } else if e.clicks != 1 {
            // A double click, or no pointer at all: Enter, a screen reader.
            self.open(false)
        } else {
            h.anchor(&path)
        }
        current.set(at.index());
        if e.clicks > 0 {
            focus_to.set(Some(at.index()))
        }
    }
    /// The menu of a chosen book is for all that are chosen, as deleting is.
    fn commands(self) -> Vec<Command> {
        let Grid { h, marked, .. } = self.g;
        let s = h.state;
        vec![
            Command::new("開く", move || self.open(false)).keys(|| "Enter".into()),
            Command::new("別のタブで開いておく", move || self.open(true)),
            Command::new("標準のアプリで開く", move || {
                self.with(|h, item| h.state.open_outside(item.path))
            }),
            Command::new("エクスプローラーで表示", move || {
                self.with(|h, item| h.state.reveal(item.path))
            }),
            Command::named(
                move || {
                    let on = if self.is_chosen() { marked.get() } else { self.is_favorite() };
                    ui::favorite_label(on).into()
                },
                move || {
                    if untracked(|| self.is_chosen()) {
                        h.flip_chosen()
                    } else {
                        self.flip_favorite()
                    }
                },
            )
            .keys(move || s.key_name(Action::ShelfFavorite))
            .apart(),
            Command::named(
                move || if self.is_chosen() { "選択を外す" } else { "選択" }.into(),
                move || self.with(|h, item| h.toggle(&item.path)),
            )
            .keys(move || s.key_name(Action::Toggle))
            .apart(),
            Command::new("名前を変更…", move || self.with(|h, item| h.state.rename(item)))
                .keys(move || s.key_name(Action::ShelfRename))
                // Several chosen books cannot have one name.
                .enabled(move || !s.busy.get() && !(self.is_chosen() && h.chosen_shown().len() > 1))
                .apart(),
            Command::new("別のフォルダへ移動…", move || self.with(take_away))
                .keys(move || s.key_name(Action::ShelfMove))
                .enabled(move || !s.busy.get()),
            Command::new("削除…", move || self.with(delete))
                .keys(move || s.key_name(Action::ShelfDelete))
                .enabled(move || !s.busy.get()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eleven books in rows of four, the last one of three.
    #[test]
    fn keys_go_over_the_rows_and_stop_at_the_ends() {
        let go = |way: Way, at| way.from(at, 4, 10, (0, 10));
        assert_eq!([go(Way::Left, 4), go(Way::Left, 0)], [3, 0]);
        assert_eq!([go(Way::Right, 3), go(Way::Right, 10)], [4, 10]);
        assert_eq!([go(Way::Up, 6), go(Way::Up, 2)], [2, 2]);
        // There is none under the last of the second row.
        assert_eq!([go(Way::Down, 6), go(Way::Down, 7), go(Way::Down, 9)], [10, 7, 9]);
        assert_eq!([go(Way::First, 6), go(Way::Last, 6)], [0, 10]);
    }
    #[test]
    fn a_page_is_the_rows_in_view_but_for_one() {
        // Three rows in view: two on.
        let go = |way: Way, at| way.from(at, 4, 99, (40, 51));
        assert_eq!([go(Way::PageDown, 41), go(Way::PageDown, 97)], [49, 99]);
        assert_eq!([go(Way::PageUp, 41), go(Way::PageUp, 6)], [33, 2]);
        // Never less than one.
        assert_eq!(Way::PageDown.from(5, 4, 99, (4, 7)), 9);
        assert_eq!(Way::PageDown.from(0, 4, 0, (0, 0)), 0);
    }
}
