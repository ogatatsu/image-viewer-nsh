//! An open book: its pages, and the bar they are turned with.
//!
//! The spreads beside the one shown are mounted under it with their pictures
//! loaded, so turning the page only changes which one is opaque.
use crate::data::library::{self, Item};
use crate::data::archive::Book;
use crate::data::loader::{self, News, Want};
use crate::data::spread::{Place, Size as PageSize, Spread, pair, place};
use crate::keys::Action;
use crate::state::{Edge, Ends, State, Tab, same};
use crate::ui::{self, Command, Glyph, Tool, size};
use nsh_core::element::desktop::current_window;
use nsh_core::element::{ImageSrc, Stored};
use nsh_core::prelude::*;
use nsh_core::{AuxClickButton, AuxClickEvent, KeyEvent, WheelDelta, WheelEvent};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many spreads are decoded beyond the one shown, and before it.
const AHEAD: usize = 6;
const BEHIND: usize = 3;
/// A window being resized decodes its pages again once it rests.
const REST: Duration = Duration::from_millis(150);
/// How long a decoded page waits to be reported as drawn.
const UNTOLD: Duration = Duration::from_millis(250);
/// How near an edge the pointer brings the full screen's bar there back, and
/// how far from it the bar goes.
const EDGE: f32 = 8.;
const AWAY: f32 = size::BAR + 12.;
/// How long the pointer rests on the pages in full screen before it hides.
const STILL: Duration = Duration::from_secs(2);
/// Turns closer together than this are one go, which does not reach into
/// another book: the wheel still turning, clicks to skip pages.
const PAUSE: Duration = Duration::from_millis(300);
/// How long the book past the end is offered.
const OFFER: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, PartialEq)]
enum Phase {
    Opening,
    Failed(String),
    Open,
}
type Picture = Option<ImageSrc>;
#[derive(Clone, Copy)]
pub struct Reader {
    pub state: State,
    tab: Stored<Tab>,
    book: Stored<Option<Arc<Book>>>,
    phase: Signal<Phase>,
    names: Signal<Rc<Vec<String>>>,
    sizes: Signal<Rc<Vec<PageSize>>>,
    /// A page of the spread to show.
    page: Signal<usize>,
    /// The spread on screen: the one before, until the next is ready.
    shown: Memo<Option<Spread>>,
    rtl: Signal<bool>,
    cover_alone: Signal<bool>,
    /// The end was asked for: which spread that is may change while the
    /// pages' sizes are still coming in.
    ending: Stored<bool>,
    /// The picture to show once the pages' names are known.
    at: Stored<Option<String>>,
    /// The room for the pages, in points.
    stage: Signal<(f32, f32)>,
    /// The same in device pixels, which another scale changes too: the
    /// window says its own only after the first layout. `rested` follows
    /// once it rests.
    area: Memo<(u32, u32)>,
    rested: Signal<(u32, u32)>,
    scale: Memo<f32>,
    spreads: Memo<Rc<Vec<Spread>>>,
    active: Memo<bool>,
    /// The decoded pages; `None` is one that cannot be shown.
    pictures: Signal<HashMap<Want, Picture>>,
    /// The pages kept decoded.
    window: Stored<HashSet<Want>>,
    /// The pages drawn by a mounted layer, with the layer's number.
    ready: Signal<HashMap<usize, u64>>,
    layers: Stored<u64>,
    /// The wheel's turn that is not a whole page yet.
    wheel: Stored<f32>,
    turned: Stored<Option<Instant>>,
    /// The pointer has rested on the pages.
    still: Signal<bool>,
    /// Where it was last, and how often it moved.
    pointer: Stored<(Option<(f32, f32)>, u64)>,
    opening: Stored<Option<loader::Opening>>,
    /// The book's files were closed, though its pages still show.
    left: Stored<bool>,
    /// The book by its path on the shelf, if it is there.
    shelved: Memo<Option<PathBuf>>,
    /// The books of its folder, once they are known: for one that was not
    /// opened from a shelf.
    near: Signal<Option<Rc<Vec<PathBuf>>>>,
    /// The books after it and before it.
    next: Memo<Option<PathBuf>>,
    previous: Memo<Option<PathBuf>>,
    /// The way past the end that was offered: 1 on, -1 back.
    offered: Signal<Option<isize>>,
    /// Counts the times it was, and whether the pointer is on it.
    offers: Stored<(u64, bool)>,
    /// There was a pause since: the next turn goes there.
    armed: Stored<bool>,
    /// When pages were last turned, or tried to be.
    stirred: Stored<Instant>,
    /// The wheel may still turn from the book before.
    hushed: Stored<bool>,
}

