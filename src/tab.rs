//! A shelf tab: which books it lists, and those chosen in it. Every shelf has
//! its own; the books themselves and what is remembered are in [`State`].
use crate::data::library::{self, Item};
use crate::data::store::Sort;
use crate::state::{Place, State};
use nsh_core::element::Stored;
use nsh_core::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Copy)]
pub struct Shelf {
    pub id: u64,
    pub state: State,
    pub place: Signal<Place>,
    pub query: Signal<String>,
    pub sort: Signal<Sort>,
    /// The field the query is typed in.
    pub search: ElementRef,
    /// The book the keys act on.
    pub focused: Signal<Option<Item>>,
    /// Which one that is, and where it was: it stays the same one as others
    /// come before it, the order changes or it gets another name.
    pub held: Stored<Option<(usize, PathBuf)>>,
    /// Counts the times the covers are to take the keyboard focus, scrolled
    /// to the book in focus.
    pub to_covers: Signal<u64>,
    /// The same where they are, without a scroll.
    pub back: Signal<u64>,
    /// Whether there is room for the details beside the covers.
    pub roomy: Signal<bool>,
    /// Whether there is room for the names of all the bar's buttons.
    pub wide: Signal<bool>,
    /// Presses choose books.
    pub choosing: Signal<bool>,
    /// The books chosen; those a search or another folder hides are not
    /// acted on (see `chosen_shown`).
    pub chosen: Signal<HashSet<PathBuf>>,
    /// Where a range of chosen books starts.
    start: Signal<Option<PathBuf>>,
    /// The books it shows, listed once for all that read them. Its view's: a
    /// memo runs whenever the books change, for a tab that was closed too.
    listed: Stored<Option<Memo<Rc<Vec<Item>>>>>,
}
impl PartialEq for Shelf {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Shelf {
    /// Its signals belong to nothing that closes: what asks for a new tab may
    /// be a menu, and tasks may still look at a tab just closed.
    pub fn new(state: State, id: u64, place: Place) -> Self {
        let sort = state.settings.with_untracked(|s| s.sort);
        Owner::detached().run(|| Self {
            id,
            state,
            place: signal(place),
            query: signal(String::new()),
            sort: signal(sort),
            search: element_ref(),
            focused: signal(None),
            held: stored(None),
            to_covers: signal(0),
            back: signal(0),
            roomy: signal(false),
            wide: signal(true),
            choosing: signal(false),
            chosen: signal_with(HashSet::new(), SignalEquals::Never),
            start: signal(None),
            listed: stored(None),
        })
    }
    /// Whether the window shows it.
    pub fn showing(self) -> bool {
        self.state.active.get().is_none() && self.state.shelf.get() == self.id
    }
    /// What its tab says, a search first: a shelf by itself needs no telling
    /// apart.
    pub fn name(self) -> String {
        if self.state.shelves.with(|s| s.len() < 2) {
            return "本棚".into();
        }
        let place = self.place.with(|p| match p {
            Place::All => "本棚".into(),
            Place::Favorites => "お気に入り".into(),
            Place::Folder(f) => library::name(f),
        });
        self.query.with(|q| match q.trim() {
            "" => place,
            q => format!("{q} - {place}"),
        })
    }
    /// Where the folder it shows is.
    pub fn whereabouts(self) -> String {
        self.place.with(|p| match p {
            Place::Folder(f) => f.to_string_lossy().into_owned(),
            _ => String::new(),
        })
    }
    /// Orders this shelf, and those opened from now on.
    pub fn sort_by(self, sort: Sort) {
        self.sort.set(sort);
        self.state.set(|s| s.sort = sort)
    }
    /// Keeps the list of its books for as long as its view is there, which
    /// calls this before anything reads them.
    pub fn keep_listed(self) {
        let listed = computed(move || self.list());
        self.listed.replace(Some(listed));
        cleanup(move || {
            self.listed.with(|l| l.take_if(|l| *l == listed));
        })
    }
    /// The books it shows, in its order.
    pub fn shown(self) -> Rc<Vec<Item>> {
        match self.listed.get() {
            Some(listed) => listed.get(),
            None => self.list(),
        }
    }
    fn list(self) -> Rc<Vec<Item>> {
        let s = self.state;
        let place = self.place.get();
        let query = self.query.get().to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        let items = s.items.get();
        let mut shown: Vec<Item> = items
            .iter()
            .filter(|i| s.is_in(i, &place))
            .filter(|i| {
                let name = i.name.to_lowercase();
                words.iter().all(|w| name.contains(w))
            })
            .cloned()
            .collect();
        // A scan gives them in this order: that leaves next to nothing to do.
        shown.sort_by(library::by_name);
        match self.sort.get() {
            Sort::Name => {}
            Sort::Updated => shown.sort_by_key(|i| std::cmp::Reverse(i.modified)),
            Sort::Read => {
                s.opened.get();
                s.reading.with_untracked(|r| {
                    shown.sort_by_key(|i| std::cmp::Reverse(r.get(&i.path).map_or(0, |p| p.read)))
                })
            }
        }
        Rc::new(shown)
    }

