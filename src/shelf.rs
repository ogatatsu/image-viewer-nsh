//! A shelf: the registered folders, and their books as covers.
use crate::data::library::{self, Item};
use crate::data::store::Sort;
use crate::keys::{self, Action};
use crate::state::Place;
use crate::tab::Shelf;
use crate::ui::{self, Command, Cover, Glyph, Tool, size};
use nsh_core::element::ViewableItems;
use nsh_core::prelude::*;
use nsh_core::{AuxClickButton, AuxClickEvent};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

pub fn shelf(h: Shelf) -> View {
    let s = h.state;
    h.keep_listed();
    /// Narrower, the covers need all of it.
    const ROOM: f32 = 560.;
    /// Narrower, the bar has only the icons of some buttons.
    const WIDE: f32 = 660.;
    let detailed = computed(move || h.has_details() && s.settings.with(|s| s.details));
    // What the panel leaves the covers. It comes with the first book, and they
    // are laid out for it at once, not again after it.
    let whole = signal(0f32);
    let room = computed(move || whole.get() - if detailed.get() { size::PANEL } else { 0. });
    view()
        .absolute()
        .inset_0()
        .style_when(move || !h.showing(), |s| s.hidden())
        .flex_row()
        .child(sidebar(h))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .on_layout(move |b: &Bounds<Points>| {
                    let w = f32::from(b.size.width);
                    if w > 0. {
                        whole.set(w);
                        h.roomy.set(w >= ROOM);
                        h.wide.set(w >= WIDE)
                    }
                })
                .child(
                    ui::bar()
                        // It stays while books are chosen: it says what "all" is.
                        .child(ui::search("タイトルで検索", &h.search, h.query, move || {
                            // With no covers the focus would wait for some.
                            if untracked(|| !h.shown().is_empty()) {
                                h.to_covers.update(|n| *n += 1)
                            }
                        }))
                        .child(view().flex_1())
                        .child(when(h.choosing, move || chooser(h)).otherwise(move || toolbar(h))),
                )
                .child(
                    view().flex_1().min_h_0().flex_row().child(books(h, room)).child(when(
                        detailed,
                        move || crate::details::details(h),
                    )),
                ),
        )
}

fn sidebar(h: Shelf) -> View {
    let s = h.state;
    let row = move |place: Place| {
        let (name, glyph): (SharedString, _) = match &place {
            Place::All => ("すべて".into(), Glyph::Shelf),
            Place::Favorites => ("お気に入り".into(), Glyph::Star),
            Place::Folder(f) => (library::name(f).into(), Glyph::Folder),
        };
        let at = stored(place);
        let beside = move || s.open_shelf(at.with(|p| p.clone()));
        let missing = move || {
            at.with(|p| matches!(p, Place::Folder(f) if s.missing.with(|m| m.contains(f))))
        };
        let many = computed(move || {
            at.with(|p| s.items.with(|items| items.iter().filter(|i| s.is_in(i, p)).count()))
        });
        let row = ui::nav_row(
            glyph,
            move || name.clone(),
            move || -> SharedString {
                if missing() {
                    return "未接続".into();
                }
                many.get().to_string().into()
            },
            move || at.with(|p| h.place.with(|q| p == q)),
            move || h.place.set(at.with(|p| p.clone())),
        )
        .accessibility_description(move || -> SharedString {
            if missing() { "未接続".into() } else { format!("{}冊", many.get()).into() }
        })
        .on_mouse_up(move |e: &MouseEvent| {
            if e.button == Some(MouseButton::Middle) {
                beside()
            }
        });
        let mut commands = vec![Command::new("新しい本棚タブで開く", beside)];
        let Some(folder) = at.with(|p| match p {
            Place::Folder(f) => Some(f.clone()),
            _ => None,
        }) else {
            return ui::with_menu(row, commands);
        };
        let shown = folder.clone();
        let path: SharedString = folder.to_string_lossy().into_owned().into();
        commands.extend([
            Command::new("エクスプローラーで開く", move || s.reveal(shown.clone())),
            Command::new("登録を解除", move || s.remove_folder(&folder)).apart(),
        ]);
        ui::with_menu(row.tooltip(ui::tip(move || path.clone())), commands)
    };
    view()
        .w(px(size::SIDEBAR))
        .flex_none()
        .border_r_1()
        .border_color(|| nsh_base::theme().border)
        .child(
            scroll().flex_1().child(
                view().p_2().gap_0p5().child(row(Place::All)).child(row(Place::Favorites)).child(each(
                    move || s.settings.with(|s| s.folders.clone()),
                    |f: &PathBuf| f.clone(),
                    move |f, _| row(Place::Folder(f.get_untracked())),
                )),
            ),
        )
        .child(
            view()
                .p_2()
                .gap_1()
                .flex_row()
                .child(
                    ui::text_button("フォルダを登録…", Some(Glyph::FolderPlus), false, move || {
                        s.ask_folders()
                    })
                    .flex_1(),
                )
                .child(ui::tool(Tool::new("ファイル操作の履歴…", Glyph::History), move || {
                    s.history_open.set(true)
                })),
        )
}