impl Reader {
    fn new(state: State, tab: Tab) -> Self {
        let record = state.record(&tab.path);
        let (rtl, cover_alone) = tab.look.unwrap_or((record.rtl, record.cover_alone));
        let id = tab.id;
        let path = tab.path.clone();
        let window = current_window();
        let sizes = signal(Rc::new(vec![]));
        let cover_alone = signal(cover_alone);
        let page = signal(0);
        let ready = signal(HashMap::new());
        let spreads = computed(move || {
            let double = state.settings.with(|s| s.double);
            Rc::new(pair(&sizes.get(), double, cover_alone.get()))
        });
        let stage = signal((0., 0.));
        let scale = computed(move || window.state().map_or(1., |s| s.scale_factor).max(0.5));
        let row = computed(move || {
            state.tabs.with(|t| t.iter().find(|t| t.id == id).and_then(|t| t.row.clone()))
        });
        let near = signal(None::<Rc<Vec<PathBuf>>>);
        let beside = |on: bool| {
            let own = path.clone();
            computed(move || {
                let from_shelf = row.get();
                let known = from_shelf.is_some();
                let row = from_shelf.or_else(|| near.get())?;
                let at = row.iter().position(|p| same(p, &own))?;
                // The folder was only just read.
                let there = |p: &&PathBuf| !known || state.may_be_there(p);
                let found = if on {
                    row[at + 1..].iter().find(there)
                } else {
                    row[..at].iter().rev().find(there)
                };
                found.cloned()
            })
        };
        let (next, previous) = (beside(true), beside(false));
        let own = path.clone();
        effect(move || {
            // Files come and go by what is done to them here.
            state.logged.get();
            if row.with(|r| r.is_some()) {
                return;
            }
            let own = own.clone();
            spawn(async move {
                if let Ok(books) = blocking(move || library::beside(&own)).await {
                    near.set(Some(Rc::new(books)))
                }
            });
        });
        let last = stored(None);
        let shown = computed(move || {
            let to = spreads.with(|s| place_of(s, page.get()));
            let shown = spreads.with(|s| ready.with(|r| follow(s, to, last.get(), r)));
            last.replace(shown);
            shown
        });
        Self {
            state,
            ending: stored(tab.from_end),
            at: stored(tab.at.clone()),
            tab: stored(tab),
            book: stored(None),
            phase: signal(Phase::Opening),
            names: signal(Rc::new(vec![])),
            sizes,
            page,
            shown,
            rtl: signal(rtl),
            cover_alone,
            stage,
            area: computed(move || {
                let ((w, h), scale) = (stage.get(), scale.get());
                ((w * scale).round() as u32, (h * scale).round() as u32)
            }),
            rested: signal((0, 0)),
            scale,
            spreads,
            active: computed(move || state.active.get() == Some(id)),
            pictures: signal_with(HashMap::new(), SignalEquals::Never),
            window: stored(HashSet::new()),
            ready,
            layers: stored(0),
            wheel: stored(0.),
            turned: stored(None),
            still: signal(false),
            pointer: stored((None, 0)),
            opening: stored(None),
            left: stored(false),
            shelved: computed(move || state.on_shelf(&path)),
            near,
            next,
            previous,
            offered: signal(None),
            offers: stored((0, false)),
            armed: stored(false),
            stirred: stored(Instant::now()),
            hushed: stored(true),
        }
    }
    /// Asks, and moves the book's file to the Recycle Bin.
    pub fn delete(self) {
        let (path, name) = self.tab.with(|t| (t.path.clone(), t.name.clone()));
        let path = self.shelved.get_untracked().unwrap_or(path);
        self.state.delete(vec![Item { path, name, modified: 0, size: 0, cover: 0 }], None)
    }
    pub fn rename(self) {
        self.state.rename_at(&self.tab.with(|t| t.path.clone()))
    }
    pub fn flip_favorite(self) {
        if let Some(path) = self.shelved.get_untracked() {
            self.state.flip_favorite(&path)
        }
    }
    /// The place of the spread to show.
    fn index(self) -> usize {
        let page = self.page.get();
        self.spreads.with(|s| place_of(s, page))
    }
    fn count(self) -> usize {
        self.spreads.with(|s| s.len())
    }
    fn show(self, index: usize) {
        self.ending.replace(false);
        self.offered.set(None);
        let spreads = self.spreads.get_untracked();
        if let Some(s) = spreads.get(index.min(spreads.len().saturating_sub(1))) {
            self.turned.replace(Some(Instant::now()));
            self.page.set(s.first)
        }
    }
    /// Where the slider is: at the first page of the spread, and at its end
    /// with the last one.
    fn slid(self) -> usize {
        let index = self.index();
        self.spreads.with(|s| match s.get(index) {
            Some(last) if index + 1 == s.len() => last.last() + 1,
            Some(spread) => spread.first + 1,
            None => 1,
        })
    }
    /// The slider asks for a page. A step to the other page of the spread on
    /// screen goes on to the spread beyond it.
    fn slide(self, to: usize, dragged: bool) {
        let (now, index) = untracked(|| (self.slid(), self.index()));
        let there = self.spreads.with_untracked(|s| place_of(s, to.saturating_sub(1)));
        self.show(match to.cmp(&now) {
            _ if dragged || there != index => there,
            std::cmp::Ordering::Greater => index + 1,
            std::cmp::Ordering::Less => index.saturating_sub(1),
            std::cmp::Ordering::Equal => index,
        })
    }
    /// Turns `by` spreads in reading order.
    pub fn turn(self, by: isize) {
        self.stir();
        self.go(by)
    }
    fn go(self, by: isize) {
        let (index, count) = untracked(|| (self.index(), self.count()));
        // One that did not open has no pages, and is passed like an end.
        if count == 0 && !self.phase.with_untracked(|p| matches!(p, Phase::Failed(_))) {
            return;
        }
        let past = if by > 0 { index + 1 >= count } else { index == 0 };
        if !past {
            return self.show(index.saturating_add_signed(by));
        }
        let way = by.signum();
        let there = untracked(|| self.beside(way));
        match there {
            Some(path) if self.offered.get_untracked() == Some(way) && self.armed.get() => {
                self.pass_on(path, way < 0)
            }
            _ => self.offer(way),
        }
    }
    /// Notes that pages are being turned, by whatever does it.
    fn stir(self) {
        if self.stirred.replace(Instant::now()).elapsed() >= PAUSE {
            self.armed.replace(self.offered.get_untracked().is_some());
        }
    }
    /// What the wheel does from the book before is not for this one.
    fn hush(self) {
        self.stirred.replace(Instant::now());
        self.hushed.replace(true);
    }
    /// The book after this one, or before it.
    fn beside(self, way: isize) -> Option<PathBuf> {
        if way > 0 { self.next.get() } else { self.previous.get() }
    }
    fn pass_on(self, path: PathBuf, from_end: bool) {
        self.offered.set(None);
        self.state.pass_on(self.tab.with(|t| t.id), &path, from_end)
    }
    /// Goes to the next book, or the one before, or says that there is none.
    pub fn step(self, way: isize) {
        match untracked(|| self.beside(way)) {
            Some(path) => self.pass_on(path, false),
            None => self.offer(way),
        }
    }
    /// Says for a while what lies past the end.
    fn offer(self, way: isize) {
        let id = self.tab.with(|t| t.id);
        let listed = self.near.with_untracked(|n| n.is_some())
            || self.state.tabs.with_untracked(|t| t.iter().any(|t| t.id == id && t.row.is_some()));
        // Its folder is still being read.
        if !listed {
            return;
        }
        if self.offered.get_untracked() != Some(way) {
            self.armed.replace(false);
            self.offers.with(|o| o.1 = false);
            self.offered.set(Some(way))
        }
        self.offer_on()
    }
    /// Counts its time from now.
    fn offer_on(self) {
        let mine = self.offers.with(|o| {
            o.0 += 1;
            o.0
        });
        set_timeout(OFFER, move || {
            if self.offers.with(|o| *o == (mine, false)) {
                self.offered.set(None)
            }
        });
    }
    /// Turns toward a side of the window.
    pub fn toward(self, left: bool) {
        self.turn(if left == self.rtl.get_untracked() { 1 } else { -1 })
    }
    pub fn first(self) {
        self.at.replace(None);
        self.show(0)
    }
    pub fn last(self) {
        // Also before the pages are known: the later wish counts.
        self.at.replace(None);
        self.show(usize::MAX);
        self.ending.replace(true);
    }
    /// Shows a page by its name, as soon as the names are known. False when
    /// the book as it was opened has none of that name.
    pub fn go_to_name(self, name: &str) -> bool {
        if self.phase.with_untracked(|p| matches!(p, Phase::Failed(_))) {
            return false;
        }
        if self.names.with_untracked(|n| n.is_empty()) {
            self.at.replace(Some(name.into()));
            return true;
        }
        let name = name.to_lowercase();
        let page = self.names.with_untracked(|n| n.iter().position(|n| n.to_lowercase() == name));
        if let Some(page) = page {
            self.ending.replace(false);
            self.page.set(page)
        }
        page.is_some()
    }
    /// The name of the page it shows, once the names are known.
    pub fn page_name(self) -> Option<String> {
        let page = self.page.get_untracked();
        self.names.with_untracked(|n| n.get(page).cloned())
    }
    /// How it is read: from right to left, and the cover alone.
    pub fn look(self) -> (bool, bool) {
        (self.rtl.get_untracked(), self.cover_alone.get_untracked())
    }
    /// The pages it shows, of how many; empty until they are known.
    pub fn pages(self) -> SharedString {
        let total = self.sizes.with(|s| s.len());
        match self.spreads.with(|s| s.get(self.index()).copied()) {
            None => "".into(),
            Some(s) if s.second.is_some() => {
                format!("{}-{} / {total}", s.first + 1, s.last() + 1).into()
            }
            Some(s) => format!("{} / {total}", s.first + 1).into(),
        }
    }
    pub fn duplicate(self) {
        self.state.duplicate(self.tab.with(|t| t.id))
    }
    pub fn flip_direction(self) {
        self.set_rtl(!self.rtl.get_untracked())
    }
    fn set_rtl(self, rtl: bool) {
        self.rtl.set(rtl);
        self.state.set(|s| s.rtl = rtl)
    }
    /// Page by page every page is alone: there is nothing to change.
    pub fn flip_cover(self) {
        if self.state.settings.with_untracked(|s| s.double) {
            self.cover_alone.update(|c| *c = !*c)
        }
    }

