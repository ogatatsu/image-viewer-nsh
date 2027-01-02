//! The tabs: of books, of shelves, and those closed that can come back.
use super::{Place, State, now, same};
use crate::data::archive;
use crate::data::library;
use crate::data::store::Record;
use crate::reader::Reader;
use crate::tab::Shelf;
use nsh_core::prelude::*;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    /// The picture to start at (one opened by itself, in its folder).
    pub at: Option<String>,
    /// It starts at its last page: the book after it was left backwards.
    pub from_end: bool,
    /// The books of the shelf it was opened from, as they were then. None for
    /// one opened otherwise: its folder's books are before and after it.
    pub row: Option<Rc<Vec<PathBuf>>>,
    /// The books read in this tab before, and the pages they were left at.
    pub left: Vec<(PathBuf, String)>,
    /// How its reader had it when it was closed or copied: read from right to
    /// left, and the cover alone. None for what is remembered of the book.
    pub look: Option<(bool, bool)>,
}
impl Tab {
    /// A book moved: it keeps its place among the others.
    pub(super) fn follow(&mut self, old: &Path, new: &Path) {
        if let Some(row) = &mut self.row
            && row.iter().any(|p| same(p, old))
        {
            Rc::make_mut(row).iter_mut().filter(|p| same(p, old)).for_each(|p| *p = new.into())
        }
        self.left.iter_mut().filter(|(p, _)| same(p, old)).for_each(|(p, _)| *p = new.into())
    }
}
/// Where the book on screen is at an end: a held key does not go past it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Ends {
    pub start: bool,
    pub end: bool,
    pub rtl: bool,
}
/// A tab that was closed, and its place among those of its kind.
#[derive(Clone)]
pub(super) enum Closed {
    /// `at` is the picture it showed.
    Book {
        tab: Tab,
        place: usize,
    },
    Shelf {
        shelf: Box<Shelf>,
        place: usize,
    },
}
/// How many closed tabs can come back.
const CLOSED: usize = 50;
/// What a path given to the app is.
enum Given {
    /// To register.
    Folder(PathBuf),
    /// To open, at the picture of that name.
    Book(PathBuf, Option<String>),
}
impl Given {
    /// Blocks. `any` file was chosen as a book, whatever its name.
    fn of(path: PathBuf, register: bool, any: bool) -> Option<Self> {
        let is_dir = match std::fs::metadata(&path) {
            Ok(meta) => meta.is_dir(),
            Err(_) if any => false,
            Err(_) => return None,
        };
        if is_dir {
            return Some(if register { Self::Folder(path) } else { Self::Book(path, None) });
        }
        let name = path.file_name()?.to_string_lossy().into_owned();
        match path.parent() {
            Some(folder) if archive::is_picture(&name) => {
                Some(Self::Book(folder.into(), Some(name)))
            }
            _ => (any || archive::is_book(&path)).then_some(Self::Book(path, None)),
        }
    }
}
/// What dropping them on the window does. Blocks.
pub fn invitation(paths: Vec<PathBuf>, register: bool) -> &'static str {
    let (mut folder, mut book) = (false, false);
    for path in paths {
        match Given::of(path, register, false) {
            Some(Given::Folder(_)) => folder = true,
            Some(Given::Book(..)) => book = true,
            None => {}
        }
        if folder && book {
            break;
        }
    }
    match (folder, book) {
        (true, true) => "ドロップしてフォルダを登録し、ファイルを開く",
        (true, false) => "ドロップしてフォルダを登録",
        (false, true) => "ドロップして開く",
        (false, false) => "対応していないファイルです",
    }
}

