//! A manga viewer: tabs of shelves with the registered folders' books, and
//! of open ones.
mod carry;
pub mod data;
mod details;
mod reader;
mod shelf;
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
use state::{Place, State, Tab};
use tab::Shelf;
use std::path::{Path, PathBuf};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use ui::{Glyph, Tool, size};

#[native_module("image-viewer-nsh/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The files a start of the app was given.
fn given(start: &SecondInstance) -> Vec<PathBuf> {
    let paths = start.args.iter().filter(|a| !a.starts_with("--"));
    paths.map(|a| Path::new(&start.cwd).join(a)).filter(|p| p.exists()).collect()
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
    spawn(async move {
        loop {
            let start = next_second_instance().await;
            s.take(given(&start), false);
        }
    });
    window()
        .id("main")
        .title("漫画ビューア")
        .default_size(Size { width: Points(1280.), height: Points(860.) })
        .restore_bounds(true)
        .attributes({
            let mut a = WindowAttributes::default();
            a.min_size = Some(Some(Size { width: Points(760.), height: Points(480.) }));
            a.title_bar = Some({
                let mut bar = TitleBarOptions::default();
                bar.style = TitleBarStyle::Hidden;
                bar.height = Some(Points(size::BAR));
                bar
            });
            a
        })
        .open(open)
        .on_open_change(move |_| {
            s.save_now(true);
            open.set(false)
        })
        .content(move || content(s))
}

pub(crate) fn flip_full(window: &WindowRef) {
    let full = untracked(|| window.state()).is_some_and(|w| w.mode == WindowMode::FullScreen);
    window.set_mode(if full { WindowMode::Normal } else { WindowMode::FullScreen })
}
fn content(s: State) -> impl IntoElement {
    let window = current_window();
    s.window_full.set(Some(computed({
        let window = window.clone();
        move || window.state().is_some_and(|w| w.mode == WindowMode::FullScreen)
    })));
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
    keys(s, window);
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
    let dragged = signal(false);
    view()
        .flex_1()
        .overflow_hidden()
        .bg(|| nsh_base::theme().background)
        .on_file_drag_enter(move |_: &nsh_core::element::FileDragEvent| dragged.set(true))
        .on_file_drag_leave(move |_: &()| dragged.set(false))
        .on_file_drop(move |e: &FileDropEvent| {
            dragged.set(false);
            let paths = e.uris.iter().filter_map(|u| nsh_core::access::file_url_path(u)).collect();
            s.take(paths, s.active.get_untracked().is_none())
        })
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
        .child(strip(s))
        .child(ui::drop_wash(move || dragged.get(), "ドロップして開く"))
}

/// The least of the strip that stays free to drag the window by.
const GRIP: f32 = 40.;

