//! What is known of the book the shelf's keys act on, beside the covers.
use crate::data::archive::{self, Facts};
use crate::data::clock;
use crate::data::library::{self, Item};
use crate::keys::Action;
use crate::state;
use crate::tab::Shelf;
use crate::ui::{self, Glyph, Tool};
use nsh_core::prelude::*;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub fn details(h: Shelf) -> View {
    let s = h.state;
    // The chosen books are what the bar's buttons act on, not the one in
    // focus: the panel tells of them, of several together.
    let chosen = computed(move || if h.choosing.get() { h.chosen_shown() } else { vec![] });
    let several =
        computed(move || chosen.with(|c| if c.len() > 1 { c.clone() } else { vec![] }));
    let book = computed(move || match chosen.with(|c| c.first().cloned()) {
        Some(one) => Some(one),
        None => h.focused.get(),
    });
    // Read from the file itself, a moment after the focus rests on it.
    let facts = signal(None::<Result<Facts, String>>);
    let turn = signal(0u64);
    effect(move || {
        let item = book.get();
        untracked(|| {
            turn.update(|t| *t += 1);
            facts.set(None)
        });
        let (mine, Some(item)) = (turn.get_untracked(), item) else { return };
        spawn(async move {
            timer(Duration::from_millis(120)).await;
            if turn.get_untracked() != mine {
                return;
            }
            let found = blocking(move || archive::facts(&item.path)).await;
            if turn.get_untracked() == mine {
                // What reads an archive's index may panic on a broken one.
                facts.set(Some(found.unwrap_or_else(|_| Err("broken archive".into()))))
            }
        });
    });
    let read = computed(move || {
        book.with(|i| i.as_ref().and_then(|i| s.reading.with(|r| r.get(&i.path).map(|r| r.read))))
    });
    // What waits for the file says so quietly.
    let known = move |show: fn(&Facts) -> String| -> SharedString {
        facts.with(|f| match f {
            None => "…".into(),
            Some(Ok(f)) => show(f).into(),
            Some(Err(_)) => "読み取れません".into(),
        })
    };
    let path = move || book.with_untracked(|i| i.as_ref().map(|i| i.path.clone()));
    let picture = move || {
        let file = book.with(|i| i.as_ref().map(|i| s.cover_file(i)))?;
        (s.covers.with(|c| c.get(&file).copied()) == Some(true))
            .then(|| file.to_string_lossy().into_owned())
    };
    let failed = move || {
        let file = book.with(|i| i.as_ref().map(|i| s.cover_file(i)));
        file.is_some_and(|f| s.covers.with(|c| c.get(&f).copied()) == Some(false))
    };
    let favorite = move || book.with(|i| i.as_ref().is_some_and(|i| s.is_favorite(&i.path)));
    let title = move || -> SharedString {
        book.with(|i| i.as_ref().map(|i| i.name.clone().into()).unwrap_or_default())
    };
    let one = move || {
        when(
            move || book.with(|i| i.is_some()),
            move || {
                view()
                    .gap_3()
                    .child(ui::preview(picture, failed))
                    .child(ui::heading(title))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(ui::text_button("開く", None, true, move || {
                                if let Some(path) = path() {
                                    h.open(&path, false)
                                }
                            }))
                            .child(ui::tool(
                                Tool {
                                    label: Rc::new(move || ui::favorite_label(favorite()).into()),
                                    glyph: Rc::new(move || {
                                        if favorite() { Glyph::Starred } else { Glyph::Star }
                                    }),
                                    selected: Some(Rc::new(favorite)),
                                    ..Tool::new("", Glyph::Star)
                                        .keys(move || s.key_names(Action::ShelfFavorite))
                                },
                                move || {
                                    if let Some(path) = path() {
                                        s.flip_favorite(&path)
                                    }
                                },
                            ))
                            .child(ui::tool(
                                Tool::new("エクスプローラーで表示", Glyph::Folder),
                                move || {
                                    if let Some(path) = path() {
                                        s.reveal(path)
                                    }
                                },
                            )),
                    )
                    .child(ui::fact("ページ数", move || known(|f| format!("{}ページ", f.pages))))
                    .child(ui::fact("種類", move || known(|f| f.kind.into())))
                    .child(ui::fact("サイズ", move || {
                        // An archive that cannot be read still has its size.
                        let own = book.with(|i| i.as_ref().map_or(0, |i| i.size));
                        if own > 0 && facts.with(|f| matches!(f, Some(Err(_)))) {
                            return clock::bytes(own).into();
                        }
                        known(|f| clock::bytes(f.bytes))
                    }))
                    .child(ui::fact("更新日時", move || {
                        let at = book.with(|i| i.as_ref().map_or(0, |i| i.modified));
                        clock::local(at).unwrap_or_default().into()
                    }))
                    .child(ui::fact("最後に読んだ日時", move || {
                        let at = read.get().unwrap_or(0);
                        match clock::local(at) {
                            Some(at_text) if at > 0 => at_text.into(),
                            _ => "まだ読んでいません".into(),
                        }
                    }))
                    .child(ui::fact("場所", move || {
                        book.with(|i| {
                            i.as_ref()
                                .and_then(|i| i.path.parent())
                                .map(|p| p.to_string_lossy().into_owned().into())
                                .unwrap_or_default()
                        })
                    }))
            },
        )
    };
    ui::side_panel("詳細")
        .child(when(move || several.with(|b| b.len() > 1), move || together(several)).otherwise(one))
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
            timer(Duration::from_millis(120)).await;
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
        .child(ui::heading(move || SharedString::from(format!("選んだ{}冊", books.with(|b| b.len())))))
        .child(ui::fact("合計サイズ", move || match total.get() {
            None => "…".into(),
            Some(None) => "読み取れません".into(),
            Some(Some(n)) => clock::bytes(n).into(),
        }))
        .child(ui::fact("タイトル", move || {
            books.with(|b| state::listed(b.iter().map(|b| b.name.as_str()), NAMES)).into()
        }))
}
