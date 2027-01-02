//! Books on their way to another folder, or to another name.
use super::notice::{Back, NAMED, Notice, listed};
use super::tabs::{Closed, Tab};
use super::{State, now, same};
use crate::ask;
use crate::data::history::{Act, Entry};
use crate::data::library::{self, Item};
use crate::data::trash::{self, Plan};
use crate::data::{moving, naming, thumbs};
use nsh_core::prelude::*;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A book and the folder it goes to, or the name it gets where it is.
#[derive(Clone)]
pub(super) struct Trip {
    book: Item,
    to: PathBuf,
    name: Option<OsString>,
    /// Its files as the move left them that this one takes back.
    was: Option<Plan>,
}
/// Books to take elsewhere, or one to give another name.
pub(super) struct Move {
    pub(super) books: Vec<Trip>,
    /// The shelf they were chosen on, if they were.
    pub(super) from: Option<u64>,
    /// It takes back the last one.
    pub(super) undo: bool,
}
/// Books whose new folder is being chosen.
#[derive(Clone)]
pub struct Pick {
    pub books: Rc<Vec<Item>>,
    from: Option<u64>,
}
/// A book whose new name is being asked for.
#[derive(Clone)]
pub struct Naming {
    pub book: Item,
    /// Its name now, without the end that stays (see [`naming::split`]).
    pub title: String,
    pub suffix: String,
    pub is_folder: bool,
}
/// How far a move is.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// The number of the book on its way, from 1.
    pub at: usize,
    pub many: usize,
    pub name: String,
    /// How much is done, from 0 to 100.
    pub done: f32,
    pub undo: bool,
    /// It is only another name.
    pub renames: bool,
    pub stopping: bool,
}
/// What the steps of a move share.
struct Errand {
    job: Arc<moving::Job>,
    registered: Vec<PathBuf>,
    no_settings: bool,
    many: usize,
    /// How much is to be copied, in bytes; 0 where nothing is.
    weight: u64,
    undo: bool,
    /// It is only another name.
    renames: bool,
}
impl Errand {
    /// How far it is at a book, from 0 to 100.
    fn done(&self, at: usize) -> f32 {
        match self.weight {
            0 => (at - 1) as f32 / self.many.max(1) as f32 * 100.,
            all => (self.job.bytes() as f32 / all as f32 * 100.).min(100.),
        }
    }
    fn why(&self, e: moving::Failure) -> &'static str {
        if self.renames { e.why_named() } else { e.why() }
    }
    /// What the history says of a book.
    fn entry(&self, Trip { book, to, name, .. }: &Trip, failed: Option<moving::Failure>) -> Entry {
        Entry {
            at: now(),
            act: match (self.renames, self.undo) {
                (false, false) => Act::Move,
                (false, true) => Act::Undo,
                (true, false) => Act::Rename,
                (true, true) => Act::Unname,
            },
            from: book.path.clone(),
            to: Some(to.join(name.as_deref().or(book.path.file_name()).unwrap_or_default())),
            why: failed.map(|e| self.why(e).into()),
        }
    }
    /// Tells of the books that stayed where they were, and why.
    async fn tell_failed(&self, failed: &[(&Item, moving::Failure)]) {
        let title = if self.renames {
            let what = if self.undo {
                "元に戻せませんでした"
            } else {
                "変更できませんでした"
            };
            format!("「{}」の名前を{what}", failed[0].0.name)
        } else if self.undo {
            format!("{}冊を元の場所へ戻せませんでした", failed.len())
        } else {
            format!("{}冊を移動できませんでした", failed.len())
        };
        let mut kinds: Vec<moving::Failure> = vec![];
        for (_, e) in failed {
            if !kinds.contains(e) {
                kinds.push(*e)
            }
        }
        let about = kinds.into_iter().map(|kind| {
            if self.renames {
                return self.why(kind).to_owned();
            }
            let names = failed.iter().filter(|(_, e)| *e == kind).map(|(b, _)| b.name.as_str());
            format!("{}\n{}", self.why(kind), listed(names.collect::<Vec<_>>().into_iter(), NAMED))
        });
        ask::tell(title, about.collect::<Vec<_>>().join("\n\n")).await
    }
}
/// A book that got where it was to go.
struct Arrived {
    book: Item,
    /// Its cover is there under its new name.
    cover: bool,
    /// Its files, for the way back.
    files: Plan,
}
/// Moves a book that can go, with its thumbnail in `dir`. Blocks.
fn finish(
    ready: moving::Ready,
    old: Item,
    job: &moving::Job,
    registered: &[PathBuf],
    dir: &Path,
    taken: &Mutex<HashSet<PathBuf>>,
) -> Result<Arrived, moving::Failure> {
    let places = ready.places();
    let path = ready.finish(job)?;
    // Nothing else that is there by now goes back with it.
    let files = trash::plan(&path, registered).of(&places);
    let book = Item { name: library::name(&path), path, ..old.clone() };
    // Its cover is still good, under another name.
    let (was, is) = (thumbs::file(dir, &old), thumbs::file(dir, &book));
    // Which is the same but for the capitals.
    let cover = if was == is {
        is.exists()
    } else {
        taken.lock().unwrap_or_else(|e| e.into_inner()).insert(is.clone());
        std::fs::copy(was, is).is_ok()
    };
    Ok(Arrived { book, cover, files })
}
/// What is said once a move is over. `back` is what would take the books that
/// went back; `stopped` whether it was called off before all had gone.
fn outcome(back: &[Trip], undo: bool, stopped: bool) -> Option<String> {
    let text = match (back, undo) {
        ([], _) => return stopped.then(|| "移動を中止しました".to_owned()),
        ([Trip { book: one, name: Some(was), .. }], undo) => {
            let was = library::name(&one.path.with_file_name(was));
            let what = if undo { "戻しました" } else { "変更しました" };
            format!("「{was}」の名前を「{}」に{what}", one.name)
        }
        ([Trip { book: one, .. }], true) => format!("「{}」を元の場所へ戻しました", one.name),
        (some, true) => format!("{}冊を元の場所へ戻しました", some.len()),
        ([Trip { book: one, .. }], false) => {
            format!("「{}」を「{}」へ移動しました", one.name, place_of(one))
        }
        (some, false) => format!("{}冊を「{}」へ移動しました", some.len(), place_of(&some[0].book)),
    };
    Some(if stopped { format!("中止しました。{text}") } else { text })
}
/// The first of the two to be done: the one that counts, or `None`.
async fn either<T>(
    mut work: std::pin::Pin<&mut impl Future<Output = T>>,
    mut other: std::pin::Pin<&mut impl Future>,
) -> Option<T> {
    use std::task::Poll;
    std::future::poll_fn(|cx| match (work.as_mut().poll(cx), other.as_mut().poll(cx)) {
        (Poll::Ready(done), _) => Poll::Ready(Some(done)),
        (_, Poll::Ready(_)) => Poll::Ready(None),
        _ => Poll::Pending,
    })
    .await
}
/// The name of the folder a book is in.
fn place_of(book: &Item) -> String {
    book.path.parent().map(library::name).unwrap_or_default()
}
/// Looks whether a book can have a name. Blocks. With `no_settings` a folder may be
/// a registered one.
fn prepare_name(
    book: &Path,
    name: &OsStr,
    registered: &[PathBuf],
    was: Option<&Plan>,
    no_settings: bool,
) -> Result<moving::Ready, moving::Failure> {
    if no_settings && book.is_dir() {
        return Err(moving::Failure::Unknown);
    }
    moving::prepare_name(book, name, registered, was)
}