/// In the bar while books are chosen, in place of the shelf's own tools.
fn chooser(h: Shelf) -> View {
    let s = h.state;
    let count = computed(move || h.chosen_shown().len());
    let all = computed(move || {
        let books = h.chosen_shown();
        !books.is_empty() && books.iter().all(|b| s.is_favorite(&b.path))
    });
    let none = computed(move || h.shown().is_empty());
    let able = computed(move || count.get() > 0 && !s.busy.get());
    ui::tools()
        .child(
            ui::body(move || match count.get() {
                0 => "本を選んでください".into(),
                n => SharedString::from(format!("{n}冊を選択中")),
            })
            .accessibility_live_region(|| nsh_core::LiveRegion::Polite),
        )
        .child(
            ui::text_button("すべて選択", None, false, move || h.choose_all())
                .disabled(move || none.get()),
        )
        // An icon as elsewhere: the search needs the room in a narrow window.
        .child(
            ui::tool(
                Tool {
                    label: Rc::new(move || ui::favorite_label(all.get()).into()),
                    glyph: Rc::new(move || if all.get() { Glyph::Starred } else { Glyph::Star }),
                    ..Tool::new("", Glyph::Star)
                },
                move || h.flip_chosen(),
            )
            .disabled(move || count.get() == 0),
        )
        .child(
            when(h.wide, move || {
                ui::tools()
                    .child(
                        ui::text_button("移動…", Some(Glyph::Move), false, move || h.move_chosen())
                            .disabled(move || !able.get()),
                    )
                    .child(ui::danger_button("削除…", move || able.get(), move || h.delete_chosen()))
            })
            .otherwise(move || {
                ui::tools()
                    .child(
                        ui::tool(
                            Tool::new("移動…", Glyph::Move).keys(move || s.key_names(Action::ShelfMove)),
                            move || h.move_chosen(),
                        )
                        .disabled(move || !able.get()),
                    )
                    .child(
                        ui::tool(
                            Tool::new("削除…", Glyph::Trash)
                                .keys(move || s.key_names(Action::ShelfDelete)),
                            move || h.delete_chosen(),
                        )
                        .disabled(move || !able.get()),
                    )
            }),
        )
        .child(ui::text_button("完了", None, false, move || h.choose(false)))
}

fn toolbar(h: Shelf) -> View {
    let s = h.state;
    let none = computed(move || h.shown().is_empty());
    let able = computed(move || h.has_details());
    ui::tools()
        .child(ui::segmented(
            "並べ替え",
            &[(Sort::Name, "名前"), (Sort::Updated, "更新日"), (Sort::Read, "最近読んだ")],
            move || h.sort.get(),
            move |sort| h.sort_by(sort),
        ))
        .child(
            ui::text_button("選択", None, false, move || h.choose(true))
                .disabled(move || none.get()),
        )
        // On only while the panel shows; off where it has no room or no book.
        .child(
            ui::tool(
                Tool {
                    selected: Some(Rc::new(move || able.get() && s.settings.with(|s| s.details))),
                    ..Tool::new("詳細", Glyph::Panel).keys(move || s.key_names(Action::Details))
                },
                move || h.flip_details(),
            )
            .disabled(move || !able.get()),
        )
        // The same button while it works: it keeps the focus.
        .child(ui::tool(
            Tool {
                label: Rc::new(move || {
                    if s.scanning.get() { "フォルダを調べています" } else { "再読み込み" }.into()
                }),
                busy: Some(Rc::new(move || s.scanning.get())),
                ..Tool::new("", Glyph::Refresh).keys(move || s.key_names(Action::Rescan))
            },
            move || s.refresh(),
        ))
}

