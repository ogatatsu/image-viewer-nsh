//! What is done to the books' files: where they are to go, how far a move
//! is, how it ended, and the list of all of it.
use crate::data::clock;
use crate::data::history::{self, Act, Entry};
use crate::data::library;
use crate::state::{Notice, Pick, State};
use crate::ui::{self, Glyph};
use nsh_core::prelude::*;
use nsh_core::keymap::When;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Asks which registered folder the books go to. Choosing one is the answer.
pub fn picker(s: State, pick: Pick) -> impl IntoElement {
    let books = pick.books;
    let title = match &books[..] {
        [one] => format!("「{}」の移動先", one.name),
        many => format!("{}冊の移動先", many.len()),
    };
    let missing = s.missing.get_untracked();
    let folders: Vec<_> = s
        .settings
        .with_untracked(|s| s.folders.clone())
        .into_iter()
        .map(|folder| {
            let note = if missing.contains(&folder) {
                "未接続"
            } else if books.iter().all(|b| b.path.parent() == Some(&folder)) {
                "今の場所"
            } else {
                ""
            };
            (folder, note, element_ref())
        })
        .collect();
    let open: Rc<Vec<ElementRef>> =
        Rc::new(folders.iter().filter(|(_, note, _)| note.is_empty()).map(|(_, _, r)| *r).collect());
    let current = signal(0usize);
    for (i, row) in open.iter().enumerate() {
        row.on_focus_in(move || current.set(i))
    }
    if let Some(first) = open.first().copied() {
        // Once the dialog has given the focus to its first button.
        drop(set_timeout(Duration::from_millis(30), move || first.focus()))
    }
    let options = KeyOptions { when: When::Always, repeat: true, ..Default::default() };
    for (key, by) in [("up", -1), ("down", 1)] {
        let open = open.clone();
        on_key_with(key, options, move |_| {
            let to = current.get_untracked().saturating_add_signed(by).min(open.len().saturating_sub(1));
            if let Some(row) = open.get(to) {
                row.focus()
            }
        });
    }
    let hint = if open.is_empty() {
        "ほかのフォルダへ移すには、先にそのフォルダを登録してください。"
    } else {
        "選ぶとすぐに、そのフォルダの直下へ移動します。"
    };
    let close = move || s.picking.set(None);
    let rows = folders.into_iter().map(move |(folder, note, handle)| {
        let (name, path) = (library::name(&folder), folder.to_string_lossy().into_owned());
        ui::place_row(name, path, note, move || s.move_to(&folder))
            .disabled(!note.is_empty())
            .element_ref(&handle)
    });
    ui::small_dialog(
        title,
        close,
        view().gap_0p5().children(rows),
        ui::bar()
            .child(ui::caption(hint).flex_1())
            .child(ui::text_button("キャンセル", None, false, close)),
    )
}