    /// Opens a book it shows, or shows its tab. The books here now are those
    /// before and after it.
    pub fn open(self, path: &Path, behind: bool) {
        let row = untracked(|| self.shown()).iter().map(|i| i.path.clone()).collect();
        self.state.open(path, Rc::new(row), behind)
    }

    // Choosing.

    /// Whether the details can show: there is room, and a book to tell of.
    pub fn has_details(self) -> bool {
        self.roomy.get() && !self.shown().is_empty()
    }
    /// Shows the details or puts them away, where they can show.
    pub fn flip_details(self) {
        if untracked(|| self.has_details()) {
            self.state.set(|s| s.details = !s.details)
        }
    }
    pub fn choose(self, on: bool) {
        batch(|| {
            self.choosing.set(on);
            self.chosen.update(|c| c.clear());
            self.start.set(None)
        })
    }
    /// Chooses a book or lets it go.
    pub fn toggle(self, path: &Path) {
        batch(|| {
            self.choosing.set(true);
            self.chosen.update(|c| {
                if !c.remove(path) {
                    c.insert(path.into());
                }
            });
            self.anchor(path)
        })
    }
    /// Where the next range starts.
    pub fn anchor(self, path: &Path) {
        self.start.set(Some(path.into()))
    }
    /// Chooses the books from the anchor to this one, as Explorer does:
    /// in place of those chosen before, or beside them (`add`). With no
    /// anchor on the shelf the range starts at `from`.
    pub fn choose_to(self, from: &Path, to: &Path, shown: &[Item], add: bool) {
        let place = |p: &Path| shown.iter().position(|i| i.path == p);
        let anchor = self.start.get_untracked().filter(|a| place(a).is_some());
        let anchor = anchor.unwrap_or_else(|| from.into());
        let (Some(start), Some(end)) = (place(&anchor), place(to)) else { return };
        let range = &shown[start.min(end)..=start.max(end)];
        batch(|| {
            self.choosing.set(true);
            self.chosen.update(|c| {
                if !add {
                    c.clear()
                }
                c.extend(range.iter().map(|i| i.path.clone()))
            });
            self.anchor(&anchor)
        })
    }
    pub fn choose_all(self) {
        let shown = untracked(|| self.shown());
        // There is nothing to begin with.
        if shown.is_empty() {
            return;
        }
        batch(|| {
            self.choosing.set(true);
            self.chosen.update(|c| c.extend(shown.iter().map(|i| i.path.clone())))
        })
    }
    /// The chosen books among those it shows now: what is counted is what is
    /// seen, and nothing else is deleted.
    pub fn chosen_shown(self) -> Vec<Item> {
        let shown = self.shown();
        self.chosen.with(|c| shown.iter().filter(|i| c.contains(&i.path)).cloned().collect())
    }
    /// Makes the chosen books favorites, or if all are lets them go.
    pub fn flip_chosen(self) {
        let books = untracked(|| self.chosen_shown());
        let all = untracked(|| books.iter().all(|b| self.state.is_favorite(&b.path)));
        self.state.mark(books.iter().map(|b| b.path.as_path()), !all)
    }
    pub fn delete_chosen(self) {
        self.state.delete(untracked(|| self.chosen_shown()), Some(self.id))
    }
    /// Asks where the chosen books are to go.
    pub fn move_chosen(self) {
        self.state.pick(untracked(|| self.chosen_shown()), Some(self.id))
    }
    /// Asks for another name for the chosen book. Several cannot have one.
    pub fn rename_chosen(self) {
        if let [one] = &untracked(|| self.chosen_shown())[..] {
            self.state.rename(one.clone())
        }
    }
    /// A chosen book is still chosen in its new place, and so is the one the
    /// keys act on.
    pub fn follow(self, old: &Path, new: &Path) {
        self.held.with(|h| {
            if let Some((_, path)) = h
                && path == old
            {
                *path = new.into()
            }
        });
        if self.chosen.with_untracked(|c| c.contains(old)) {
            self.chosen.update(|c| {
                c.remove(old);
                c.insert(new.into());
            })
        }
    }
    /// Lets go of books that were deleted, or moved from here. Choosing is done once all of those
    /// chosen here are gone, or none is left.
    pub fn forget(self, gone: &HashSet<PathBuf>, done: bool) {
        // Doing that to a book that was not chosen leaves the choice alone.
        if self.chosen.with_untracked(|c| gone.iter().any(|p| c.contains(p))) {
            self.chosen.update(|c| c.retain(|p| !gone.contains(p)));
            if done || self.chosen.with_untracked(|c| c.is_empty()) {
                self.choose(false)
            }
        }
    }
}
