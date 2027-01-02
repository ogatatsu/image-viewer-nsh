//! A shelf: the registered folders, and their books as covers.
use crate::data::library;
use crate::data::store::Sort;
use crate::grid;
use crate::keys::Action;
use crate::state::Place;
use crate::tab::Shelf;
use crate::ui::{self, Command, Glyph, Tool, size};
use nsh_core::prelude::*;
use std::path::PathBuf;
use std::rc::Rc;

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
                    view()
                        .flex_1()
                        .min_h_0()
                        .flex_row()
                        .child(grid::books(h, room))
                        .child(when(detailed, move || crate::details::details(h))),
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
        let missing =
            move || at.with(|p| matches!(p, Place::Folder(f) if s.missing.with(|m| m.contains(f))));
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
        .child(scroll().flex_1().child(
            view().p_2().gap_0p5().child(row(Place::All)).child(row(Place::Favorites)).child(each(
                move || s.settings.with(|s| s.folders.clone()),
                |f: &PathBuf| f.clone(),
                move |f, _| row(Place::Folder(f.get_untracked())),
            )),
        ))
        .child(
            view()
                .p_2()
                .gap_1()
                .flex_row()
                .child(
                    ui::text_button(
                        "フォルダを登録…",
                        Some(Glyph::FolderPlus),
                        false,
                        move || s.ask_folders(),
                    )
                    .flex_1(),
                )
                .child(ui::tool(
                    Tool::new("ファイル操作の履歴…", Glyph::History),
                    move || s.history_open.set(true),
                )),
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
            ui::tool(Tool::favorite(move || all.get()), move || h.flip_chosen())
                .disabled(move || count.get() == 0),
        )
        .child(
            when(h.wide, move || {
                ui::tools()
                    .child(
                        ui::text_button("移動…", Some(Glyph::Move), false, move || {
                            h.move_chosen()
                        })
                        .disabled(move || !able.get()),
                    )
                    .child(ui::danger_button(
                        "削除…",
                        move || able.get(),
                        move || h.delete_chosen(),
                    ))
            })
            .otherwise(move || {
                ui::tools()
                    .child(
                        ui::tool(
                            Tool::new("移動…", Glyph::Move)
                                .keys(move || s.key_names(Action::ShelfMove)),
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
                    if s.scanning.get() {
                        "フォルダを調べています"
                    } else {
                        "再読み込み"
                    }
                    .into()
                }),
                busy: Some(Rc::new(move || s.scanning.get())),
                ..Tool::new("", Glyph::Refresh).keys(move || s.key_names(Action::Rescan))
            },
            move || s.refresh(),
        ))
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
pub fn nothing(h: Shelf) -> impl IntoElement {
    let s = h.state;
    dynamic(move || {
        if s.settings.with(|s| s.folders.is_empty()) {
            ui::empty(
                Glyph::Shelf,
                "漫画のフォルダを登録してください",
                "登録したフォルダの中にある ZIP・RAR・7z のアーカイブと、画像の入ったフォルダが並びます。ここにフォルダをドロップしても登録できます。",
                vec![
                    ui::text_button(
                        "フォルダを登録…",
                        Some(Glyph::FolderPlus),
                        true,
                        move || s.ask_folders(),
                    )
                    .into_element(),
                    ui::text_button("ファイルを開く…", None, false, move || s.ask_books())
                        .into_element(),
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
                move || {
                    SharedString::from(format!(
                        "「{}」を含む本はありません。",
                        h.query.get().trim()
                    ))
                },
                vec![
                    ui::text_button("検索を消す", None, false, move || {
                        h.query.set(String::new())
                    })
                    .into_element(),
                ],
            )
        } else if unplugged(h) {
            let folder = h.place.with(|p| match p {
                Place::Folder(f) => Some(f.clone()),
                _ => None,
            });
            let mut about = String::from(
                "ドライブが接続されていないか、フォルダが移動された可能性があります。接続してから、もう一度読み込んでください。",
            );
            if folder.is_some() {
                about += "もう使わないフォルダは、登録を解除できます。"
            }
            let again =
                ui::text_button("再読み込み", Some(Glyph::Refresh), false, move || {
                    s.refresh()
                });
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
