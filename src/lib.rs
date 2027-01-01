//! A manga viewer: tabs of shelves with the registered folders' books, and
//! of open ones.
mod arrows;
mod carry;
pub mod data;
mod details;
mod files;
pub mod keys;
mod reader;
mod shelf;
mod shortcuts;
mod state;
mod tab;
mod ui;

use nsh_core::desktop::{
    QuitMode, TitleBarOptions, TitleBarStyle, WindowAttributes, WindowMode,
};
use nsh_core::FadingEdge;
use nsh_core::element::{FileDropEvent, ScrollEvent};
use nsh_core::element::desktop::{
    WindowRef, current_window, launch, set_quit_mode, window,
};
use nsh_core::prelude::*;
use nsh_core::single_instance::SecondInstance;
use keys::Action;
use state::{Edge, Place, State, Tab};
use tab::Shelf;
use std::path::{Path, PathBuf};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use ui::{Command, Face, Glyph, Tool, size};

#[native_module("image-viewer-nsh/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The files a start of the app was given.
fn given(start: &SecondInstance) -> Vec<PathBuf> {
    let paths = start.args.iter().filter(|a| !a.starts_with("--"));
    paths.map(|a| whole(&Path::new(&start.cwd).join(a))).collect()
}
/// A path as the shelf names it: without `..`, and with no separator at its
/// end.
fn whole(path: &Path) -> PathBuf {
    std::path::absolute(path).as_deref().unwrap_or(path).components().collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_given_are_named_as_on_the_shelf() {
        for (given, path) in
            [(r"..\本.zip", r"C:\読む\本.zip"), ("D:/漫画/", r"D:\漫画"), (r"\棚\.\巻", r"C:\棚\巻")]
        {
            let path = Path::new(path).as_os_str();
            assert_eq!(whole(&Path::new(r"C:\読む\今").join(given)).as_os_str(), path);
        }
    }
}
#[component]
pub fn App() -> impl IntoElement {
    // For looking at both appearances without changing the system's.
    match std::env::var("IMAGE_VIEWER_THEME").as_deref() {
        Ok("light") => nsh_core::element::set_color_scheme(Appearance::Light),
        Ok("dark") => nsh_core::element::set_color_scheme(Appearance::Dark),
        _ => {}
    }
    let s = State::new();
    set_quit_mode(QuitMode::LastWindowClosed);
    s.rescan();
    s.take(given(&launch()), false);
    let open = signal(true);
    let moving = computed(move || s.moving.with(|m| m.is_some()));
    let asked = s.asked;
    window()
        .id("main")
        .title("漫画ビューア")
        .default_size(Size { width: Points(1280.), height: Points(860.) })
        .restore_bounds(true)
        .attributes({
            let mut a = WindowAttributes::default();
            a.min_size = Some(Some(Size { width: Points(760.), height: Points(480.) }));
            a.close_on_press = Some(false);
            a.title_bar = Some({
                let mut bar = TitleBarOptions::default();
                bar.style = TitleBarStyle::Hidden;
                bar.height = Some(Points(size::BAR));
                bar
            });
            a
        })
        // The end of the app would cut a copy short: it asks first. A deletion
        // it lets end. So it asks if something cannot be saved, which only
        // the last save tells: the window never closes by itself.
        .on_close_press(move |_| {
            if !asked.get_untracked() {
                asked.set(true);
                spawn(async move {
                    let goes = if s.is_renaming() {
                        // Done in a moment, and nothing to call off.
                        s.move_to_close().await
                    } else if moving.get_untracked() {
                        stops(s).await
                    } else {
                        s.delete_to_close().await
                    };
                    if goes {
                        if s.save_now() || loses().await {
                            open.set(false)
                        } else {
                            s.closing.set(false)
                        }
                    }
                    asked.set(false)
                });
            }
        })
        .open(open)
        .on_open_change(move |_| {
            s.save_now();
            open.set(false)
        })
        .content(move || content(s))
}

/// Asks whether to call off the move under way and close; if so, back once
/// nothing is on its way. False too if a book could not be moved: the window
/// stays to tell of it.
async fn stops(s: State) -> bool {
    let answer = nsh_base::alert_dialog()
        .title("移動を中止して閉じますか？")
        .description("移動が終わっていない本は、元の場所に残ります。移動が終わった本はそのままです。")
        .cancel("go", "移動を続ける")
        .destructive("stop", "中止して閉じる")
        .close_on_escape(true)
        .show()
        .await;
    if !answer.is_ok_and(|a| a.action.as_deref() == Some("stop")) {
        return false;
    }
    s.stop_to_close().await
}

