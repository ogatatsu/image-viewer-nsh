//! A manga viewer: tabs of shelves with the registered folders' books, and
//! of open ones.
mod arrows;
mod ask;
mod bindings;
mod carry;
pub mod data;
mod details;
mod files;
mod grid;
pub mod keys;
mod reader;
mod shelf;
mod shortcuts;
mod state;
mod strip;
mod tab;
mod ui;

use nsh_core::desktop::{
    QuitMode, TitleBarOptions, TitleBarStyle, WindowAttributes, WindowMode,
};
use nsh_core::element::FileDropEvent;
use nsh_core::element::desktop::{
    WindowRef, current_window, launch, set_quit_mode, window,
};
use nsh_core::prelude::*;
use nsh_core::single_instance::SecondInstance;
use state::{Edge, State, Tab};
use tab::Shelf;
use std::path::{Path, PathBuf};
use std::cell::Cell;
use std::rc::Rc;
use ui::size;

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
    let go = ask::confirm(
        "移動を中止して閉じますか？",
        "移動が終わっていない本は、元の場所に残ります。移動が終わった本はそのままです。",
        "移動を続ける",
        "中止して閉じる",
    );
    go.await && s.stop_to_close().await
}

/// Asks whether to close though something could not be saved.
async fn loses() -> bool {
    ask::confirm(
        "保存せずに閉じますか？",
        "変更や履歴の一部を保存できていません。このまま閉じると失われます。空き容量や、ほかのアプリがファイルを使っていないかを確かめてください。",
        "開いたままにする",
        "保存せずに閉じる",
    )
    .await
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
/// Keeps in the state whether the window fills the screen.
fn follow_mode(s: State, window: &WindowRef) {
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
}
/// Says so if what was remembered could not be read, or made no sense.
fn tell_of_settings(s: State) {
    if s.unread {
        spawn(async {
            ask::tell(
                "設定の一部を読み込めませんでした",
                "ほかのアプリが設定ファイルを使っている可能性があります。保存されている内容を守るため、読み込めなかった設定は、アプリを閉じるまで変更しても保存されません。しばらくしてからアプリを開き直してください。",
            )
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
            ask::tell("保存されていた設定の一部が壊れていました", about).await;
        });
    }
}
fn content(s: State) -> impl IntoElement {
    let window = current_window();
    follow_mode(s, &window);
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
    bindings::bind_keys(s, window);
    tell_of_settings(s);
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
        .child(reader::keyed_bar(s, Edge::Top, move || strip::strip(s).z_index(1)))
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