    /// Opens the book and keeps its news coming in.
    fn open(self) {
        let (send, news) = async_channel::unbounded();
        let (path, id) = self.tab.with(|t| (t.path.clone(), t.id));
        let start = self.page.get_untracked();
        let opening = loader::open(path, self.state.spools(), start, send.clone());
        self.opening.replace(Some(opening.clone()));
        spawn(async move {
            while let Ok(first) = news.recv().await {
                batch(|| {
                    let mut next = Some(first);
                    while let Some(item) = next {
                        self.hear(item);
                        next = news.try_recv().ok();
                    }
                })
            }
        });
        let loader = self.state.loader();
        let wanting = loader.clone();
        effect(move || self.plan(&wanting, id, &send));
        // The book itself is dropped with its last page being decoded.
        cleanup(move || {
            loader.forget(id);
            opening.close()
        });
    }
    /// Closes the book's files, so that it can be moved: the pages there are
    /// stay on screen until the tab is read anew.
    pub fn let_go(self) {
        self.left.replace(true);
        self.state.loader().forget(self.tab.with(|t| t.id));
        self.book.replace(None);
        if let Some(opening) = self.opening.replace(None) {
            opening.close()
        }
    }
    pub fn has_let_go(self) -> bool {
        self.left.get()
    }
    fn hear(self, news: News) {
        // What was on its way as the files were closed.
        if self.left.get() {
            return;
        }
        match news {
            News::Opened(Err(e)) => {
                log::warn!("a book did not open: {e}");
                self.phase.set(Phase::Failed(e))
            }
            News::Opened(Ok(book)) => {
                self.names.set(Rc::new(book.names.clone()));
                let last = book.len() - 1;
                self.page.update(|p| *p = (*p).min(last));
                self.book.replace(Some(book));
                if let Some(at) = self.at.replace(None) {
                    self.go_to_name(&at);
                }
            }
            News::Sizes(sizes, all) => {
                self.sizes.set(Rc::new(sizes));
                if self.ending.get() {
                    self.last();
                    self.ending.replace(!all);
                }
                self.phase.set(Phase::Open)
            }
            News::Page(want, picture) => {
                if !self.window.with(|w| w.contains(&want)) {
                    return;
                }
                let picture = match picture {
                    Ok(p) => Some(ImageSrc::rgba(p.0.width, p.0.height, p)),
                    Err(e) => {
                        log::info!("page {}: {e}", want.page);
                        None
                    }
                };
                self.pictures.update(|p| {
                    p.insert(want, picture);
                })
            }
        }
    }
    /// Says which pages to decode, the ones read next first, and lets the
    /// rest go.
    fn plan(self, loader: &loader::Loader, id: u64, send: &async_channel::Sender<News>) {
        let area = self.rested.get();
        let (spreads, sizes, rtl) = (self.spreads.get(), self.sizes.get(), self.rtl.get());
        let index = self.index();
        let (ahead, behind) = if self.active.get() { (AHEAD, BEHIND) } else { (0, 0) };
        let Some(book) = self.book.get().filter(|_| area.0 > 0 && !spreads.is_empty()) else {
            return;
        };
        let mut order = vec![index, index + 1, index + 2];
        order.extend(index.checked_sub(1));
        order.extend(index + 3..=index + AHEAD);
        order.extend((index.saturating_sub(BEHIND)..index.saturating_sub(1)).rev());
        let wants: Vec<Want> = order
            .into_iter()
            .filter(|i| (index.saturating_sub(behind)..=index + ahead).contains(i))
            .filter_map(|i| spreads.get(i))
            // Decoded before its size is known, a page would show squeezed
            // into the shape of another, and beside the wrong one.
            .filter(|s| s.pages().all(|p| sizes.get(p).is_some_and(|s| s.is_some())))
            .flat_map(|s| place(*s, &sizes, area, rtl))
            .map(|p| want(&p))
            .collect();
        untracked(|| {
            let kept: HashSet<Want> = wants.iter().copied().collect();
            if self.pictures.with(|p| p.keys().any(|w| !kept.contains(w))) {
                self.pictures.update(|p| p.retain(|w, _| kept.contains(w)))
            }
            let missing =
                self.pictures.with(|p| wants.into_iter().filter(|w| !p.contains_key(w)).collect());
            self.window.replace(kept);
            loader.want(id, &book, missing, send)
        })
    }
}
/// The spread to have on screen after `shown`: the nearest one that is ready
/// on the way to the one asked for.
fn follow(
    spreads: &[Spread],
    to: usize,
    shown: Option<Spread>,
    ready: &HashMap<usize, u64>,
) -> Option<Spread> {
        let target = *spreads.get(to)?;
        if shown == Some(target) {
            return shown;
        }
        let ready = |s: &Spread| s.pages().all(|p| ready.contains_key(&p));
        let from = shown.and_then(|s| spreads.iter().position(|t| *t == s));
        match from {
            _ if ready(&target) => Some(target),
            // A key held down passes pages faster than they are drawn.
            Some(from) if from.abs_diff(to) <= 4 => {
                let step = if to > from { 1isize } else { -1 };
                (1..from.abs_diff(to))
                    .map(|n| spreads[to.saturating_add_signed(-step * n as isize)])
                    .find(ready)
            }
            _ => None,
        }
        .or(shown)
}
impl Reader {
    /// The spreads with layers: the shown one and those a turn away.
    fn mounted(self) -> Vec<Spread> {
        let spreads = self.spreads.get();
        let index = self.index();
        let mut out: Vec<Spread> = self.shown.get().into_iter().collect();
        let near = if self.active.get() { 1 } else { 0 };
        for i in [Some(index), Some(index + near), index.checked_sub(near)].into_iter().flatten() {
            if let Some(s) = spreads.get(i)
                && !out.contains(s)
            {
                out.push(*s)
            }
        }
        out
    }
    /// The pointer shows, until it rests.
    fn wake(self) {
        self.still.set(false);
        let n = self.pointer.with(|p| {
            p.1 += 1;
            p.1
        });
        set_timeout(STILL, move || {
            if self.pointer.with(|p| p.1) == n {
                self.still.set(true)
            }
        });
    }
    /// Remembers how the book is read.
    fn remember(self) {
        if self.phase.get() != Phase::Open || !self.active.get() {
            return;
        }
        let (rtl, cover_alone) = (self.rtl.get(), self.cover_alone.get());
        untracked(|| {
            let path = self.tab.with(|t| t.path.clone());
            self.state.reads(&path, rtl, cover_alone)
        })
    }
}
/// Which spread has the page.
fn place_of(spreads: &[Spread], page: usize) -> usize {
    spreads.partition_point(|s| s.last() < page).min(spreads.len().saturating_sub(1))
}
fn want(p: &Place) -> Want {
    Want { page: p.page, width: p.w, height: p.h }
}