/// Asks whether to close though something could not be saved.
async fn loses() -> bool {
    let answer = nsh_base::alert_dialog()
        .title("保存せずに閉じますか？")
        .description("変更や履歴の一部を保存できていません。このまま閉じると失われます。空き容量や、ほかのアプリがファイルを使っていないかを確かめてください。")
        .cancel("stay", "開いたままにする")
        .destructive("lose", "保存せずに閉じる")
        .close_on_escape(true)
        .show()
        .await;
    answer.is_ok_and(|a| a.action.as_deref() == Some("lose"))
}

/// Into full screen, or back to how the window was: maximized if it was.
pub(crate) fn flip_full(s: State, window: &WindowRef) {
    let full = untracked(|| window.state()).is_some_and(|w| w.mode == WindowMode::FullScreen);
    window.set_mode(if full { s.before_full.get_untracked() } else { WindowMode::FullScreen })
}
/// Win and an arrow take the window out of full screen: down to how it was,
/// left and right to half the screen, which the system does then.
fn follow_arrows(s: State, window: &WindowRef) {
    let (tell, told) = async_channel::unbounded();
    let state = window.clone();
    effect(move || {
        let on = state.state().is_some_and(|w| w.mode == WindowMode::FullScreen && w.focused);
        arrows::watch(on, &tell)
    });
    let next = Rc::new(Cell::new(None::<arrows::Arrow>));
    effect({
        let next = next.clone();
        move || {
            if !s.full()
                && let Some(arrow) = next.take()
            {
                arrow.press()
            }
        }
    });
    let window = window.clone();
    spawn(async move {
        while let Ok(arrow) = told.recv().await {
            if !untracked(|| s.full()) {
                continue;
            }
            if arrow == arrows::Arrow::Down {
                flip_full(s, &window)
            } else {
                next.set(Some(arrow));
                window.set_mode(WindowMode::Normal)
            }
        }
    });
}
fn content(s: State) -> impl IntoElement {
    let window = current_window();
    s.window_full.set(Some(computed({
        let window = window.clone();
        move || window.state().is_some_and(|w| w.mode == WindowMode::FullScreen)
    })));
    // However it gets into full screen, NSH's own Alt+Enter too.
    effect({
        let window = window.clone();
        move || {
            if let Some(w) = window.state()
                && w.mode != WindowMode::FullScreen
            {
                s.before_full.set(w.mode)
            }
        }
    });
    // Its place comes back from the last run, but not full screen: that is
    // for reading, and the shelf has no window buttons there.
    // The window reports itself first, and then as it is put back.
    let started = std::time::Instant::now();
    effect({
        let window = window.clone();
        move || {
            if window.state().is_some_and(|w| w.mode == WindowMode::FullScreen)
                && started.elapsed().as_secs() < 1
            {
                window.set_mode(WindowMode::Normal)
            }
        }
    });
    // Full screen starts with nothing over the page, however the last one
    // ended.
    effect(move || {
        s.full();
        s.peek.set(None);
        s.at_bars.set(None)
    });
    follow_arrows(s, &window);
    // Starting the app again comes back to this window, with or without files:
    // NSH only tells of the start. Here, as the ref in `App` is not a window's.
    spawn({
        let window = window.clone();
        async move {
            loop {
                let start = next_second_instance().await;
                window.focus();
                s.take(given(&start), false);
            }
        }
    });
    bind_keys(s, window);
    if s.unread {
        spawn(async {
            let _ = nsh_base::alert_dialog()
                .title("設定の一部を読み込めませんでした")
                .description("ほかのアプリが設定ファイルを使っている可能性があります。保存されている内容を守るため、読み込めなかった設定は、アプリを閉じるまで変更しても保存されません。しばらくしてからアプリを開き直してください。")
                .cancel("ok", "閉じる")
                .close_on_escape(true)
                .show()
                .await;
        });
    }
    let broken = s.broken();
    if !broken.is_empty() {
        let lost: Vec<_> = broken.iter().map(|(what, _)| format!("・{what}")).collect();
        let files: Vec<_> = broken.iter().map(|(_, f)| f.to_string_lossy().into_owned()).collect();
        let about = format!(
            "次の内容を初期状態に戻しました。\n{}\n\n壊れていたファイルは、次の場所に残しています。\n{}",
            lost.join("\n"),
            files.join("\n")
        );
        spawn(async move {
            let _ = nsh_base::alert_dialog()
                .title("保存されていた設定の一部が壊れていました")
                .description(about)
                .cancel("ok", "閉じる")
                .close_on_escape(true)
                .show()
                .await;
        });
    }
    let dragged = signal(false);
    // What a drop would do, once the files are looked at.
    let invite = signal("");
    let drags = signal(0u64);
    view()
        .flex_1()
        .overflow_hidden()
        .bg(|| nsh_base::theme().background)
        .on_file_drag_enter(move |e: &nsh_core::element::FileDragEvent| {
            drags.update(|n| *n += 1);
            invite.set("");
            dragged.set(true);
            let mine = drags.get_untracked();
            let paths = dropped(&e.uris);
            let register = s.active.get_untracked().is_none();
            spawn(async move {
                let said = blocking(move || state::invitation(paths, register)).await;
                if drags.get_untracked() == mine {
                    invite.set(said.unwrap_or_default())
                }
            });
        })
        .on_file_drag_leave(move |_: &()| dragged.set(false))
        .on_file_drop(move |e: &FileDropEvent| {
            dragged.set(false);
            s.take(dropped(&e.uris), s.active.get_untracked().is_none())
        })
        // First for the keyboard and a screen reader, as it is on the screen,
        // though it lies over the books.
        .child(reader::keyed_bar(s, Edge::Top, move || strip(s).z_index(1)))
        .child(
            view()
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .bottom(px(0.))
                .top(px(size::BAR))
                .child(each(s.shelves, |h: &Shelf| h.id, |h, _| shelf::shelf(h.get_untracked()))),
        )
        // The books reach under the strip, which leaves them the whole
        // screen in full screen.
        .child(each(
            s.tabs,
            |t: &Tab| t.id,
            move |t, _| reader::book_view(s, t.get_untracked()),
        ))
        .child(files::cards(s))
        .child(ui::drop_wash(move || dragged.get(), move || invite.get().into()))
        .child(when(s.keys_open, move || {
            back_after(s);
            shortcuts::dialog(s)
        }))
        .child(when(s.history_open, move || {
            back_after(s);
            files::history(s)
        }))
        .child(dynamic(move || {
            s.picking.get().map(|pick| {
                back_after(s);
                files::picker(s, pick)
            })
        }))
        .child(dynamic(move || {
            s.naming.get().map(|naming| {
                back_after(s);
                files::namer(s, naming)
            })
        }))
}

