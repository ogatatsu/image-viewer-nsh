//! What is known of the book the shelf's keys act on, beside the covers.
use crate::data::archive::{self, Facts};
use crate::data::clock;
use crate::data::library::{self, Item};
use crate::keys::Action;
use crate::state;
use crate::tab::Shelf;
use crate::ui::{self, Glyph, Tool};
use nsh_core::prelude::*;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long the choice rests before the files are looked at.
const REST: Duration = Duration::from_millis(120);
/// What a book's file says of it, once it is read.
type Found = Option<Result<Facts, archive::Error>>;

pub fn details(h: Shelf) -> View {
    // The chosen books are what the bar's buttons act on, not the one in
    // focus: the panel tells of them, of several together.
    let chosen = computed(move || if h.choosing.get() { h.chosen_shown() } else { vec![] });
    let several = computed(move || chosen.with(|c| if c.len() > 1 { c.clone() } else { vec![] }));
    let book = computed(move || match chosen.with(|c| c.first().cloned()) {
        Some(one) => Some(one),
        None => h.focused.get(),
    });
    let one = One { h, book, facts: facts_of(book) };
    ui::side_panel("詳細").child(
        when(move || several.with(|b| b.len() > 1), move || together(several))
            .otherwise(move || when(move || book.with(|i| i.is_some()), move || one.view())),
    )
}
/// Read from the file itself, a moment after the focus rests on it.
fn facts_of(book: Memo<Option<Item>>) -> Signal<Found> {
    let facts = signal(None);
    let turn = signal(0u64);
    effect(move || {
        let item = book.get();
        untracked(|| {
            turn.update(|t| *t += 1);
            facts.set(None)
        });
        let (mine, Some(item)) = (turn.get_untracked(), item) else { return };
        spawn(async move {
            timer(REST).await;
            if turn.get_untracked() != mine {
                return;
            }
            let found = blocking(move || archive::facts(&item.path)).await;
            if turn.get_untracked() == mine {
                // What reads an archive's index may panic on a broken one.
                facts.set(Some(found.unwrap_or(Err(archive::Error::Broken))))
            }
        });
    });
    facts
}

/// One book: its cover, what can be done with it, and its facts.
#[derive(Clone, Copy)]
struct One {
    h: Shelf,
    book: Memo<Option<Item>>,
    facts: Signal<Found>,
}
impl One {
    /// Something of the book, or the default if there is none.
    fn of<T: Default>(self, what: impl FnOnce(&Item) -> T) -> T {
        self.book.with(|i| i.as_ref().map(what).unwrap_or_default())
    }
    /// Does something with the book that is there now.
    fn with(self, run: impl FnOnce(PathBuf)) {
        if let Some(path) = self.book.with_untracked(|i| i.as_ref().map(|i| i.path.clone())) {
            run(path)
        }
    }

    fn view(self) -> View {
        let s = self.h.state;
        let cover = move || self.of(|i| Some(s.cover_file(i)));
        let made = move |file: &PathBuf| s.covers.with(|c| c.get(file).copied());
        let picture = move || {
            cover().filter(|f| made(f) == Some(true)).map(|f| f.to_string_lossy().into_owned())
        };
        let failed = move || cover().is_some_and(|f| made(&f) == Some(false));
        view()
            .gap_3()
            .child(ui::preview(picture, failed))
            .child(ui::heading(move || self.of(|i| SharedString::from(i.name.clone()))))
            .child(self.buttons())
            .children(self.list())
    }
    fn buttons(self) -> View {
        let Self { h, .. } = self;
        let s = h.state;
        let favorite = move || self.of(|i| s.is_favorite(&i.path));
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(ui::text_button("開く", None, true, move || {
                self.with(|path| h.open(&path, false))
            }))
            .child(ui::tool(
                Tool {
                    selected: Some(Rc::new(favorite)),
                    ..Tool::favorite(favorite).keys(move || s.key_names(Action::ShelfFavorite))
                },
                move || self.with(|path| s.flip_favorite(&path)),
            ))
            .child(ui::tool(
                Tool::new("エクスプローラーで表示", Glyph::Folder),
                move || self.with(|path| s.reveal(path)),
            ))
    }
    /// What waits for the file says so quietly.
    fn known(self, show: fn(&Facts) -> String) -> SharedString {
        self.facts.with(|f| match f {
            None => "…".into(),
            Some(Ok(f)) => show(f).into(),
            Some(Err(_)) => "読み取れません".into(),
        })
    }
    fn size(self) -> SharedString {
        // An archive that cannot be read still has its size.
        let own = self.of(|i| i.size);
        if own > 0 && self.facts.with(|f| matches!(f, Some(Err(_)))) {
            return clock::bytes(own).into();
        }
        self.known(|f| clock::bytes(f.bytes))
    }
    fn list(self) -> [View; 6] {
        let s = self.h.state;
        let read = computed(move || {
            self.of(|i| s.reading.with(|r| r.get(&i.path).map(|r| r.read))).unwrap_or(0)
        });
        [
            ui::fact("ページ数", move || self.known(|f| format!("{}ページ", f.pages))),
            ui::fact("種類", move || self.known(|f| f.kind.into())),
            ui::fact("サイズ", move || self.size()),
            ui::fact("更新日時", move || {
                clock::local(self.of(|i| i.modified)).unwrap_or_default().into()
            }),
            ui::fact("最後に読んだ日時", move || match clock::local(read.get()) {
                Some(at) if read.get() > 0 => at.into(),
                _ => "まだ読んでいません".into(),
            }),
            ui::fact("場所", move || {
                let folder = self.of(|i| i.path.parent().map(|p| p.to_string_lossy().into_owned()));
                folder.unwrap_or_default().into()
            }),
        ]
    }
}

/// Several books: how many, how much they take, and which.
fn together(books: Memo<Vec<Item>>) -> View {
    /// The names listed; a shelf may have thousands.
    const NAMES: usize = 20;
    // Not known yet, or not to be told.
    let total = signal(None::<Option<u64>>);
    effect(move || {
        let books = books.get();
        untracked(|| total.set(None));
        // Others are chosen, or the panel is gone: nobody waits for the sum.
        let ended = Arc::new(AtomicBool::new(false));
        let end = ended.clone();
        cleanup(move || end.store(true, Ordering::Relaxed));
        spawn(async move {
            timer(REST).await;
            if ended.load(Ordering::Relaxed) {
                return;
            }
            let own = ended.clone();
            let sum = blocking(move || library::bytes(&books, &own)).await;
            if !ended.load(Ordering::Relaxed) {
                total.set(Some(sum.ok().flatten()))
            }
        });
    });
    view()
        .gap_3()
        .child(ui::heading(move || {
            SharedString::from(format!("選んだ{}冊", books.with(|b| b.len())))
        }))
        .child(ui::fact("合計サイズ", move || match total.get() {
            None => "…".into(),
            Some(None) => "読み取れません".into(),
            Some(Some(n)) => clock::bytes(n).into(),
        }))
        .child(ui::fact("タイトル", move || {
            books.with(|b| state::listed(b.iter().map(|b| b.name.as_str()), NAMES)).into()
        }))
}