/// Over a corner of the window: the move under way, or what it came to.
pub fn cards(s: State) -> impl IntoElement {
    let late = overdue(computed(move || s.moving.with(|m| m.is_some())));
    let at_bin = computed(move || s.deleting.get() > 0);
    let slow = overdue(at_bin);
    ui::corner(move || s.active.get().is_some())
        .child(when(late, move || progress(s)))
        // At once if the window waits for it.
        .child(when(move || at_bin.get() && (slow.get() || s.closing.get()), move || {
            dynamic(move || {
                let many = s.deleting.get_untracked();
                let mut text = if s.restoring.get_untracked() {
                    format!("{many}冊をごみ箱から戻しています。")
                } else {
                    format!("{many}冊をごみ箱へ移しています。")
                };
                if s.closing.get() {
                    text += "終わると閉じます。"
                }
                ui::card(|| false, Some(text.clone())).child(
                    ui::card_row()
                        .child(ui::spinning(|| true))
                        .child(ui::body(text).flex_1().min_w_0()),
                )
            })
        }))
        .child(dynamic(move || s.notice.get().map(|n| notice(s, n))))
        .child(when(s.tell_unsaved, move || unsaved(s)))
}
/// Stays until it is closed or all is saved.
fn unsaved(s: State) -> impl IntoElement {
    let text = "変更や履歴を保存できませんでした。空き容量が足りないか、ほかのアプリがファイルを使っている可能性があります。";
    let hide = move || s.tell_unsaved.set(false);
    ui::card(|| false, Some(text.into()))
        .child(
            ui::card_row()
                .child(ui::body(text).flex_1().min_w_0())
                .child(ui::tool(ui::Tool::new("知らせを閉じる", Glyph::Close), hide)),
        )
        // It comes back if that fails too.
        .child(ui::card_row().child(ui::text_button("もう一度保存", None, false, move || {
            hide();
            s.save()
        })))
}
/// Whether `on` has lasted a while. Most moves and deletions are over before.
fn overdue(on: Memo<bool>) -> Signal<bool> {
    const LATE: Duration = Duration::from_millis(300);
    let late = signal(false);
    let turn = signal(0u64);
    effect(move || {
        let on = on.get();
        // The wait of one before is not that of this one.
        let mine = turn.get_untracked() + 1;
        turn.set(mine);
        if on {
            drop(set_timeout(LATE, move || {
                if turn.get_untracked() == mine {
                    late.set(true)
                }
            }))
        } else {
            late.set(false)
        }
    });
    late
}
fn progress(s: State) -> impl IntoElement {
    let now = move || s.moving.get();
    let said = move || -> SharedString {
        let Some(p) = now() else { return "".into() };
        let what = if p.undo { "元の場所へ戻しています" } else { "移動しています" };
        match p.many {
            _ if p.stopping => "中止しています…".into(),
            0 | 1 => what.into(),
            many => format!("{what}（{} / {many}冊）", p.at).into(),
        }
    };
    ui::card(|| false, None)
        .child(
            ui::card_row()
                .child(ui::body(said).flex_1().min_w_0())
                .child(ui::plain_button(
                    "中止",
                    move || now().is_some_and(|p| !p.stopping),
                    move || s.stop_moving(),
                )),
        )
        .child(ui::caption(move || now().map(|p| p.name).unwrap_or_default()).truncate())
        .child(ui::progress("移動の進み具合", move || now().map_or(0., |p| p.done)))
}
fn notice(s: State, n: Notice) -> impl IntoElement {
    /// How long it stays while nobody is at it.
    const STAY: Duration = Duration::from_secs(10);
    let (over, within, leaving) = (signal(false), signal(false), signal(false));
    let gone = move || {
        leaving.set(true);
        let after = Duration::from_millis(ui::motion(ui::MEDIUM)() as u64);
        drop(set_timeout(after, move || {
            if s.notice.with_untracked(|now| now.as_ref().is_some_and(|now| now.id == n.id)) {
                s.notice.set(None)
            }
        }))
    };
    // The time runs only while the pointer and the keyboard are elsewhere,
    // and nothing lies over it.
    let (left, turn) = (stored(STAY), signal(0u64));
    let since = stored(None::<Instant>);
    effect(move || {
        let held = over.get() || within.get() || s.in_dialog() || s.asked.get();
        let mine = turn.get_untracked() + 1;
        turn.set(mine);
        if let Some(since) = since.replace(None) {
            left.replace(left.get().saturating_sub(since.elapsed()));
        }
        if held {
            return;
        }
        since.replace(Some(Instant::now()));
        spawn(async move {
            timer(left.get()).await;
            if turn.get_untracked() == mine {
                gone()
            }
        });
    });
    let handle = element_ref();
    handle.on_focus_in(move || within.set(true));
    handle.on_focus_out(move || within.set(false));
    let undo = n.can_undo().then(|| {
        ui::text_button("元に戻す", Some(Glyph::Undo), false, move || {
            s.undo();
            // The button goes with the focus it had.
            if s.active.get_untracked().is_none() {
                s.here().back.update(|n| *n += 1)
            }
        })
    });
    ui::card(move || leaving.get(), Some(n.text.clone())).child(
        ui::card_row()
            .element_ref(&handle)
            .on_mouse_enter(move |_: &MouseEvent| over.set(true))
            .on_mouse_leave(move |_: &MouseEvent| over.set(false))
            .child(ui::body(n.text).flex_1().min_w_0())
            .children(undo)
            .child(ui::tool(ui::Tool::new("知らせを閉じる", Glyph::Close), gone)),
    )
}