/// A tab's book. It stays mounted, hidden, while another tab shows.
pub fn book_view(state: State, tab: Tab) -> View {
    let r = Reader::new(state, tab);
    state.add_reader(r.tab.with(|t| t.id), r);
    r.open();
    effect(move || {
        let shown = r.shown.get().map(|s| s.first);
        if let Some(at) = r.turned.replace(None) {
            log::debug!("turned to page {shown:?} in {:?}", at.elapsed())
        }
    });
    effect(move || r.remember());
    effect(move || {
        if r.active.get() {
            let (index, count) = (r.index(), r.count());
            r.state.ends.set(Ends { start: index == 0, end: index + 1 >= count, rtl: r.rtl.get() })
        } else {
            r.offered.set(None)
        }
    });
    let room = move || px(if state.full() { 0. } else { size::BAR });
    // A book that did not open has no bar to leave room for.
    let below = move || {
        if r.phase.with(|p| matches!(p, Phase::Failed(_))) { px(0.) } else { room() }
    };
    view()
        .absolute()
        .inset_0()
        .style_when(move || !r.active.get(), |s| s.hidden())
        .role(AccessibilityRole::TabPanel)
        .label(r.tab.with(|t| t.name.clone()))
        .child(
            ui::with_menu(stage(r).size_full(), commands(r))
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .top(room)
                .bottom(below),
        )
        .child(
            keyed_bar(state, Edge::Bottom, move || {
                controls(r)
                    // Nothing to turn in a book that did not open.
                    .style_when(move || r.sizes.with(|s| s.is_empty()), |s| s.hidden())
                    .absolute()
                    .left(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .translate_y(move || {
                        px(if state.bar_out(Edge::Bottom) { 0. } else { size::BAR })
                    })
                    .transition_transform()
                    .duration(ui::motion(ui::MEDIUM))
                    .ease_out()
            }),
        )
        .child(dynamic(move || r.offered.get().map(|way| offer(r, way))))
}
/// The book past the end of this one, or that there is none.
fn offer(r: Reader, way: isize) -> View {
    let Some(path) = r.beside(way) else {
        return ui::no_more(if way > 0 { "最後の本です" } else { "最初の本です" });
    };
    let kind = if way > 0 { "次の本" } else { "前の本" };
    let over = move |on: bool| {
        r.offers.with(|o| o.1 = on);
        if !on {
            r.offer_on()
        }
    };
    let name = library::name(&path);
    ui::offer(kind, name, "もう一度めくると開きます", move || r.pass_on(path.clone(), way < 0), over)
}

/// What the menu on the pages does: what the one on the shelf does to a book.
fn commands(r: Reader) -> Vec<Command> {
    let s = r.state;
    let path = move || r.tab.with(|t| t.path.clone());
    let on_shelf = move || r.shelved.with(|b| b.is_some());
    let favorite = move || r.shelved.with(|b| b.as_ref().is_some_and(|b| s.is_favorite(b)));
    vec![
        Command::new("標準のアプリで開く", move || s.open_outside(path())),
        Command::new("エクスプローラーで表示", move || s.reveal(path())),
        Command::named(move || ui::favorite_label(favorite()).into(), move || r.flip_favorite())
            .keys(move || s.key_name(Action::BookFavorite))
            .apart()
            .shown(on_shelf),
        rename_command(s, path()).keys(move || s.key_name(Action::BookRename)).apart(),
        move_command(s, path()),
        Command::new("削除…", move || r.delete())
            .keys(move || s.key_name(Action::BookDelete))
            .enabled(move || !s.busy.get()),
    ]
}
/// Gives an open book another name.
pub fn rename_command(s: State, path: std::path::PathBuf) -> Command {
    Command::new("名前を変更…", move || s.rename_at(&path)).enabled(move || !s.busy.get())
}
/// Takes an open book to another folder, if it is one of the shelf.
pub fn move_command(s: State, path: std::path::PathBuf) -> Command {
    let there = path.clone();
    Command::new("別のフォルダへ移動…", move || s.pick_one(&path))
        .enabled(move || !s.busy.get())
        .shown(move || s.on_shelf(&there).is_some())
}
/// The pages, and what a pointer on them does.
fn stage(r: Reader) -> View {
    let layout = move |b: &Bounds<Points>| {
        let size = (f32::from(b.size.width), f32::from(b.size.height));
        // A tab behind has no size.
        if size.0 >= 1. && size.1 >= 1. {
            r.stage.set(size)
        }
    };
    effect(move || {
        let area = r.area.get();
        if area.0 == 0 {
            return;
        }
        if r.rested.get_untracked().0 == 0 {
            r.rested.set(area)
        } else {
            set_timeout(REST, move || {
                if r.area.get_untracked() == area {
                    r.rested.set(area)
                }
            });
        }
    });
    // From when it fills the screen, even if the pointer never moves.
    effect(move || {
        if r.active.get() && r.state.full() {
            r.wake()
        }
    });
    let hides = move || {
        r.still.get() && r.state.full() && r.state.peek.get().is_none()
    };
    let half = move || r.stage.get_untracked().0 / 2.;
    view()
        .overflow_hidden()
        .bg(ui::stage_bg)
        .on_layout(layout)
        .cursor(move || if hides() { Cursor::None } else { Cursor::Auto })
        // The keys turn pages wherever the focus is: it has no use here.
        .focusable(false)
        .on_press(move |e: &PressEvent| {
            r.state.at_bars.set(None);
            // A screen reader presses no side.
            if e.clicks == 0 {
                r.turn(1)
            } else {
                r.toward(f32::from(e.position.x) < half())
            }
        })
        .on_aux_click(move |e: &AuxClickEvent| match e.button {
            AuxClickButton::Back => r.turn(-1),
            AuxClickButton::Forward => r.turn(1),
            _ => {}
        })
        .on_wheel(move |e: &WheelEvent| {
            if r.hushed.get() {
                if r.stirred.with(|s| s.elapsed()) < PAUSE {
                    return r.hush();
                }
                r.hushed.replace(false);
            }
            r.stir();
            let by = match e.delta {
                WheelDelta::Lines(d) => d.y.clamp(-1., 1.),
                WheelDelta::Points(d) => f32::from(d.y) / 60.,
            };
            let turned = r.wheel.with(|w| {
                // Turning back takes no more than turning on did.
                if *w * by < 0. {
                    *w = 0.
                }
                *w += by;
                let whole = w.trunc();
                *w -= whole;
                whole
            });
            if turned != 0. {
                r.go(turned as isize)
            }
        })
        .on_mouse_move(move |e: &MouseEvent| {
            if !untracked(|| r.state.full()) {
                return;
            }
            let (x, y) = (f32::from(e.position.x), f32::from(e.position.y));
            // The system also reports one that stays where it is.
            if r.pointer.with(|p| p.0.replace((x, y))) != Some((x, y)) {
                r.wake()
            }
            let end = r.stage.get_untracked().1 - y;
            let was = r.state.peek.get_untracked();
            let now = match was {
                _ if y <= EDGE => Some(Edge::Top),
                _ if end <= EDGE => Some(Edge::Bottom),
                Some(Edge::Top) if y > AWAY => None,
                Some(Edge::Bottom) if end > AWAY => None,
                _ => was,
            };
            if now != was {
                r.state.peek.set(now)
            }
        })
        .child(each(move || r.mounted(), |s: &Spread| *s, move |s, _| layer(r, s.get_untracked())))
        .child(dynamic(move || message(r)))
}
/// One spread. Only the shown one is opaque; the others are drawn ready.
fn layer(r: Reader, spread: Spread) -> View {
    let number = r.layers.with(|n| {
        *n += 1;
        *n
    });
    cleanup(move || {
        r.ready.update(|ready| ready.retain(|_, n| *n != number));
    });
    let shown = move || r.shown.get() == Some(spread);
    view()
        .absolute()
        .inset_0()
        .opacity(move || if shown() { 1_f32 } else { 0. })
        .accessibility_elements_hidden(move || !shown())
        .pointer_events(nsh_core::PointerEvents::None)
        .children(spread.pages().map(move |page| slot(r, spread, page, number)))
}
fn slot(r: Reader, spread: Spread, page: usize, number: u64) -> View {
    let at = move |area: (u32, u32)| {
        place(spread, &r.sizes.get(), area, r.rtl.get())
            .into_iter()
            .find(|p| p.page == page)
            .unwrap_or(Place { page, x: 0, y: 0, w: 1, h: 1 })
    };
    let now = computed(move || at(r.area.get()));
    let wanted = computed(move || want(&at(r.rested.get())));
    // The last picture that was drawn stays until the next one is.
    let drawn = signal(None::<Want>);
    let failed = computed(move || {
        r.pictures.with(|p| matches!(p.get(&wanted.get()), Some(None)))
    });
    let is_ready = move || {
        r.ready.update(|ready| {
            ready.insert(page, number);
        })
    };
    effect(move || {
        if failed.get() {
            is_ready()
        }
    });
    let versions = move || {
        let want = wanted.get();
        let mut out: Vec<Want> = drawn.get().into_iter().collect();
        if !out.contains(&want) && r.pictures.with(|p| matches!(p.get(&want), Some(Some(_)))) {
            out.push(want)
        }
        out
    };
    let points = move |pixels: fn(&Place) -> u32| {
        move || px(pixels(&now.get()) as f32 / r.scale.get())
    };
    view()
        .absolute()
        .left(points(|p| p.x))
        .top(points(|p| p.y))
        .w(points(|p| p.w))
        .h(points(|p| p.h))
        .label(format!("{} ページ", page + 1))
        .child(each(versions, |w: &Want| *w, move |w, _| {
            let w = w.get_untracked();
            let source = r.pictures.with_untracked(|p| p.get(&w).cloned().flatten());
            source.map(|source| {
                // A load that is never reported must not hold the page back.
                set_timeout(UNTOLD, is_ready);
                image(source)
                    .absolute()
                    .inset_0()
                    .object_fit(ResizeMode::Stretch)
                    .fade_duration(0.)
                    .on_load(move |_: &Size<DevicePixels>| {
                        drawn.set(Some(w));
                        is_ready()
                    })
                    .on_error(move |e: &str| {
                        log::warn!("page {page}: {e}");
                        is_ready()
                    })
            })
        }))
        .child(when(failed, move || {
            ui::empty(Glyph::Alert, format!("{} ページ", page + 1), "この画像は読み込めません", vec![])
        }))
}
/// What covers the stage while there is no page to show.
fn message(r: Reader) -> Option<AnyElement> {
    match r.phase.get() {
        Phase::Failed(e) => {
            let id = r.tab.with(|t| t.id);
            let close = ui::text_button("タブを閉じる", None, false, move || r.state.close(id));
            let path = r.tab.with(|t| t.path.clone());
            let shown = path.clone();
            let reveal = ui::text_button("エクスプローラーで表示", None, false, move || {
                r.state.reveal(shown.clone())
            });
            // On the sides they are on at the ends of the slider.
            let rtl = r.rtl.get();
            let step = |left: bool| {
                let on = left == rtl;
                let (label, way) = if on { ("次の本", 1) } else { ("前の本", -1) };
                let glyph = if left { Glyph::SkipLeft } else { Glyph::SkipRight };
                let there = r.beside(way).is_some();
                ui::text_button(label, Some(glyph), on && there, move || r.step(way))
                    .disabled(!there)
                    .into_element()
            };
            let mut actions = vec![close.into_element(), reveal.into_element()];
            // A folder's default app is Explorer, which is there already.
            if e != loader::NOTHING {
                let outside = ui::text_button("標準のアプリで開く", None, false, move || {
                    r.state.open_outside(path.clone())
                });
                actions.insert(1, outside.into_element());
                let delete = ui::danger_button("ファイルを削除…", || true, move || r.delete());
                actions.push(delete.into_element())
            }
            Some(
                ui::empty(
                    Glyph::Alert,
                    "この本を開けません",
                    explain(&e),
                    vec![step(true), step(false)],
                )
                    .child(ui::choices(actions))
                    .absolute()
                    .inset_0()
                    .into_element(),
            )
        }
        _ if r.shown.with(|s| s.is_none()) => {
            let late = signal(false);
            set_timeout(Duration::from_millis(200), move || late.set(true));
            Some(
                view()
                    .absolute()
                    .inset_0()
                    .items_center()
                    .justify_center()
                    .child(when(late, || ui::spinner("読み込んでいます…")))
                    .into_element(),
            )
        }
        _ => None,
    }
}
fn explain(error: &str) -> String {
    let e = error.to_lowercase();
    if e.contains("password") || e.contains("encrypt") {
        "パスワード付きのアーカイブには対応していません。".into()
    } else if e.contains("no pictures") {
        "画像が見つかりませんでした。".into()
    } else {
        "ファイルが壊れているか、移動された可能性があります。".into()
    }
}

fn controls(r: Reader) -> View {
    let state = r.state;
    let book = r.shelved;
    let favorite = move || book.with(|b| b.as_ref().is_some_and(|b| state.is_favorite(b)));
    let double = move || state.settings.with(|s| s.double);
    ui::bar()
        .gap_3()
        .child(
            ui::caption(move || r.pages())
            .min_w(px(84.)),
        )
        .child(beyond(r, true))
        .child(ui::page_slider(
            move || r.slid() as f64,
            move || r.sizes.with(|s| s.len()).max(1) as f64,
            move || r.rtl.get(),
            move |page, dragged| r.slide(page as usize, dragged),
        ))
        .child(beyond(r, false))
        .child(ui::segmented(
            "ページの並べ方",
            &[(true, "見開き"), (false, "単ページ")],
            double,
            move |double| state.set(|s| s.double = double),
        ))
        .child(ui::segmented(
            "読む向き",
            &[(true, "右開き"), (false, "左開き")],
            move || r.rtl.get(),
            move |rtl| r.set_rtl(rtl),
        ))
        // Only the books of the shelf are favorites there.
        .child(when(
            move || book.with(|b| b.is_some()),
            move || {
                ui::tool(
                    Tool {
                        label: Rc::new(move || ui::favorite_label(favorite()).into()),
                        glyph: Rc::new(move || {
                            if favorite() { Glyph::Starred } else { Glyph::Star }
                        }),
                        selected: Some(Rc::new(favorite)),
                        ..Tool::new("", Glyph::Star).keys(move || state.key_names(Action::BookFavorite))
                    },
                    move || r.flip_favorite(),
                )
            },
        ))
        // On only while it shows; off page by page, where it changes nothing.
        .child(
            ui::tool(
                Tool {
                    selected: Some(Rc::new(move || double() && r.cover_alone.get())),
                    ..Tool::new("表紙を1ページで表示", Glyph::Cover)
                        .keys(move || state.key_names(Action::CoverAlone))
                },
                move || r.flip_cover(),
            )
            .disabled(move || !double()),
        )
        .child(
            ui::tool(
                Tool::new("ファイルを削除…", Glyph::Trash)
                    .keys(move || state.key_names(Action::BookDelete)),
                move || r.delete(),
            )
            .disabled(move || state.busy.get()),
        )
        .child(full_button(state))
}
/// The button at an end of the slider, to the book that lies that way.
fn beyond(r: Reader, left: bool) -> impl IntoElement {
    let on = move || left == r.rtl.get();
    let way = move || if on() { 1 } else { -1 };
    ui::tool(
        Tool {
            label: Rc::new(move || if on() { "次の本" } else { "前の本" }.into()),
            ..Tool::new("", if left { Glyph::SkipLeft } else { Glyph::SkipRight }).keys(move || {
                r.state.key_names(if on() { Action::NextBook } else { Action::PreviousBook })
            })
        },
        move || r.step(untracked(way)),
    )
    .disabled(move || r.beside(way()).is_none())
}
/// Into full screen, and out of it.
pub fn full_button(state: State) -> impl IntoElement {
    let window = current_window();
    ui::tool(
        Tool {
            label: Rc::new(move || if state.full() { "全画面を終了" } else { "全画面" }.into()),
            glyph: Rc::new(move || if state.full() { Glyph::Exit } else { Glyph::Full }),
            ..Tool::new("", Glyph::Full).keys(move || {
                let own = state.key_names(Action::FullScreen);
                if own.is_empty() { "F11".into() } else { format!("{own} / F11").into() }
            })
        },
        move || crate::flip_full(state, &window),
    )
}
/// A bar that full screen puts away, but not while the keyboard is in it. A
/// press there gives it the focus too, and does not hold it: the pointer has
/// the bar out by then.
pub fn keyed_bar(
    state: State,
    edge: Edge,
    bar: impl Fn() -> View + 'static,
) -> impl IntoElement {
    ui::while_out(move || state.bar_out(edge), move || keyed(state, edge, bar()))
}
fn keyed(state: State, edge: Edge, bar: View) -> View {
    let handle = element_ref();
    let hold = move || {
        if untracked(|| state.full() && state.peek.get() != Some(edge)) {
            state.at_bars.set(Some(edge))
        }
    };
    handle.on_focus_in(hold);
    handle.on_focus_out(move || {
        // The other bar may have it by now.
        if state.at_bars.get_untracked() == Some(edge) {
            state.at_bars.set(None)
        }
    });
    bar.element_ref(&handle)
        // The focus may be in it still from before it was put away.
        .on_key_down(move |e: &KeyEvent| {
            if e.key == "Tab" {
                hold()
            }
        })
}