fn books(h: Shelf, room: Memo<f32>) -> View {
    let s = h.state;
    let shown = computed(move || h.shown());
    let count = move || shown.with(|b| b.len());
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
    let visible = signal((0usize, 0usize));
    // The list's height.
    let height = signal(0f32);
    effect(move || {
        if !h.showing() {
            return;
        }
        let (from, to) = visible.get();
        let books = shown.get();
        let n = columns.get() as usize;
        let from = from.saturating_sub(n).min(books.len());
        s.in_view(&books[from..(to + 1 + 2 * n).max(5 * n).clamp(from, books.len())])
    });
    // The book the keys act on, and the one to give the focus.
    let current = signal(0usize);
    let focus_to = signal_with(None::<usize>, SignalEquals::Never);
    let handle = element_ref();
    let within = signal(false);
    // Whether the covers had the focus until a moment ago, or are about to.
    let keeps = signal(false);
    const MOMENT: Duration = Duration::from_millis(60);
    handle.on_focus_in(move || {
        within.set(true);
        keeps.set(true)
    });
    handle.on_focus_out(move || {
        within.set(false);
        drop(set_timeout(MOMENT, move || keeps.set(within.get_untracked())))
    });
    let held = h.held;
    let moved = signal(0u64);
    effect(move || {
        let (books, at) = (shown.get(), current.get());
        if let Some((was, path)) = held.get()
            && was == at
            && books.get(at).is_none_or(|b| b.path != path)
            && let Some(to) = books.iter().position(|b| b.path == path)
        {
            held.replace(Some((to, path)));
            h.focused.set(books.get(to).cloned());
            untracked(|| {
                moved.update(|n| *n += 1);
                current.set(to)
            });
            return;
        }
        // One that is gone leaves its place to the next.
        let book = books.get(at.min(books.len().saturating_sub(1))).cloned();
        if let Some(book) = &book {
            held.replace(Some((at, book.path.clone())));
        }
        h.focused.set(book)
    });
    // Another list starts at its top.
    effect(move || {
        h.place.get();
        h.query.get();
        h.sort.get();
        untracked(|| {
            held.replace(shown.with(|b| b.first().map(|b| (0, b.path.clone()))));
            current.set(0);
            if shown.with(|b| !b.is_empty()) {
                handle.scroll_to_index(0, percentage(0.), px(size::INSET), false)
            }
        })
    });
    // Scrolls no more than it takes to have the whole cover of the book the
    // keys act on in view, and not at all when it is. The list only guesses
    // the height of rows it has not shown yet, so how far it is scrolled says
    // nothing about which are in view: it is asked for the row at its top.
    let reveal = move || {
        drop(spawn(async move {
            let Some(first) = handle.measure_scroll_position().await else { return };
            // Of keys in quick succession the last one counts.
            let last = shown.with_untracked(|b| b.len()).saturating_sub(1);
            let to = current.get_untracked().min(last);
            let n = columns.get_untracked() as usize;
            let tall = width.get_untracked() * size::COVER_RATIO + size::COVER_GAP + size::CELL_TEXT;
            let rows = (to / n) as f32 - (first.index as usize / n) as f32;
            let top = rows * (tall + size::CELL_GAP) - first.offset.0;
            // Layout rounds to whole pixels.
            const SLACK: f32 = 2.;
            if top + SLACK < size::INSET {
                handle.scroll_to_index(to as u32, percentage(0.), px(size::INSET), false)
            } else if top + tall + size::INSET > height.get_untracked() + SLACK {
                handle.scroll_to_index(to as u32, percentage(1.), px(-size::INSET), false)
            }
        }))
    };
    let enter = move || {
        let last = shown.with_untracked(|b| b.len()).saturating_sub(1);
        let to = current.get_untracked().min(last);
        reveal();
        keeps.set(true);
        focus_to.set(Some(to))
    };
    // The list keeps the cell of the book in focus out of view, hidden, and
    // makes others as it scrolls to them: neither takes the focus until it
    // shows. One still waiting for it is told again then.
    effect(move || {
        let (from, to) = visible.get();
        untracked(|| {
            if let Some(at) = focus_to.get()
                && h.showing()
                && (from..=to).contains(&at)
            {
                focus_to.set(Some(at))
            }
        })
    });
    // Laid out anew at another width, in another order, or with books gone from
    // among them, they get back the focus they had.
    let many = computed(move || shown.with(|b| b.len()));
    effect(move || {
        columns.get();
        many.get();
        moved.get();
        if keeps.get_untracked() {
            drop(set_timeout(MOMENT, move || {
                if untracked(|| h.showing()) {
                    enter()
                }
            }))
        }
    });
    // The focus without a scroll: only where the book is in view. Elsewhere
    // the first arrow goes to it.
    let settle = move || {
        let at = current.get_untracked().min(many.get_untracked().saturating_sub(1));
        let (from, to) = visible.get_untracked();
        if (from..=to).contains(&at) {
            keeps.set(true);
            focus_to.set(Some(at))
        }
    };
    // The keys work as soon as the shelf shows. It is where it was scrolled to
    // when another tab took its place, or a dialog came over it.
    effect(move || {
        h.back.get();
        if h.showing() {
            untracked(settle)
        }
    });
    // The search takes it from covers still waiting for it.
    h.search.on_focus_in(move || {
        keeps.set(false);
        focus_to.set(None)
    });
    // And they take it from the search when asked.
    let asked = Cell::new(h.to_covers.get_untracked());
    effect(move || {
        let n = h.to_covers.get();
        if asked.replace(n) != n && untracked(|| h.showing()) {
            untracked(enter)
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
            if h.showing() && !within.get() {
                settle()
            }
        })
    });
    let go = move |key: &str, ctrl: bool, shift: bool| {
        // The first arrow comes back to the book there was.
        if !within.get_untracked() {
            return enter();
        }
        let (at, n) = (current.get_untracked(), columns.get_untracked() as usize);
        let last = shown.with_untracked(|b| b.len()).saturating_sub(1);
        let to = match key {
            "ArrowLeft" => at.saturating_sub(1),
            "ArrowRight" => (at + 1).min(last),
            "ArrowUp" => at.checked_sub(n).unwrap_or(at),
            "ArrowDown" => if at + n <= last { at + n } else { at },
            "Home" => 0,
            "End" => last,
            "PageUp" | "PageDown" => {
                let (from, until) = visible.get_untracked();
                let page = ((until + 1).saturating_sub(from) / n).saturating_sub(1).max(1) * n;
                if key == "PageUp" {
                    at.checked_sub(page).unwrap_or(at % n)
                } else {
                    (at + page).min(last)
                }
            }
            _ => return,
        };
        let books = shown.get_untracked();
        let (Some(from), Some(book)) = (books.get(at), books.get(to)) else { return };
        batch(|| {
            // As in Explorer: Shift chooses up to there, Ctrl only moves.
            if shift {
                h.choose_to(&from.path, &book.path, &books, ctrl)
            } else if !ctrl {
                h.anchor(&book.path)
            }
            current.set(to);
            focus_to.set(Some(to))
        });
        reveal()
    };
    effect(move || {
        if !h.showing() || s.in_dialog() {
            return;
        }
        for (key, name) in [
            ("left", "ArrowLeft"),
            ("right", "ArrowRight"),
            ("up", "ArrowUp"),
            ("down", "ArrowDown"),
            ("home", "Home"),
            ("end", "End"),
            ("pageup", "PageUp"),
            ("pagedown", "PageDown"),
        ] {
            for (held, ctrl, shift) in [
                ("", false, false),
                ("shift+", false, true),
                ("ctrl+", true, false),
                ("ctrl+shift+", true, true),
            ] {
                let options = KeyOptions { repeat: true, ..Default::default() };
                on_key_with(&format!("{held}{key}"), options, move |_| go(name, ctrl, shift))
            }
        }
        // Those for the book in focus, while the covers have it.
        let bind = |action: Action, run: fn(Shelf, Item)| {
            for key in s.keys.with(|k| keys::of(k, action)) {
                on_key(&key.to_string(), move |_| {
                    let at = current.get_untracked();
                    if within.get_untracked()
                        && let Some(item) = shown.with_untracked(|b| b.get(at).cloned())
                    {
                        run(h, item)
                    }
                })
            }
        };
        bind(Action::Toggle, |h, item| h.toggle(&item.path));
        bind(Action::ShelfFavorite, |h, item| {
            if untracked(|| h.chosen_shown().is_empty()) {
                h.state.flip_favorite(&item.path)
            } else {
                h.flip_chosen()
            }
        });
        // With books chosen the key is theirs, wherever the focus is.
        if !h.choosing.get() {
            bind(Action::ShelfDelete, delete);
            bind(Action::ShelfRename, |h, item| h.state.rename(item));
            bind(Action::ShelfMove, take_away)
        }
    });
    // Whether the chosen books are all favorites.
    let marked = computed(move || {
        shown.with(|b| {
            h.chosen.with(|c| b.iter().filter(|i| c.contains(&i.path)).all(|i| s.is_favorite(&i.path)))
        })
    });
    let grid = move || {
        list(count, move |at| cell(h, shown, width, at, current, focus_to, marked))
            .columns(columns.get())
            .keys(move || shown.with(|b| b.iter().map(|i| i.path.clone()).collect::<Vec<_>>()))
            .estimated_item_size(px(size::COVER * size::COVER_RATIO + size::CELL_TEXT + size::COVER_GAP))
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
            .element_ref(&handle)
            .flex_1()
    };
    view()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .on_layout(move |b: &Bounds<Points>| {
            if b.size.width.0 > 0. {
                height.set(b.size.height.0)
            }
        })
        // Not before the room is known: made in a single column and at once in
        // another number, the list would lose a book (NSH 0.12.0 drops what is
        // left to make after so many rounds, and never makes it again; mended in
        // longbridge/nsh#9176, after that release).
        .child(
            when(move || count() > 0, move || when(move || room.get() > 0., move || dynamic(grid)))
                .otherwise(move || nothing(h)),
        )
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
/// Whether the shelf may be empty only because a folder cannot be reached.
fn unplugged(h: Shelf) -> bool {
    let s = h.state;
    s.missing.with(|m| match h.place.get() {
        Place::Folder(f) => m.contains(&f),
        Place::All => !m.is_empty(),
        Place::Favorites => !m.is_empty() && s.favorites.with(|f| !f.is_empty()),
    })
}
/// Why the shelf is empty, and what to do about it.
fn nothing(h: Shelf) -> impl IntoElement {
    let s = h.state;
    dynamic(move || {
        if s.settings.with(|s| s.folders.is_empty()) {
            ui::empty(
                Glyph::Shelf,
                "漫画のフォルダを登録してください",
                "登録したフォルダの中にある ZIP・RAR・7z のアーカイブと、画像の入ったフォルダが並びます。ここにフォルダをドロップしても登録できます。",
                vec![
                    ui::text_button("フォルダを登録…", Some(Glyph::FolderPlus), true, move || s.ask_folders())
                        .into_element(),
                    ui::text_button("ファイルを開く…", None, false, move || s.ask_books()).into_element(),
                ],
            )
        } else if s.scanning.get() {
            view()
                .flex_1()
                .items_center()
                .justify_center()
                .child(ui::spinner("フォルダを調べています…"))
        } else if !h.query.with(|q| q.trim().is_empty()) {
            ui::empty(
                Glyph::Search,
                "見つかりません",
                move || SharedString::from(format!("「{}」を含む本はありません。", h.query.get().trim())),
                vec![
                    ui::text_button("検索を消す", None, false, move || h.query.set(String::new()))
                        .into_element(),
                ],
            )
        } else if unplugged(h) {
            let folder = h.place.with(|p| match p {
                Place::Folder(f) => Some(f.clone()),
                _ => None,
            });
            let mut about = String::from("ドライブが接続されていないか、フォルダが移動された可能性があります。接続してから、もう一度読み込んでください。");
            if folder.is_some() {
                about += "もう使わないフォルダは、登録を解除できます。"
            }
            let again = ui::text_button("再読み込み", Some(Glyph::Refresh), false, move || s.refresh());
            let mut actions = vec![again.into_element()];
            actions.extend(folder.map(|folder| {
                ui::text_button("登録を解除", None, false, move || {
                    s.remove_folder(&folder);
                    // The button goes with the focus it had.
                    h.back.update(|n| *n += 1)
                })
                .into_element()
            }));
            ui::empty(
                Glyph::Alert,
                if h.place.with(|p| *p == Place::Favorites) {
                    "お気に入りの本を表示できません"
                } else {
                    "フォルダに接続できません"
                },
                about,
                actions,
            )
        } else if h.place.with(|p| *p == Place::Favorites) {
            ui::empty(
                Glyph::Star,
                "お気に入りはまだありません",
                move || {
                    let mut how = String::from("表紙にマウスを重ねて星を押すと、ここに並びます。");
                    let key = s.key_name(Action::ShelfFavorite);
                    if !key.is_empty() {
                        how += &format!("矢印キーで本に移動して {key} を押しても追加できます。")
                    }
                    SharedString::from(how)
                },
                vec![],
            )
        } else {
            ui::empty(
                Glyph::Folder,
                "本がありません",
                "このフォルダには、対応するアーカイブも画像の入ったフォルダもありません。",
                vec![],
            )
        }
    })
}