/// Every book moved or deleted, the latest first.
pub fn history(s: State) -> impl IntoElement {
    let entries = signal(None::<Result<Rc<Vec<Entry>>, ()>>);
    effect(move || {
        s.logged.get();
        let file = s.history_file();
        spawn(async move {
            let read = blocking(move || history::read(&file)).await;
            entries.set(Some(match read {
                Ok(Ok(all)) => Ok(Rc::new(all)),
                other => {
                    log::warn!("history: {other:?}");
                    Err(())
                }
            }))
        });
    });
    let count = computed(move || entries.with(|e| e.as_ref().map_or(0, |e| e.as_ref().map_or(0, |e| e.len()))));
    let close = move || s.history_open.set(false);
    let clear = move || {
        spawn(async move {
            let answer = nsh_base::alert_dialog()
                .title("移動と削除の履歴をすべて消しますか？")
                .description("消した履歴は元に戻せません。本のファイルはそのまま残ります。")
                .cancel("cancel", "キャンセル")
                .destructive("clear", "履歴を消す")
                .close_on_escape(true)
                .show()
                .await;
            if answer.is_ok_and(|a| a.action.as_deref() == Some("clear")) {
                let file = s.history_file();
                match blocking(move || history::clear(&file)).await {
                    Ok(Ok(())) => s.forget_log(),
                    other => log::warn!("history: {other:?}"),
                }
                s.logged.update(|n| *n += 1)
            }
        });
    };
    let rows = move || {
        list(move || count.get(), move |at| {
            let entry = computed(move || {
                entries.with(|e| e.as_ref()?.as_ref().ok()?.get(at.index()).cloned())
            });
            row(entry)
        })
        .estimated_item_size(px(76.))
        .label("移動と削除の履歴")
        .test_id("history")
        .flex_1()
    };
    let none = move || {
        dynamic(move || match entries.get() {
            None => view().flex_1().into_element(),
            Some(Ok(_)) => ui::empty(
                Glyph::History,
                "履歴はまだありません",
                "本を移動したり削除したりすると、ここに記録が残ります。",
                vec![],
            )
            .into_element(),
            Some(Err(())) => ui::empty(
                Glyph::Alert,
                "履歴を読み込めませんでした",
                "ほかのアプリが履歴のファイルを使っている可能性があります。しばらくしてから開き直してください。",
                vec![],
            )
            .into_element(),
        })
    };
    ui::list_dialog(
        "移動と削除の履歴",
        close,
        view().flex_1().min_h_0().child(when(move || count.get() > 0, rows).otherwise(none)),
        ui::bar()
            .child(ui::text_button("履歴を消す…", None, false, clear).disabled(move || count.get() == 0))
            .child(view().flex_1())
            .child(ui::text_button("閉じる", None, false, close)),
    )
}
fn row(entry: Memo<Option<Entry>>) -> View {
    let of = move |show: fn(&Entry) -> String| -> SharedString {
        entry.with(|e| e.as_ref().map(show).unwrap_or_default()).into()
    };
    let folder = |p: &PathBuf| p.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    ui::log_row(
        move || {
            entry.with(|e| match e {
                Some(Entry { why: Some(_), .. }) => Glyph::Alert,
                Some(Entry { act: Act::Move, .. }) | None => Glyph::Move,
                Some(Entry { act: Act::Undo | Act::Restore, .. }) => Glyph::Undo,
                Some(Entry { act: Act::Delete, .. }) => Glyph::Trash,
            })
        },
        move || of(|e| library::name(&e.from)),
        move || of(|e| clock::local(e.at).unwrap_or_default()),
        move || {
            of(|e| match (e.act, &e.why) {
                (Act::Move, None) => "移動しました",
                (Act::Move, Some(_)) => "移動できませんでした",
                (Act::Undo, None) => "元の場所へ戻しました",
                (Act::Undo, Some(_)) => "元の場所へ戻せませんでした",
                (Act::Delete, None) => "ごみ箱へ移しました",
                (Act::Delete, Some(_)) => "削除できませんでした",
                (Act::Restore, None) => "ごみ箱から元の場所へ戻しました",
                (Act::Restore, Some(_)) => "ごみ箱から戻せませんでした",
            }
            .into())
        },
        move || of(|e| e.why.clone().unwrap_or_default()),
        move || {
            entry.with(|e| {
                let Some(e) = e else { return "".into() };
                match &e.to {
                    Some(to) => format!("{}\n→ {}", folder(&e.from), folder(to)).into(),
                    None => folder(&e.from).into(),
                }
            })
        },
    )
}
