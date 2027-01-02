//! The dialog that changes the commands' keys.
use crate::ask;
use crate::keys::{self, Action, Area, Pressed};
use crate::state::State;
use crate::ui::{self, Glyph, Tool};
use nsh_core::KeyEvent;
use nsh_core::keymap::Keystroke;
use nsh_core::prelude::*;
use std::rc::Rc;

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
        (
            Area::Reader,
            "読んでいるとき",
            "F11の全画面と、Escで戻る操作は変えられません。全画面のキーは、本棚で使っていなければ本棚でも使えます。",
        ),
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
                .children(rows.map(move |action| Row { e, action, add: element_ref() }.view()))
        })),
        ui::foot()
            .child(
                ui::text_button("すべて初期設定に戻す…", None, false, move || {
                    spawn(async move {
                        let go = ask::confirm(
                            "すべてのショートカットを初期設定に戻しますか？",
                            "変更した割り当ては失われます。",
                            "キャンセル",
                            "初期設定に戻す",
                        );
                        if go.await {
                            e.note.set(None);
                            s.change_keys(|k| k.clear())
                        }
                    });
                })
                .disabled(move || !changed()),
            )
            .child(view().flex_1())
            .child(ui::text_button("閉じる", None, false, close)),
    )
}

/// A command with its keys.
#[derive(Clone, Copy)]
struct Row {
    e: Editor,
    action: Action,
    /// The button that adds a key.
    add: ElementRef,
}
impl Row {
    fn say(self, note: Note) {
        self.e.note.set(Some((self.action, note)))
    }
    fn hush(self) {
        self.e.note.set(None)
    }
    /// The button is back in a moment, and with it the focus.
    fn done(self) {
        self.e.recording.set(None);
        ui::after_focus(move || self.add.focus())
    }
    /// Gives the command a key, which others lose.
    fn give(self, key: Keystroke) {
        self.hush();
        self.e.s.change_keys(|k| keys::give(k, self.action, key))
    }
    fn remove(self, key: Keystroke) {
        self.hush();
        self.e.s.change_keys(|k| {
            let mut own = keys::of(k, self.action);
            own.retain(|o| *o != key);
            keys::set(k, self.action, &own)
        });
        self.add.focus()
    }
    /// Back to the keys it had at first, but for those others have by now.
    fn reset(self) {
        self.hush();
        self.e.s.change_keys(|k| {
            let taken = keys::reset(k, self.action);
            if let Some((key, user)) = taken.first() {
                self.say(Note::Says(format!(
                    "{} は{}で使われているため、戻していません。",
                    keys::label(*key),
                    user.quoted()
                )))
            }
        });
        self.add.focus()
    }
    /// Takes what was pressed as its next key, if it can be one.
    fn record(self, event: &KeyEvent) {
        let key = match keys::pressed(event) {
            Pressed::Held => return,
            Pressed::Unknown => {
                self.say(Note::Says("このキーは割り当てられません。".into()));
                return self.done();
            }
            Pressed::Key(key) => key,
        };
        if key == ui::ESCAPE {
            return self.done();
        }
        if let Some(why) = keys::refused(self.action, key) {
            self.say(Note::Says(why))
        } else {
            let users = self.e.s.keys.with_untracked(|k| keys::users(k, self.action, key));
            if users.is_empty() { self.give(key) } else { self.say(Note::Taken(key, users)) }
        }
        self.done()
    }

    fn view(self) -> View {
        let Self { e, action, .. } = self;
        let own = computed(move || e.s.keys.with(|k| keys::of(k, action)));
        let changed = move || e.s.keys.with(|k| k.contains_key(action.id()));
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
                        let label = Rc::new(|| "初期設定に戻す".into());
                        ui::tool(Tool { label, ..Tool::new("", Glyph::Undo) }, move || self.reset())
                    })))
                    .child(dynamic(move || self.chips(own.get())))
                    .child(self.adder()),
            )
            .child(dynamic(move || self.note()))
    }
    /// Its keys, each with a button that removes it.
    fn chips(self, own: Vec<Keystroke>) -> View {
        let none = own.is_empty().then(|| ui::caption("なし"));
        let chips = own
            .into_iter()
            .map(move |key| ui::key_chip(keys::label(key), move || self.remove(key)));
        view()
            .flex_row()
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap_1()
            .children(none)
            .children(chips)
    }
    /// The button that adds a key, or what waits for it to be pressed.
    fn adder(self) -> impl IntoElement {
        let Self { e, action, add } = self;
        when(
            move || e.recording.get() == Some(action),
            move || {
                ui::key_recorder(
                    move |event: &KeyEvent| self.record(event),
                    move || {
                        if e.recording.get_untracked() == Some(action) {
                            e.recording.set(None)
                        }
                    },
                )
            },
        )
        .otherwise(move || {
            ui::tool(Tool::new("キーを追加", Glyph::Plus), move || {
                batch(|| {
                    self.hush();
                    e.recording.set(Some(action))
                })
            })
            .element_ref(&add)
        })
    }
    /// What is said under it, if anything.
    fn note(self) -> Option<View> {
        let (_, note) = self.e.note.get().filter(|(a, _)| *a == self.action)?;
        let note = match note {
            Note::Says(text) => alert(text),
            Note::Taken(key, users) => {
                let names: Vec<_> = users.iter().map(|a| a.quoted()).collect();
                let text = format!("{} は{}で使われています。", keys::label(key), names.join("と"));
                alert(text)
                    .child(ui::text_button("置き換える", None, false, move || {
                        self.give(key);
                        self.add.focus()
                    }))
                    .child(ui::text_button("やめる", None, false, move || {
                        self.hush();
                        self.add.focus()
                    }))
            }
        };
        Some(note.pb_2())
    }
}
fn alert(text: String) -> View {
    view().flex_row().items_center().gap_2().child(ui::quiet_icon(Glyph::Alert)).child(
        ui::caption(text)
            .flex_1()
            .min_w_0()
            .accessibility_live_region(|| nsh_core::LiveRegion::Polite),
    )
}