impl State {
    /// Asks where the books are to go. `from` as in [`Self::delete`].
    pub fn pick(self, books: Vec<Item>, from: Option<u64>) {
        if !books.is_empty() && !self.busy.get_untracked() {
            self.picking.set(Some(Pick { books: Rc::new(books), from }))
        }
    }
    /// The same for one book of the shelf, by its path.
    pub fn pick_one(self, path: &Path) {
        self.pick(self.shelved(path).into_iter().collect(), None)
    }
    /// Takes the books being asked about to a registered folder.
    pub fn move_to(self, folder: &Path) {
        let Some(Pick { books, from }) = self.picking.get_untracked() else { return };
        self.picking.set(None);
        let books = books.iter().map(|b| Trip {
            book: b.clone(),
            to: folder.into(),
            name: None,
            was: None,
        });
        let books = books.collect();
        self.send_off(Move { books, from, undo: false })
    }
    /// Asks for another name for a book.
    pub fn rename(self, book: Item) {
        if !self.busy.get_untracked() {
            self.kept.with(|k| {
                let _ = k.names.try_send(book);
            })
        }
    }
    /// The same for an open one, by its path.
    pub fn rename_at(self, path: &Path) {
        self.rename(self.book_at(path))
    }
    /// Why the book being asked about cannot have that name, if so.
    pub async fn why_not(self, book: &Path, name: &str) -> Option<&'static str> {
        let (book, name) = (book.to_owned(), name.to_owned());
        let registered = self.settings.with_untracked(|s| s.folders.clone());
        let no_settings = self.no_settings();
        let look = move || {
            prepare_name(&book, OsStr::new(&name), &registered, None, no_settings).map(drop)
        };
        let looked = blocking(look).await.unwrap_or(Err(moving::Failure::Other));
        looked.err().map(|e| e.why_named())
    }
    /// Gives it that name, its whole one.
    pub fn rename_to(self, name: &str) {
        let Some(Naming { book, .. }) = self.naming.get_untracked() else { return };
        self.naming.set(None);
        let Some(to) = book.path.parent().map(Path::to_owned) else { return };
        let trip = Trip { book, to, name: Some(name.into()), was: None };
        self.send_off(Move { books: vec![trip], from: None, undo: false })
    }
    pub(super) fn send_off(self, work: Move) {
        if self.busy.get_untracked() {
            return;
        }
        batch(|| {
            self.busy.set(true);
            self.notice.set(None)
        });
        self.kept.with(|k| {
            k.job = Arc::default();
            let _ = k.moves.try_send(work);
        })
    }
    /// Calls the move off: what is there by now stays there.
    pub fn stop_moving(self) {
        self.kept.with(|k| k.job.stop());
        self.moving.update(|m| {
            if let Some(m) = m {
                m.stopping = true
            }
        })
    }
    /// The same as the app is to end (see [`Self::move_to_close`]).
    pub async fn stop_to_close(self) -> bool {
        self.stop_moving();
        self.move_to_close().await
    }
    /// Whether what is on its way is only another name.
    pub fn is_renaming(self) -> bool {
        self.moving.with_untracked(|m| m.as_ref().is_some_and(|m| m.renames))
    }
    /// Lets the move under way end, as the app is to: whether it still is
    /// then, as nothing is left to tell.
    pub async fn move_to_close(self) -> bool {
        self.closing.set(true);
        while self.moving.with_untracked(|m| m.is_some()) {
            timer(Duration::from_millis(20)).await
        }
        self.closing.get_untracked()
    }
    pub(super) async fn move_as_asked(self, asked: async_channel::Receiver<Move>) {
        while let Ok(work) = asked.recv().await {
            self.carry(work).await;
            self.busy.set(false)
        }
    }
    /// Opens the dialog for a book's new name, as it is asked for.
    pub(super) async fn name_as_asked(self, asked: async_channel::Receiver<Item>) {
        while let Ok(book) = asked.recv().await {
            let path = book.path.clone();
            let is_folder = blocking(move || path.is_dir()).await.unwrap_or(false);
            // Another dialog may have come meanwhile.
            if self.busy.get_untracked() || untracked(|| self.in_dialog()) {
                continue;
            }
            let name = book.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let (title, suffix) = naming::split(&name, is_folder);
            let (title, suffix) = (title.to_owned(), suffix.to_owned());
            self.naming.set(Some(Naming { book, title, suffix, is_folder }))
        }
    }
    /// Takes the books where they are to go, one after the other, and tells how
    /// it went.
    async fn carry(self, Move { books, from, undo }: Move) {
        let renames = books.iter().any(|t| t.name.is_some());
        // Those there already have nowhere to go.
        let (there, books): (Vec<_>, Vec<_>) = books.into_iter().partition(|t| {
            t.name.is_none() && t.book.path.parent().is_some_and(|p| same(p, &t.to))
        });
        let mut errand = Errand {
            job: self.kept.with(|k| k.job.clone()),
            registered: self.settings.with_untracked(|s| s.folders.clone()),
            no_settings: self.no_settings(),
            many: books.len(),
            weight: 0,
            undo,
            renames,
        };
        self.show_progress(&errand, 1, books.first().map_or("", |t| t.book.name.as_str()));
        let all: Vec<_> = books.iter().map(|t| (t.book.path.clone(), t.to.clone())).collect();
        let weigh = move || if renames { 0 } else { moving::weigh(&all) };
        errand.weight = blocking(weigh).await.unwrap_or(0);

        let mut gone: HashSet<PathBuf> = there.into_iter().map(|t| t.book.path).collect();
        let (mut back, mut failed) = (vec![], vec![]);
        for (i, trip) in books.iter().enumerate() {
            let went = self.carry_one(&errand, i + 1, trip).await;
            self.log(vec![errand.entry(trip, went.as_ref().err().copied())]).await;
            match went {
                Ok(arrived) => {
                    gone.insert(trip.book.path.clone());
                    back.extend(self.settle_in(trip, arrived, from))
                }
                Err(e) => {
                    // What was let go is read again where it is.
                    self.take_up(&trip.book.path, &trip.book.path);
                    failed.push((&trip.book, e))
                }
            }
        }

        if let Some(shelf) = self.every_shelf().into_iter().find(|s| Some(s.id) == from) {
            shelf.forget(&gone, failed.is_empty())
        }
        let all = failed.len();
        failed.retain(|(_, e)| *e != moving::Failure::Stopped);
        let stopped = failed.len() < all;
        // The window stays to tell of what did not go, as in deleting. Before
        // the move is over: who closes it looks then.
        if !failed.is_empty() {
            self.closing.set(false)
        }
        self.moving.set(None);
        self.rescan();
        if self.closing.get_untracked() {
            return;
        }
        if !failed.is_empty() {
            errand.tell_failed(&failed).await
        }
        let Some(text) = outcome(&back, undo, stopped) else { return };
        let back = if undo || back.is_empty() { Back::Nothing } else { Back::Move(Rc::new(back)) };
        self.notice.set(Some(Notice { id: self.next_id(), text, back }))
    }
    /// Shows how far a move is: at the book of that number, from 1.
    fn show_progress(self, errand: &Errand, at: usize, name: &str) {
        let &Errand { many, undo, renames, .. } = errand;
        let (done, stopping) = (errand.done(at), errand.job.stopped());
        self.moving.set(Some(Progress {
            at,
            many,
            name: name.into(),
            done,
            undo,
            renames,
            stopping,
        }))
    }
    /// Takes one book where it is to go.
    async fn carry_one(
        self,
        errand: &Errand,
        at: usize,
        trip: &Trip,
    ) -> Result<Arrived, moving::Failure> {
        let ready = self.make_ready(errand, at, trip).await?;
        // What is open has its file open.
        self.let_go(&trip.book.path);
        let (dir, taken) = self.kept.with(|k| (k.paths.thumbs(), k.taken.clone()));
        let (old, job, registered) =
            (trip.book.clone(), errand.job.clone(), errand.registered.clone());
        blocking(move || finish(ready, old, &job, &registered, &dir, &taken))
            .await
            .unwrap_or(Err(moving::Failure::Other))
    }
    /// Does all that takes long of it, and shows how far that is.
    async fn make_ready(
        self,
        errand: &Errand,
        at: usize,
        Trip { book, to, name, was }: &Trip,
    ) -> Result<moving::Ready, moving::Failure> {
        self.show_progress(errand, at, &book.name);
        let no_settings = errand.no_settings;
        let (path, to, name, was) = (book.path.clone(), to.clone(), name.clone(), was.clone());
        let (job, registered) = (errand.job.clone(), errand.registered.clone());
        let look = blocking(move || {
            if let Some(name) = name {
                return prepare_name(&path, &name, &registered, was.as_ref(), no_settings);
            }
            // It may be a registered one.
            if no_settings && path.is_dir() {
                return Err(moving::Failure::Unknown);
            }
            moving::prepare_known(&path, &to, &registered, was.as_ref(), &job)
        });
        let mut looked = std::pin::pin!(look);
        loop {
            let tick = std::pin::pin!(timer(Duration::from_millis(100)));
            match either(looked.as_mut(), tick).await {
                Some(ready) => return ready.unwrap_or(Err(moving::Failure::Other)),
                None => self.show_progress(errand, at, &book.name),
            }
        }
    }
    /// Has the app know a book that went at its new place. What would take it
    /// back.
    fn settle_in(
        self,
        Trip { book: old, name, .. }: &Trip,
        Arrived { book, cover, files }: Arrived,
        from: Option<u64>,
    ) -> Option<Trip> {
        self.follow(old, &book, cover, from);
        let here = self.here();
        if name.is_some()
            && self.active.get_untracked().is_none()
            && here.focused.with_untracked(|f| f.as_ref().is_some_and(|f| f.path == book.path))
        {
            // Its name may have taken it far from where it was.
            here.to_covers.update(|n| *n += 1)
        }
        let to = old.path.parent()?.to_owned();
        let name = name.as_ref().and(old.path.file_name()).map(Into::into);
        Some(Trip { book, to, name, was: Some(files) })
    }
    /// All that is known of a book goes with it to its new place.
    pub(super) fn follow(self, old: &Item, new: &Item, cover: bool, from: Option<u64>) {
        batch(|| {
            // What was known of another that once was there does not hold.
            self.favorites.update(|f| {
                if f.remove(&old.path) {
                    f.insert(new.path.clone())
                } else {
                    f.remove(&new.path)
                };
            });
            self.reading.update(|r| match r.remove(&old.path) {
                Some(record) => drop(r.insert(new.path.clone(), record)),
                None => drop(r.remove(&new.path)),
            });
            self.save();
            if cover {
                let file = self.cover_file(new);
                self.covers.update(|c| {
                    c.insert(file, true);
                })
            }
            self.items.update(|items| {
                // A scan may have seen it there already.
                let others = items.iter().filter(|i| i.path != new.path);
                let moved = others.map(|i| if i.path == old.path { new } else { i });
                *items = Rc::new(moved.cloned().collect())
            });
            // Where they were chosen to be moved, that is done.
            for shelf in self.every_shelf().into_iter().filter(|s| Some(s.id) != from) {
                shelf.follow(&old.path, &new.path)
            }
            self.closed.update(|c| {
                for c in c {
                    if let Closed::Book { tab, .. } = c {
                        if same(&tab.path, &old.path) {
                            tab.path = new.path.clone();
                            tab.name = new.name.clone()
                        }
                        tab.follow(&old.path, &new.path)
                    }
                }
            });
            self.tabs.update(|t| t.iter_mut().for_each(|t| t.follow(&old.path, &new.path)));
            self.take_up(&old.path, &new.path);
        });
        // A scan under way would bring the book back to where it was. There is
        // another once all are moved.
        self.kept.with(|k| k.scan.fetch_add(1, Ordering::Relaxed));
        self.scanning.set(false)
    }
    /// Closes a book's files under the pages that show.
    fn let_go(self, path: &Path) {
        let open = self.tabs.with_untracked(|t| {
            t.iter().filter(|t| same(&t.path, path)).map(|t| t.id).collect::<Vec<_>>()
        });
        open.into_iter().filter_map(|id| self.reader_of(id)).for_each(|r| r.let_go())
    }
    /// Reads the book of a tab [`Self::let_go`] closed, from where it is now
    /// and at the page it showed.
    fn take_up(self, old: &Path, new: &Path) {
        let open: Vec<Tab> = self
            .tabs
            .with_untracked(|t| t.iter().filter(|t| same(&t.path, old)).cloned().collect());
        for tab in open {
            let reader = self.reader_of(tab.id);
            if old == new && reader.is_none_or(|r| !r.has_let_go()) {
                continue;
            }
            let (path, name) = (new.into(), library::name(new));
            self.renew(Tab { path, name, ..self.at_page(tab) }, true)
        }
    }
}