impl State {
    /// The shelf shown, or the one a closed book comes back to.
    pub fn here(self) -> Shelf {
        let id = self.shelf.get_untracked();
        self.shelves.with_untracked(|s| *s.iter().find(|s| s.id == id).unwrap_or(&s[0]))
    }
    /// The shelves there are, and the closed ones that can come back.
    pub(super) fn every_shelf(self) -> Vec<Shelf> {
        let mut all = self.shelves.get_untracked();
        self.closed.with_untracked(|c| {
            all.extend(c.iter().filter_map(|c| match c {
                Closed::Shelf { shelf, .. } => Some(**shelf),
                Closed::Book { .. } => None,
            }))
        });
        all
    }
    pub fn show_shelf(self, id: u64) {
        batch(|| {
            self.shelf.set(id);
            self.active.set(None)
        })
    }
    /// Another shelf, beside the one there is.
    pub fn open_shelf(self, place: Place) {
        let shelf = Shelf::new(self, self.next_id(), place);
        let here = self.here();
        batch(|| {
            self.shelves.update(|s| {
                let at = s.iter().position(|s| *s == here).map_or(s.len(), |i| i + 1);
                s.insert(at, shelf)
            });
            self.show_shelf(shelf.id)
        })
    }
    /// Closes a shelf, but not the last one.
    pub fn close_shelf(self, id: u64) {
        let shelves = self.shelves.get_untracked();
        let Some(i) = shelves.iter().position(|s| s.id == id) else { return };
        let Some(next) = shelves.get(i + 1).or_else(|| shelves.get(i.checked_sub(1)?)) else {
            return;
        };
        batch(|| {
            if self.shelf.get_untracked() == id {
                self.shelf.set(next.id)
            }
            self.shelves.update(|s| s.retain(|s| s.id != id));
            self.keep_closed(Closed::Shelf { shelf: Box::new(shelves[i]), place: i })
        })
    }
    fn keep_closed(self, one: Closed) {
        self.closed.update(|c| {
            c.push(one);
            let over = c.len().saturating_sub(CLOSED);
            c.drain(..over);
        })
    }
    /// A book that is gone does not come back.
    pub(super) fn forget_closed(self, path: &Path) {
        self.closed.update(|c| {
            c.retain(|c| !matches!(c, Closed::Book { tab, .. } if same(&tab.path, path)))
        })
    }
    /// Whether a closed tab can come back (reading subscribes).
    pub fn can_reopen(self) -> bool {
        self.closed.with(|c| !c.is_empty())
    }
    /// Brings back the tab closed last, where it was: a book at its page, a
    /// shelf as it was left.
    pub fn reopen_closed(self) {
        let mut closed = self.closed.get_untracked();
        let Some(last) = closed.pop() else { return };
        batch(|| {
            self.closed.set(closed);
            match last {
                Closed::Book { tab, place } => self.put_back(tab, place, true),
                Closed::Shelf { shelf, place } => {
                    self.shelves.update(|s| s.insert(place.min(s.len()), *shelf));
                    self.show_shelf(shelf.id)
                }
            }
        })
    }
    /// Opens a tab taken away before again, in its place.
    pub(super) fn put_back(self, tab: Tab, place: usize, show: bool) {
        let id = self.next_id();
        self.tabs.update(|t| t.insert(place.min(t.len()), Tab { id, ..tab }));
        if show {
            self.active.set(Some(id))
        }
    }
    /// Opens those of the `open` tabs, each with its place among all of them,
    /// whose books `wanted` takes. Not one that was opened again meanwhile.
    /// `shown` is the one to show.
    pub(super) fn reopen(
        self,
        open: &[(usize, Tab)],
        wanted: impl Fn(&Path) -> bool,
        shown: Option<u64>,
    ) {
        let again = self.tabs.get_untracked();
        // The places count those that stay away too.
        let mut less = 0;
        for (place, tab) in open {
            if !wanted(&tab.path) || again.iter().any(|t| same(&t.path, &tab.path)) {
                less += 1;
                continue;
            }
            self.put_back(tab.clone(), place - less, shown == Some(tab.id))
        }
    }
    /// The tab, to open again at the page it shows. One not read yet keeps
    /// where it was to start.
    pub(super) fn at_page(self, tab: Tab) -> Tab {
        let reader = self.reader_of(tab.id);
        let at = reader.and_then(|r| r.page_name()).or_else(|| tab.at.clone());
        let look = reader.map(|r| r.look()).or(tab.look);
        Tab { from_end: tab.from_end && at.is_none(), at, look, ..tab }
    }
    /// Opens the book of a tab in another right after it, at the same page,
    /// and shows that.
    pub fn duplicate(self, id: u64) {
        let tabs = self.tabs.get_untracked();
        let Some(place) = tabs.iter().position(|t| t.id == id) else { return };
        let tab = self.at_page(tabs[place].clone());
        batch(|| self.put_back(tab, place + 1, true))
    }
    /// The tab of the book that was shown last, or the first of them if none
    /// was yet.
    fn tab_of(self, path: &Path) -> Option<Tab> {
        let mut found: Vec<Tab> = self
            .tabs
            .with_untracked(|t| t.iter().filter(|t| same(&t.path, path)).cloned().collect());
        let last = self
            .kept
            .with(|k| k.seen.iter().rev().find_map(|id| found.iter().position(|t| t.id == *id)));
        (!found.is_empty()).then(|| found.swap_remove(last.unwrap_or(0)))
    }
    /// Where a tab is in its book, if another has the same book: nothing else
    /// tells them apart (reading subscribes).
    pub fn page_apart(self, id: u64, path: &Path) -> SharedString {
        if self.tabs.with(|t| t.iter().filter(|t| same(&t.path, path)).count()) < 2 {
            return "".into();
        }
        self.mounted.get();
        self.reader_of(id).map(|r| r.pages()).unwrap_or_default()
    }
    /// Whether a tab has the book.
    pub fn is_open(self, path: &Path) -> bool {
        self.tabs.with(|t| t.iter().any(|t| same(&t.path, path)))
    }
    /// Opens a book of a shelf that shows `row`, or shows its tab. `behind`
    /// it always opens in a tab more.
    pub fn open(self, path: &Path, row: Rc<Vec<PathBuf>>, behind: bool) {
        self.open_at(path, None, Some(row), behind)
    }
    /// Opens a book at the page of that name, or shows its tab there; `behind`
    /// as in [`Self::open`].
    fn open_at(self, path: &Path, at: Option<String>, row: Option<Rc<Vec<PathBuf>>>, behind: bool) {
        let open = if behind { None } else { self.tab_of(path) };
        let id = match open {
            Some(mut tab) => {
                if row.is_some() {
                    tab.row = row.clone();
                    self.tabs.update(|t| {
                        t.iter_mut().filter(|t| t.id == tab.id).for_each(|t| t.row = row.clone())
                    })
                }
                match (at, self.reader_of(tab.id)) {
                    (Some(at), Some(reader)) => {
                        if !reader.go_to_name(&at) {
                            return self.renew(Tab { at: Some(at), ..self.at_page(tab) }, false);
                        }
                    }
                    // Opened just now, together with this one.
                    (Some(at), None) => self.tabs.update(|t| {
                        t.iter_mut()
                            .filter(|t| t.id == tab.id)
                            .for_each(|t| t.at = Some(at.clone()))
                    }),
                    _ => {}
                }
                tab.id
            }
            None => {
                let id = self.next_id();
                let name = library::name(path);
                let (from_end, left, look) = (false, vec![], None);
                let tab = Tab { id, path: path.into(), name, at, from_end, row, left, look };
                self.tabs.update(|t| t.push(tab));
                id
            }
        };
        if !behind {
            self.active.set(Some(id))
        }
    }
    /// Goes on from the book of a tab to another in the same tab, whatever the
    /// others have. A book read in this tab before shows the page it was left
    /// at, but for `from_end`.
    pub fn pass_on(self, id: u64, path: &Path, from_end: bool) {
        // The bar the keyboard was in goes with the book.
        self.at_bars.set(None);
        let tab = self.tabs.with_untracked(|t| t.iter().find(|t| t.id == id).cloned());
        let Some(tab) = tab else { return };
        let mut left = tab.left.clone();
        if let Some(page) = self.reader_of(id).and_then(|r| r.page_name()) {
            left.retain(|(p, _)| !same(p, &tab.path));
            left.push((tab.path.clone(), page))
        }
        let at =
            left.iter().find(|(p, _)| !from_end && same(p, path)).map(|(_, page)| page.clone());
        let (path, name) = (path.into(), library::name(path));
        self.renew(Tab { path, name, at, from_end, left, look: None, ..tab }, false)
    }
    /// Reads the book of a tab again as it is given now: for a picture that
    /// came into its folder, or from another place.
    pub(super) fn renew(self, tab: Tab, behind: bool) {
        let (id, old) = (self.next_id(), tab.id);
        let show = !behind || self.active.get_untracked() == Some(old);
        self.kept.with(|k| k.seen.iter_mut().filter(|i| **i == old).for_each(|i| *i = id));
        batch(|| {
            self.tabs.update(|t| {
                if let Some(t) = t.iter_mut().find(|t| t.id == old) {
                    *t = Tab { id, ..tab }
                }
            });
            if show {
                self.active.set(Some(id))
            }
        })
    }
    /// Remembers how the book on screen is read, and that it is now.
    pub fn reads(self, path: &Path, rtl: bool, cover_alone: bool) {
        self.set_record(path, Record { read: now(), rtl, cover_alone });
        self.opened.update(|n| *n += 1)
    }
    pub fn ask_books(self) {
        let extensions = archive::EXTENSIONS.iter().chain(&archive::PICTURES).copied();
        let answer = file_dialog()
            .title("漫画を開く")
            .filter(FileFilter::new("漫画と画像", extensions))
            .open_files();
        spawn(async move { self.open_given(answer.await.unwrap_or_default(), false, true).await });
    }
    /// Files dropped on the window or given at its start: folders dropped on
    /// the shelf are registered, everything else opens.
    pub fn take(self, paths: Vec<PathBuf>, register: bool) {
        if !paths.is_empty() {
            spawn(self.open_given(paths, register, false));
        }
    }
    async fn open_given(self, paths: Vec<PathBuf>, register: bool, any: bool) {
        // A network drive may take long to say what they are.
        let look = move || paths.into_iter().filter_map(|p| Given::of(p, register, any)).collect();
        let given: Vec<Given> = blocking(look).await.unwrap_or_default();
        batch(|| {
            // The folders first: they bring the shelf in front of the books.
            let (mut folders, mut books) = (vec![], vec![]);
            for one in given {
                match one {
                    Given::Folder(path) => folders.push(path),
                    Given::Book(path, at) => books.push((path, at)),
                }
            }
            self.add_folders(folders);
            books.into_iter().for_each(|(path, at)| self.open_at(&path, at, None, false))
        })
    }
    pub fn close(self, id: u64) {
        let tabs = self.tabs.get_untracked();
        let Some(place) = tabs.iter().position(|t| t.id == id) else { return };
        let tab = self.at_page(tabs[place].clone());
        batch(|| {
            self.take_away(id);
            self.keep_closed(Closed::Book { tab, place })
        })
    }
    /// Closes a book that is not to come back by itself.
    pub(super) fn take_away(self, id: u64) {
        let tabs = self.tabs.get_untracked();
        let Some(i) = tabs.iter().position(|t| t.id == id) else { return };
        batch(|| {
            if self.active.get_untracked() == Some(id) {
                let next = tabs.get(i + 1).or_else(|| tabs.get(i.checked_sub(1)?));
                self.active.set(next.map(|t| t.id))
            }
            self.tabs.update(|t| t.retain(|t| t.id != id));
            self.kept.with(|k| k.seen.retain(|i| *i != id))
        })
    }
    /// Shows the tab `by` places after this one: the shelves, then the books.
    pub fn cycle(self, by: isize) {
        let shelves: Vec<_> = self.shelves.with_untracked(|s| s.iter().map(|s| s.id).collect());
        let books: Vec<_> = self.tabs.with_untracked(|t| t.iter().map(|t| t.id).collect());
        let at = match self.active.get_untracked() {
            Some(id) => shelves.len() + books.iter().position(|b| *b == id).unwrap_or(0),
            None => shelves.iter().position(|s| *s == self.here().id).unwrap_or(0),
        };
        let all = (shelves.len() + books.len()) as isize;
        let to = (at as isize + by).rem_euclid(all) as usize;
        match shelves.get(to) {
            Some(id) => self.show_shelf(*id),
            None => self.active.set(Some(books[to - shelves.len()])),
        }
    }
    pub fn add_reader(self, id: u64, reader: Reader) {
        self.kept.with(|k| k.readers.insert(id, reader));
        self.mounted.update(|n| *n += 1);
        cleanup(move || {
            self.kept.try_with(|k| k.readers.remove(&id));
        })
    }
    pub(super) fn reader_of(self, id: u64) -> Option<Reader> {
        self.kept.with(|k| k.readers.get(&id).copied())
    }
    /// The reader shown.
    pub fn reader(self) -> Option<Reader> {
        self.reader_of(self.active.get_untracked()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_drag_says_what_its_drop_does() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, book, other) =
            (dir.path().join("漫画"), dir.path().join("本.zip"), dir.path().join("メモ.txt"));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&book, "").unwrap();
        std::fs::write(&other, "").unwrap();
        let on_shelf =
            |paths: &[&PathBuf]| invitation(paths.iter().map(|p| (*p).clone()).collect(), true);
        assert_eq!(on_shelf(&[&folder]), "ドロップしてフォルダを登録");
        assert_eq!(on_shelf(&[&book, &other]), "ドロップして開く");
        assert_eq!(on_shelf(&[&book, &folder]), "ドロップしてフォルダを登録し、ファイルを開く");
        assert_eq!(on_shelf(&[&other]), "対応していないファイルです");
        // On a book it opens, as everything does there.
        assert_eq!(invitation(vec![folder], false), "ドロップして開く");
    }
}