/// The covers get back the focus a dialog had.
fn back_after(s: State) {
    cleanup(move || {
        if s.active.get_untracked().is_none() {
            s.here().back.update(|n| *n += 1)
        }
    })
}
fn dropped(uris: &[String]) -> Vec<std::path::PathBuf> {
    uris.iter().filter_map(|u| nsh_core::access::file_url_path(u)).collect()
}

/// The least of the strip that stays free to drag the window by.
const GRIP: f32 = 40.;

/// The tabs, in the window's title bar.
fn strip(s: State) -> View {
    let window = current_window();
    let whole = signal(0f32);
    // What the three buttons, the grip and the window's own buttons leave.
    let room = computed({
        let window = window.clone();
        move || {
            let exit = if s.full() { size::CONTROL + size::INSET_STRIP } else { 0. };
            let rest = size::INSET_STRIP + 3. * size::CONTROL + GRIP + exit;
            (whole.get() - rest - window.title_bar().right.0).max(0.)
        }
    });
    let alone = computed(move || s.shelves.with(|s| s.len() < 2));
    let count = computed(move || s.shelves.with(|s| s.len()) + s.tabs.with(|t| t.len()));
    let home = move || if alone.get() { size::TAB_HOME } else { 0. };
    // The tabs that can be closed share the room, down to a width that
    // still tells them apart. Past that the strip scrolls.
    let each_width = computed(move || {
        let n = (count.get() - usize::from(alone.get())).max(1) as f32;
        ((room.get() - home()) / n).floor().clamp(size::TAB_MIN, size::TAB)
    });
    let all = computed(move || {
        home() + (count.get() - usize::from(alone.get())) as f32 * each_width.get()
    });
    let (view_ref, offset) = (element_ref(), signal(0f32));
    // The tab shown is in view, whatever chose it.
    effect(move || {
        let books = s.shelves.with(|s| s.len());
        let at = match s.active.get() {
            Some(id) => s.tabs.with(|t| t.iter().position(|t| t.id == id)).map(|i| books + i),
            None => s.shelves.with(|h| h.iter().position(|h| h.id == s.shelf.get())),
        };
        let (Some(at), wide, room, all) = (at, each_width.get(), room.get(), all.get()) else {
            return;
        };
        let first = if alone.get() { home() } else { wide };
        let (start, end) = match at {
            0 => (0., first),
            _ => (first + (at - 1) as f32 * wide, first + at as f32 * wide),
        };
        // Once the strip is laid out with the tab in it.
        drop(set_timeout(Duration::ZERO, move || {
            let from = offset.get_untracked();
            let last = (all - room).max(0.);
            // Clear of the fade, where there is more beyond.
            let to = from
                .max(end + size::TAB_FADE - room)
                .min(start - size::TAB_FADE)
                .clamp(0., last);
            if (to - from).abs() > 0.5 {
                view_ref.scroll_to(point(px(to), px(0.)), !reduce_motion())
            }
        }))
    });
    // What a tab's menu does, with the one that closes it where it can be.
    let commands = move |close: Option<Rc<dyn Fn()>>| {
        let close = close.map(|close| {
            Command::new("タブを閉じる", move || close()).keys(move || s.key_name(Action::CloseTab))
        });
        let reopen = Command::new(Action::ReopenTab.name(), move || s.reopen_closed())
            .keys(move || s.key_name(Action::ReopenTab))
            .enabled(move || s.can_reopen());
        close.into_iter().chain([reopen]).collect::<Vec<_>>()
    };
    let shelf = move |h: Shelf| {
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
            let close = (!alone.get()).then(|| Rc::new(move || s.close_shelf(h.id)) as Rc<dyn Fn()>);
            let tab = ui::strip_tab(
                face.clone(),
                move || h.showing(),
                move || s.show_shelf(h.id),
                close.clone(),
                move || s.key_names(Action::CloseTab),
                move || if alone.get() { size::TAB_HOME } else { each_width.get() },
            );
            ui::with_menu(tab, commands(close))
        })
    };
    let book = move |t: Tab| {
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
            move || each_width.get(),
        );
        let there = path.clone();
        let mut commands = commands(Some(close));
        commands.extend([
            Command::new(Action::DuplicateTab.name(), move || s.duplicate(t.id))
                .keys(move || s.key_name(Action::DuplicateTab)),
            Command::new("エクスプローラーで表示", move || s.reveal(there.clone())).apart(),
            reader::rename_command(s, path.clone()),
            reader::move_command(s, path),
        ]);
        ui::with_menu(tab, commands)
    };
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
        .child(
            scroll()
                .horizontal()
                .scrollbar(false)
                .fading_edge_length(|| FadingEdge::both(px(size::TAB_FADE)))
                .test_id("tabs")
                .element_ref(&view_ref)
                .on_scroll(move |e: &ScrollEvent| offset.set(e.offset.x.0))
                .flex_none()
                .h_full()
                .w(move || px(all.get().min(room.get())))
                .child(
                    nsh_base::tabs()
                        .orientation(nsh_core::geometry::Axis::Horizontal)
                        .accessibility_label("タブ")
                        .flex_row()
                        .child(each(s.shelves, |h: &Shelf| h.id, move |h, _| {
                            shelf(h.get_untracked())
                        }))
                        .child(each(s.tabs, |t: &Tab| t.id, move |t, _| book(t.get_untracked()))),
                ),
        )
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
        .child(when(move || s.full(), move || {
            view().flex_none().pr(px(size::INSET_STRIP)).child(reader::full_button(s))
        }))
        .child(view().flex_none().w(move || window.title_bar().right))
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

