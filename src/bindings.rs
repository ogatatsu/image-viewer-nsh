//! The commands' keys, bound anew as they change.
use crate::flip_full;
use crate::keys::{self, Action};
use crate::reader::Reader;
use crate::state::{Place, State};
use nsh_core::element::desktop::WindowRef;
use nsh_core::keymap::{Key, OverFocused, When};
use nsh_core::prelude::*;
use std::rc::Rc;

pub fn bind_keys(s: State, window: WindowRef) {
    effect(move || {
        // A dialog has the keyboard to itself.
        if !s.in_dialog() {
            bind_common(s)
        }
    });
    // The rest belongs to the shelf or to a book, whichever shows.
    effect(move || {
        if s.in_dialog() {
            return;
        }
        if s.active.get().is_none() {
            bind_shelf(s, &window)
        } else {
            bind_book(s, &window)
        }
    });
    effect(move || {
        if !s.in_dialog() && s.active.get().is_some() {
            bind_turning(s)
        }
    });
}

fn bind(s: State, action: Action, options: KeyOptions, run: impl Fn() + 'static) {
    let run = Rc::new(run);
    for key in s.keys.with(|k| keys::of(k, action)) {
        // A field has a use for Tab, but none with Ctrl.
        let when = if key.key == Key::Tab { When::Always } else { options.when };
        let run = run.clone();
        on_key_with(&key.to_string(), KeyOptions { when, ..options }, move |_| run())
    }
}
/// The same for what a key does to the book shown.
fn bind_reader(s: State, action: Action, options: KeyOptions, run: fn(Reader)) {
    bind(s, action, options, move || s.reader().into_iter().for_each(run))
}

/// Those of the window, whatever it shows.
fn bind_common(s: State) {
    let once = KeyOptions::default();
    let held = KeyOptions { repeat: true, ..once };
    bind(s, Action::OpenFile, once, move || s.ask_books());
    bind(s, Action::NewShelf, once, move || s.open_shelf(Place::All));
    bind(s, Action::Shortcuts, once, move || s.keys_open.set(true));
    bind(s, Action::CloseTab, once, move || match s.active.get_untracked() {
        Some(id) => s.close(id),
        None => s.close_shelf(s.here().id),
    });
    bind(s, Action::ReopenTab, once, move || s.reopen_closed());
    bind(s, Action::NextTab, held, move || s.cycle(1));
    bind(s, Action::PreviousTab, held, move || s.cycle(-1));
}
/// Those of the shelf that shows.
fn bind_shelf(s: State, window: &WindowRef) {
    let once = KeyOptions::default();
    s.shelf.get();
    let h = s.here();
    bind(s, Action::Rescan, once, move || s.refresh());
    bind(s, Action::Search, once, move || h.search.focus());
    bind(s, Action::ChooseAll, once, move || h.choose_all());
    bind(s, Action::Details, once, move || h.flip_details());
    if h.choosing.get() {
        // Also from a button of the bar, which holds the focus once
        // pressed. In the search the key edits the text.
        let over = KeyOptions { over_focused: OverFocused::Always, ..once };
        bind(s, Action::ShelfDelete, over, move || h.delete_chosen());
        bind(s, Action::ShelfMove, over, move || h.move_chosen());
        bind(s, Action::ShelfRename, over, move || h.rename_chosen());
        let anywhere = KeyOptions { when: When::Always, ..over };
        on_key_with("escape", anywhere, move |_| h.choose(false));
    } else if s.full() {
        let window = window.clone();
        on_key_with("escape", once, move |_| flip_full(s, &window));
    }
    for key in s.keys.with(keys::full_on_shelf) {
        let window = window.clone();
        on_key_with(&key.to_string(), once, move |_| flip_full(s, &window))
    }
}
/// Those of the book that shows, but for the ones that turn its pages.
fn bind_book(s: State, window: &WindowRef) {
    // Space turns the page after a click on a button too.
    let once = KeyOptions { over_focused: OverFocused::Pointer, ..Default::default() };
    let held = KeyOptions { repeat: true, ..once };
    bind_reader(s, Action::First, held, |r| r.first());
    bind_reader(s, Action::Last, held, |r| r.last());
    bind_reader(s, Action::NextBook, once, |r| r.step(1));
    bind_reader(s, Action::PreviousBook, once, |r| r.step(-1));
    bind_reader(s, Action::Double, once, |r| r.state.set(|s| s.double = !s.double));
    bind_reader(s, Action::Direction, once, |r| r.flip_direction());
    bind_reader(s, Action::CoverAlone, once, |r| r.flip_cover());
    bind_reader(s, Action::BookFavorite, once, |r| r.flip_favorite());
    bind_reader(s, Action::BookDelete, once, |r| r.delete());
    bind_reader(s, Action::BookRename, once, |r| r.rename());
    bind_reader(s, Action::DuplicateTab, once, |r| r.duplicate());
    for key in s.keys.with(|k| keys::of(k, Action::FullScreen)) {
        let window = window.clone();
        on_key_with(&key.to_string(), once, move |_| flip_full(s, &window))
    }
    if s.full() {
        let window = window.clone();
        on_key("escape", move |_| {
            // The bar the keyboard has out goes first.
            if s.at_bars.get_untracked().is_some() {
                s.at_bars.set(None)
            } else {
                flip_full(s, &window)
            }
        })
    }
}
/// Held down, a key turns the pages up to an end of the book. Only a press
/// of its own goes on to another book from there.
fn bind_turning(s: State) {
    let ends = s.ends.get();
    let bind = |action: Action, on: bool, run: fn(Reader)| {
        let repeat = !if on { ends.end } else { ends.start };
        let options =
            KeyOptions { over_focused: OverFocused::Pointer, repeat, ..Default::default() };
        bind_reader(s, action, options, run)
    };
    bind(Action::Left, ends.rtl, |r| r.toward(true));
    bind(Action::Right, !ends.rtl, |r| r.toward(false));
    bind(Action::Next, true, |r| r.turn(1));
    bind(Action::Previous, false, |r| r.turn(-1));
}
