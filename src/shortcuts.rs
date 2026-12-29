//! The dialog that changes the commands' keys.
use crate::keys::{self, Action, Area, Pressed};
use crate::state::State;
use crate::ui::{self, Glyph, Tool};
use nsh_core::KeyEvent;
use nsh_core::keymap::Keystroke;
use nsh_core::prelude::*;
use std::rc::Rc;
use std::time::Duration;

/// What the row of a command says under it.
#[derive(Clone, PartialEq)]
enum Note {
    Says(String),
    /// Others have the key: it can be taken from them.
    Taken(Keystroke, Vec<Action>),
}
#[derive(Clone, Copy)]
struct Editor {
    s: State,
    /// The command whose next key is being waited for.
    recording: Signal<Option<Action>>,
    note: Signal<Option<(Action, Note)>>,
}

pub fn dialog(s: State) -> impl IntoElement {
    let e = Editor { s, recording: signal(None), note: signal(None) };
    let close = move || s.keys_open.set(false);
    let sections = [
        (Area::Everywhere, "共通", ""),
        (
            Area::Shelf,
            "本棚",
            "矢印、Home / End、PageUp / PageDownでの移動と、Enter / Spaceで開く操作は変えられません。",
        ),
        (Area::Reader, "読んでいるとき", "F11の全画面と、Escで戻る操作は変えられません。全画面のキーは、本棚で使っていなければ本棚でも使えます。"),
    ];
    let changed = move || s.keys.with(|k| !k.is_empty());
    ui::dialog(
        "キーボードショートカット",
        close,
        view().gap_6().children(sections.map(|(area, name, detail)| {
            let rows = Action::ALL.iter().copied().filter(move |a| a.area() == area);
            view()
                .child(ui::heading(name).pb_1())
                .children((!detail.is_empty()).then(|| ui::caption(detail).pb_1()))
                .children(rows.map(move |a| row(e, a)))
        })),
        view()
            .flex_row()
            .items_center()
            .px(px(ui::size::INSET))
            .py_1()
            .child(ui::plain_button("すべて初期設定に戻す…", changed, move || {
                spawn(async move {
                    let answer = nsh_base::alert_dialog()
                        .title("すべてのショートカットを初期設定に戻しますか？")
                        .description("変更した割り当ては失われます。")
                        .cancel("cancel", "キャンセル")
                        .destructive("reset", "初期設定に戻す")
                        .close_on_escape(true)
                        .show()
                        .await;
                    if answer.is_ok_and(|a| a.action.as_deref() == Some("reset")) {
                        e.note.set(None);
                        s.change_keys(|k| k.clear())
                    }
                });
            }))
            .child(view().flex_1())
            .child(ui::text_button("閉じる", None, true, close)),
    )
}

fn row(e: Editor, action: Action) -> View {
    let s = e.s;
    let own = computed(move || s.keys.with(|k| keys::of(k, action)));
    let changed = move || s.keys.with(|k| k.contains_key(action.id()));
    let recording = move || e.recording.get() == Some(action);
    let add = element_ref();
    // The button is back in a moment, and with it the focus.
    let done = move || {
        e.recording.set(None);
        drop(set_timeout(Duration::from_millis(30), move || add.focus()))
    };
    let give = move |key: Keystroke| {
        e.note.set(None);
        s.change_keys(|k| keys::give(k, action, key))
    };
    let record = move |event: &KeyEvent| {
        let key = match keys::pressed(event) {
            Pressed::Held => return,
            Pressed::Unknown => {
                let why = "このキーは割り当てられません。".into();
                e.note.set(Some((action, Note::Says(why))));
                return done();
            }
            Pressed::Key(key) => key,
        };
        if key == ui::ESCAPE {
            return done();
        }
        if let Some(why) = keys::refused(action, key) {
            e.note.set(Some((action, Note::Says(why))));
        } else {
            let users = s.keys.with_untracked(|k| keys::users(k, action, key));
            if users.is_empty() {
                give(key)
            } else {
                e.note.set(Some((action, Note::Taken(key, users))))
            }
        }
        done()
    };
    let chips = move || {
        let own = own.get();
        let none = own.is_empty().then(|| ui::caption("なし"));
        view().flex_row().flex_wrap().justify_end().items_center().gap_1().children(none).children(
            own.into_iter().map(move |key| {
                ui::key_chip(keys::label(key), move || {
                    e.note.set(None);
                    s.change_keys(|k| {
                        let mut own = keys::of(k, action);
                        own.retain(|o| *o != key);
                        keys::set(k, action, &own)
                    });
                    add.focus()
                })
            }),
        )
    };
    let note = move || {
        let (_, note) = e.note.get().filter(|(a, _)| *a == action)?;
        let alert = |text: String| {
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(ui::quiet_icon(Glyph::Alert))
                .child(
                    ui::caption(text)
                        .flex_1()
                        .min_w_0()
                        .accessibility_live_region(|| nsh_core::LiveRegion::Polite),
                )
        };
        Some(match note {
            Note::Says(text) => alert(text),
            Note::Taken(key, users) => {
                let names: Vec<_> = users.iter().map(|a| format!("「{}」", a.name())).collect();
                let text = format!("{} は{}で使われています。", keys::label(key), names.join("と"));
                alert(text)
                    .child(ui::text_button("置き換える", None, false, move || {
                        give(key);
                        add.focus()
                    }))
                    .child(ui::text_button("やめる", None, false, move || {
                        e.note.set(None);
                        add.focus()
                    }))
            }
        }
        .pb_2())
    };
    view()
        .role(AccessibilityRole::Group)
        .label(action.name())
        .test_id(action.id())
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .min_h(px(ui::size::ROW))
                .child(ui::body(action.name()).flex_1().min_w_0())
                // Its room stays, so that nothing moves as it comes; before the
                // keys, where it is no gap at the row's end.
                .child(view().w(px(ui::size::CONTROL)).child(when(changed, move || {
                    ui::tool(
                        Tool {
                            label: Rc::new(|| "初期設定に戻す".into()),
                            ..Tool::new("", Glyph::Undo)
                        },
                        move || {
                            e.note.set(None);
                            s.change_keys(|k| {
                                let taken = keys::reset(k, action);
                                if let Some((key, user)) = taken.first() {
                                    let why = format!(
                                        "{} は「{}」で使われているため、戻していません。",
                                        keys::label(*key),
                                        user.name()
                                    );
                                    e.note.set(Some((action, Note::Says(why))))
                                }
                            });
                            add.focus()
                        },
                    )
                })))
                .child(dynamic(chips))
                .child(
                    when(recording, move || {
                        ui::key_recorder(record, move || {
                            if e.recording.get_untracked() == Some(action) {
                                e.recording.set(None)
                            }
                        })
                    })
                    .otherwise(move || {
                        ui::tool(Tool::new("キーを追加", Glyph::Plus), move || {
                            batch(|| {
                                e.note.set(None);
                                e.recording.set(Some(action))
                            })
                        })
                        .element_ref(&add)
                    }),
                ),
        )
        .child(dynamic(note))
}