/// The commands' keys, bound anew as they change.
fn bind_keys(s: State, window: WindowRef) {
    use nsh_core::keymap::{Key, OverFocused, When};
    let bind = move |action: Action, options: KeyOptions, run: Rc<dyn Fn()>| {
        for key in s.keys.with(|k| keys::of(k, action)) {
            // A field has a use for Tab, but none with Ctrl.
            let when = if key.key == Key::Tab { When::Always } else { options.when };
            let run = run.clone();
            on_key_with(&key.to_string(), KeyOptions { when, ..options }, move |_| run())
        }
    };
    let once = KeyOptions::default();
    let held = KeyOptions { repeat: true, ..Default::default() };
    effect(move || {
        // A dialog has the keyboard to itself.
        if s.in_dialog() {
            return;
        }
        bind(Action::OpenFile, once, Rc::new(move || s.ask_books()));
        bind(Action::NewShelf, once, Rc::new(move || s.open_shelf(Place::All)));
        bind(Action::Shortcuts, once, Rc::new(move || s.keys_open.set(true)));
        bind(
            Action::CloseTab,
            once,
            Rc::new(move || match s.active.get_untracked() {
                Some(id) => s.close(id),
                None => s.close_shelf(s.here().id),
            }),
        );
        bind(Action::ReopenTab, once, Rc::new(move || s.reopen_closed()));
        bind(Action::NextTab, held, Rc::new(move || s.cycle(1)));
        bind(Action::PreviousTab, held, Rc::new(move || s.cycle(-1)));
    });
    // F11 is the platform's own.
    // The rest belongs to the shelf or to a book, whichever shows.
    effect(move || {
        if s.in_dialog() {
            return;
        }
        if s.active.get().is_none() {
            s.shelf.get();
            let h = s.here();
            bind(Action::Rescan, once, Rc::new(move || s.refresh()));
            bind(Action::Search, once, Rc::new(move || h.search.focus()));
            bind(Action::ChooseAll, once, Rc::new(move || h.choose_all()));
            bind(Action::Details, once, Rc::new(move || h.flip_details()));
            if h.choosing.get() {
                // Also from a button of the bar, which holds the focus once
                // pressed. In the search the key edits the text.
                let over = KeyOptions { over_focused: OverFocused::Always, ..Default::default() };
                bind(Action::ShelfDelete, over, Rc::new(move || h.delete_chosen()));
                bind(Action::ShelfMove, over, Rc::new(move || h.move_chosen()));
                bind(Action::ShelfRename, over, Rc::new(move || h.rename_chosen()));
                let anywhere = KeyOptions { when: When::Always, ..over };
                on_key_with("escape", anywhere, move |_| h.choose(false));
            } else if s.full() {
                let full = window.clone();
                on_key_with("escape", KeyOptions::default(), move |_| flip_full(s, &full));
            }
            for key in s.keys.with(keys::full_on_shelf) {
                let full = window.clone();
                on_key_with(&key.to_string(), once, move |_| flip_full(s, &full))
            }
            return;
        }
        // Space turns the page after a click on a button too.
        let once = KeyOptions { over_focused: OverFocused::Pointer, ..once };
        let held = KeyOptions { repeat: true, ..once };
        let bind = |action: Action, options: KeyOptions, run: fn(reader::Reader)| {
            bind(action, options, Rc::new(move || s.reader().into_iter().for_each(run)))
        };
        bind(Action::First, held, |r| r.first());
        bind(Action::Last, held, |r| r.last());
        bind(Action::NextBook, once, |r| r.step(1));
        bind(Action::PreviousBook, once, |r| r.step(-1));
        bind(Action::Double, once, |r| r.state.set(|s| s.double = !s.double));
        bind(Action::Direction, once, |r| r.flip_direction());
        bind(Action::CoverAlone, once, |r| r.flip_cover());
        bind(Action::BookFavorite, once, |r| r.flip_favorite());
        bind(Action::BookDelete, once, |r| r.delete());
        bind(Action::BookRename, once, |r| r.rename());
        bind(Action::DuplicateTab, once, |r| r.duplicate());
        for key in s.keys.with(|k| keys::of(k, Action::FullScreen)) {
            let full = window.clone();
            on_key_with(&key.to_string(), once, move |_| flip_full(s, &full))
        }
        if s.full() {
            let full = window.clone();
            on_key("escape", move |_| {
                // The bar the keyboard has out goes first.
                if s.at_bars.get_untracked().is_some() {
                    s.at_bars.set(None)
                } else {
                    flip_full(s, &full)
                }
            })
        }
    });
    // Held down, a key turns the pages up to an end of the book. Only a press
    // of its own goes on to another book from there.
    effect(move || {
        if s.in_dialog() || s.active.get().is_none() {
            return;
        }
        let ends = s.ends.get();
        let bind = |action: Action, on: bool, run: fn(reader::Reader)| {
            let repeat = !if on { ends.end } else { ends.start };
            let options = KeyOptions { over_focused: OverFocused::Pointer, repeat, ..once };
            bind(action, options, Rc::new(move || s.reader().into_iter().for_each(run)))
        };
        bind(Action::Left, ends.rtl, |r| r.toward(true));
        bind(Action::Right, !ends.rtl, |r| r.toward(false));
        bind(Action::Next, true, |r| r.turn(1));
        bind(Action::Previous, false, |r| r.turn(-1));
    });
}