/// The tabs, in the window's title bar.
fn strip(s: State) -> View {
    let window = current_window();
    let whole = signal(0f32);
    // What the two buttons, the grip and the window's own buttons leave.
    let room = computed({
        let window = window.clone();
        move || {
            let rest = size::INSET_STRIP + 2. * size::CONTROL + GRIP;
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
    let shelf = move |h: Shelf| {
        let name = computed(move || h.name());
        dynamic(move || {
            let close = (!alone.get()).then(|| Rc::new(move || s.close_shelf(h.id)) as Rc<dyn Fn()>);
            ui::strip_tab(
                Glyph::Shelf,
                name.get(),
                move || h.showing(),
                move || s.show_shelf(h.id),
                close,
                move || if alone.get() { size::TAB_HOME } else { each_width.get() },
            )
        })
    };
    let book = move |t: Tab| {
        ui::strip_tab(
            Glyph::Book,
            t.name,
            move || s.active.get() == Some(t.id),
            move || s.active.set(Some(t.id)),
            Some(Rc::new(move || s.close(t.id))),
            move || each_width.get(),
        )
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
        .translate_y(move || px(if reader::keeps_strip(s) { 0. } else { -size::BAR }))
        .transition_transform()
        .duration(ui::motion(ui::MEDIUM))
        .ease_out()
        .window_drag(move || !s.full())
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
        .child(ui::tool(Tool::new("新しい本棚タブ", "Ctrl+T", Glyph::Plus), move || {
            s.open_shelf(Place::All)
        }))
        .child(ui::tool(Tool::new("ファイルを開く", "Ctrl+O", Glyph::Open), move || s.ask_books()))
        // The window is dragged by what the tabs leave, and its own buttons
        // are drawn at the end.
        .child(grip(s))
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

fn keys(s: State, window: WindowRef) {
    let always = || KeyOptions { when: nsh_core::keymap::When::Always, ..Default::default() };
    on_key_with("mod+o", always(), move |_| s.ask_books());
    on_key_with("mod+t", always(), move |_| s.open_shelf(Place::All));
    on_key_with("mod+w", always(), move |_| {
        match s.active.get_untracked() {
            Some(id) => s.close(id),
            None => s.close_shelf(s.here().id),
        }
    });
    let held = || KeyOptions { repeat: true, ..always() };
    on_key_with("ctrl+tab", held(), move |_| s.cycle(1));
    on_key_with("ctrl+shift+tab", held(), move |_| s.cycle(-1));
    // F11 is the platform's own.
    // The rest belongs to the shelf or to a book, whichever shows.
    effect(move || {
        if s.active.get().is_none() {
            s.shelf.get();
            let h = s.here();
            on_key_with("f5", always(), move |_| s.rescan());
            on_key_with("mod+f", always(), move |_| h.search.focus());
            on_key("mod+a", move |_| h.choose_all());
            on_key("i", move |_| s.set(|s| s.details = !s.details));
            if h.choosing.get() {
                // Also from a button of the bar, which holds the focus once
                // pressed, and after a search: its field has gone by now.
                let over = KeyOptions {
                    over_focused: nsh_core::keymap::OverFocused::Always,
                    ..always()
                };
                on_key_with("delete", over, move |_| h.delete_chosen());
                on_key_with("escape", over, move |_| h.choose(false));
            } else if s.full() {
                let full = window.clone();
                on_key_with("escape", KeyOptions::default(), move |_| flip_full(&full));
            }
            return;
        }
        let bind = |keys: &[&str], run: fn(reader::Reader)| {
            for key in keys {
                let options = KeyOptions {
                    repeat: true,
                    // Space turns the page after a click on a button too.
                    over_focused: nsh_core::keymap::OverFocused::Pointer,
                    ..Default::default()
                };
                on_key_with(key, options, move |_| {
                    if let Some(r) = s.reader() {
                        run(r)
                    }
                })
            }
        };
        bind(&["left"], |r| r.toward(true));
        bind(&["right"], |r| r.toward(false));
        bind(&["space", "down", "pagedown"], |r| r.turn(1));
        bind(&["shift+space", "up", "pageup"], |r| r.turn(-1));
        bind(&["home"], |r| r.first());
        bind(&["end"], |r| r.last());
        let once = |key: &str, run: Rc<dyn Fn()>| on_key(key, move |_| run());
        once("d", Rc::new(move || s.set(|s| s.double = !s.double)));
        once("r", Rc::new(move || s.reader().into_iter().for_each(|r| r.flip_direction())));
        once("c", Rc::new(move || s.reader().into_iter().for_each(|r| r.flip_cover())));
        once("b", Rc::new(move || s.reader().into_iter().for_each(|r| r.flip_favorite())));
        once("delete", Rc::new(move || s.reader().into_iter().for_each(|r| r.delete())));
        let full = window.clone();
        once("f", Rc::new(move || flip_full(&full)));
        if s.full() {
            let full = window.clone();
            once("escape", Rc::new(move || flip_full(&full)))
        }
    });
}