/// A cell of the grid. The list uses it again for other books, so all it
/// shows and does is read from where it is now.
fn cell(
    h: Shelf,
    shown: Memo<Rc<Vec<Item>>>,
    width: Memo<f32>,
    at: Position,
    current: Signal<usize>,
    focus_to: Signal<Option<usize>>,
    marked: Memo<bool>,
) -> impl IntoElement {
    let s = h.state;
    let item = computed(move || shown.with(|b| b.get(at.index()).cloned()));
    let file = computed(move || item.with(|i| i.as_ref().map(|i| s.cover_file(i))));
    let made = computed(move || {
        file.with(|f| f.as_ref().and_then(|f| s.covers.with(|c| c.get(f).copied())))
    });
    let handle = element_ref();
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
    });
    let open = move |behind: bool| {
        if let Some(item) = item.get_untracked() {
            h.open(&item.path, behind)
        }
    };
    let delete = move || {
        if let Some(item) = item.get_untracked() {
            delete(h, item)
        }
    };
    let take_away = move || {
        if let Some(item) = item.get_untracked() {
            take_away(h, item)
        }
    };
    let rename = move || {
        if let Some(item) = item.get_untracked() {
            s.rename(item)
        }
    };
    let flip_favorite = move || {
        if let Some(item) = item.get_untracked() {
            s.flip_favorite(&item.path)
        }
    };
    let cover = ui::cover(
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
            chosen: Rc::new(move || {
                h.choosing.get().then(|| {
                    item.with(|i| i.as_ref().is_some_and(|i| h.chosen.with(|c| c.contains(&i.path))))
                })
            }),
            opened: Rc::new(move || {
                item.with(|i| i.as_ref().is_some_and(|i| s.is_open(&i.path)))
            }),
            favorite: Rc::new(move || {
                item.with(|i| i.as_ref().is_some_and(|i| s.is_favorite(&i.path)))
            }),
            flip_favorite: Rc::new(flip_favorite),
            favorite_keys: Rc::new(move || s.key_names(Action::ShelfFavorite)),
            width,
            stop: Rc::new(move || {
                current.get().min(shown.with(|b| b.len()).saturating_sub(1)) == at.index()
            }),
        },
        &handle,
    )
    .on_press(move |e: &PressEvent| {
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
            open(false)
        } else {
            h.anchor(&path)
        }
        current.set(at.index());
        if e.clicks > 0 {
            focus_to.set(Some(at.index()))
        }
    })
    .on_aux_click(move |e: &AuxClickEvent| {
        if e.button == AuxClickButton::Middle {
            open(true)
        }
    });
    let path = move || item.get_untracked().map(|i| i.path);
    // The menu of a chosen book is for all that are chosen, as deleting is.
    let chosen = move || {
        item.with(|i| i.as_ref().is_some_and(|i| h.chosen.with(|c| c.contains(&i.path))))
    };
    ui::with_menu(
        cover,
        vec![
            Command::new("開く", move || open(false)).keys(|| "Enter".into()),
            Command::new("別のタブで開いておく", move || open(true)),
            Command::new("標準のアプリで開く", move || {
                if let Some(path) = path() {
                    s.open_outside(path)
                }
            }),
            Command::new("エクスプローラーで表示", move || {
                if let Some(path) = path() {
                    s.reveal(path)
                }
            }),
            Command::named(
                move || {
                    let on = if chosen() {
                        marked.get()
                    } else {
                        item.with(|i| i.as_ref().is_some_and(|i| s.is_favorite(&i.path)))
                    };
                    ui::favorite_label(on).into()
                },
                move || if untracked(chosen) { h.flip_chosen() } else { flip_favorite() },
            )
            .keys(move || s.key_name(Action::ShelfFavorite))
            .apart(),
            Command::named(move || if chosen() { "選択を外す" } else { "選択" }.into(), move || {
                if let Some(path) = path() {
                    h.toggle(&path)
                }
            })
            .keys(move || s.key_name(Action::Toggle))
            .apart(),
            Command::new("名前を変更…", rename)
                .keys(move || s.key_name(Action::ShelfRename))
                // Several chosen books cannot have one name.
                .enabled(move || !s.busy.get() && !(chosen() && h.chosen_shown().len() > 1))
                .apart(),
            Command::new("別のフォルダへ移動…", take_away)
                .keys(move || s.key_name(Action::ShelfMove))
                .enabled(move || !s.busy.get()),
            Command::new("削除…", delete)
                .keys(move || s.key_name(Action::ShelfDelete))
                .enabled(move || !s.busy.get()),
        ],
    )
}
