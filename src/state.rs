//! What the window shows and what is remembered, shared by its screens.
use crate::data::history::{Act, Entry, Log};
use crate::data::library::{self, Item};
use crate::data::loader::Loader;
use crate::data::moving::{self, Job};
use crate::data::store::{self, Favorites, Paths, Record, Reading, Settings, Trouble, Turns};
use crate::data::thumbs::{self, Thumbs};
use crate::data::naming;
use crate::data::trash::{self, Binned, Failure, Kept as InBin, Plan};
use crate::data::archive;
use crate::keys::{self, Action, Changes};
use crate::reader::Reader;
use crate::tab::Shelf;
use nsh_core::desktop::WindowMode;
use nsh_core::element::Stored;
use nsh_core::prelude::*;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
    fn follow(&mut self, old: &Path, new: &Path) {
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
enum Closed {
    /// `at` is the picture it showed.
    Book { tab: Tab, place: usize },
    Shelf { shelf: Box<Shelf>, place: usize },
}
/// How many closed tabs can come back.
const CLOSED: usize = 50;
/// Which books a shelf shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    All,
    Favorites,
    /// Those in a registered folder.
    Folder(PathBuf),
}
struct Kept {
    paths: Paths,
    /// Files that are there but could not be read: this run does not write
    /// them, or it would replace what they hold with next to nothing.
    unread: Vec<PathBuf>,
    /// Files whose contents made no sense, and where they are kept.
    broken: Vec<(PathBuf, PathBuf)>,
    loader: Loader,
    thumbs: Thumbs,
    readers: HashMap<u64, Reader>,
    /// The tabs of books that were shown, the latest last.
    seen: Vec<u64>,
    next: u64,
    /// The number of the latest scan.
    scan: Arc<AtomicU64>,
    /// Keeping what a scan found.
    keeping: Turns,
    /// The thumbnails books took with them as they moved, which a scan from
    /// before does not know of.
    taken: Arc<Mutex<HashSet<PathBuf>>>,
    saves: u64,
    saving: Turns,
    /// The last save failed.
    unsaved: bool,
    /// What is still to go into the history.
    log: Log,
    save: async_channel::Sender<()>,
    scans: async_channel::Sender<Scan>,
    /// The books, and the shelf they were chosen on.
    deletes: async_channel::Sender<(Vec<Item>, Option<u64>)>,
    restores: async_channel::Sender<Rc<Deletion>>,
    moves: async_channel::Sender<Move>,
    /// Books to ask another name for.
    names: async_channel::Sender<Item>,
    /// The move under way, to call it off.
    job: Arc<Job>,
    /// Books to open in another app, and those to show in Explorer.
    outside: async_channel::Sender<Outside>,
    /// Where a run without a data directory (a test) keeps its files.
    _temp: Option<tempfile::TempDir>,
}
enum Outside {
    Open(PathBuf),
    Reveal(PathBuf),
}
/// A book and the folder it goes to, or the name it gets where it is.
#[derive(Clone)]
struct Trip {
    book: Item,
    to: PathBuf,
    name: Option<OsString>,
    /// Its files as the move left them that this one takes back.
    was: Option<Plan>,
}
/// Books to take elsewhere, or one to give another name.
struct Move {
    books: Vec<Trip>,
    /// The shelf they were chosen on, if they were.
    from: Option<u64>,
    /// It takes back the last one.
    undo: bool,
}
/// Books that were deleted, and what goes back with them.
struct Deletion {
    books: Vec<Gone>,
    /// Their tabs, each with its place and at the page it showed.
    open: Vec<(usize, Tab)>,
    /// The tab shown before, and the one after.
    was: Option<u64>,
    is: Option<u64>,
}
struct Gone {
    book: Item,
    bin: Binned,
    /// It was on the shelf, not of a folder that is not registered.
    on_shelf: bool,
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
/// What the last move or deletion came to.
#[derive(Clone)]
pub struct Notice {
    pub id: u64,
    pub text: String,
    back: Back,
}
/// What "undo" does.
#[derive(Clone)]
enum Back {
    Nothing,
    /// The books moved, each on its way back.
    Move(Rc<Vec<Trip>>),
    Restore(Rc<Deletion>),
}
impl Notice {
    pub fn can_undo(&self) -> bool {
        !matches!(self.back, Back::Nothing)
    }
}
struct Scan {
    number: u64,
    items: Vec<Item>,
    missing: Vec<PathBuf>,
}
#[derive(Clone, Copy)]
pub struct State {
    pub settings: Signal<Settings>,
    /// What the user changed of the commands' keys.
    pub keys: Memo<Changes>,
    /// The dialog that changes them is open: they do nothing meanwhile.
    pub keys_open: Signal<bool>,
    pub reading: Signal<Reading>,
    pub favorites: Signal<Favorites>,
    /// Counts the books opened: their order on the shelf may have changed.
    pub opened: Signal<u64>,
    pub items: Signal<Rc<Vec<Item>>>,
    /// Registered folders that could not be read.
    pub missing: Signal<Vec<PathBuf>>,
    pub scanning: Signal<bool>,
    /// The thumbnails known to be there (`true`) or impossible.
    pub covers: Signal<HashMap<PathBuf, bool>>,
    /// The open books, each in any number of tabs.
    pub tabs: Signal<Vec<Tab>>,
    /// Counts the readers that came: a tab is there before its reader.
    mounted: Signal<u64>,
    /// The open book shown, or none: a shelf is.
    pub active: Signal<Option<u64>>,
    pub ends: Signal<Ends>,
    /// The shelf tabs, never none.
    pub shelves: Signal<Vec<Shelf>>,
    /// The shelf shown, or the one that was before a book.
    pub shelf: Signal<u64>,
    /// The tabs closed in this run, the latest last.
    closed: Signal<Vec<Closed>>,
    /// Books are being deleted or moved, or asked about: one thing at a time.
    pub busy: Signal<bool>,
    /// The dialog that asks where books are to go.
    pub picking: Signal<Option<Pick>>,
    /// The dialog that asks for a book's new name.
    pub naming: Signal<Option<Naming>>,
    pub moving: Signal<Option<Progress>>,
    /// How many books are on their way to the Recycle Bin, or back.
    pub deleting: Signal<usize>,
    /// They are on their way back.
    pub restoring: Signal<bool>,
    pub notice: Signal<Option<Notice>>,
    /// The dialog that lists what was done to the files.
    pub history_open: Signal<bool>,
    /// Counts the changes to that list.
    pub logged: Signal<u64>,
    /// Something to remember could not be written: it is only in memory.
    pub unsaved: Signal<bool>,
    /// The card that says so.
    pub tell_unsaved: Signal<bool>,
    /// Whether to close it all the same is being asked.
    pub asked: Signal<bool>,
    /// The window goes as soon as the move is called off, or the deletion done.
    pub closing: Signal<bool>,
    /// Whether the window fills the screen, once there is one.
    pub window_full: Signal<Option<Memo<bool>>>,
    /// The window's mode when it was last not in full screen.
    pub before_full: Signal<WindowMode>,
    /// The full screen's bar the pointer has out. It is the window's, not a
    /// book's: changing tabs in the strip leaves the strip where it is.
    pub peek: Signal<Option<Edge>>,
    /// The full screen's bar the keyboard is in: it stays meanwhile.
    pub at_bars: Signal<Option<Edge>>,
    /// Whether a file of what is remembered was there but could not be read.
    pub unread: bool,
    kept: Stored<Kept>,
}

/// Where a bar is that full screen puts away: the strip, or the reader's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// Windows paths name one file whatever their case.
pub(crate) fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}
/// Whether `path` is in the folder, or is it, whatever their case.
fn within(path: &Path, folder: &Path) -> bool {
    let mut parts = path.components();
    folder.components().all(|f| {
        parts.next().is_some_and(|p| p == f || same(p.as_ref(), f.as_ref()))
    })
}
/// The first of the books found in several folders, one of which is in
/// another.
fn once(seen: &mut HashSet<String>, item: &Item) -> bool {
    seen.insert(item.path.to_string_lossy().to_lowercase())
}
fn dirs() -> (Paths, Option<tempfile::TempDir>) {
    if let Some(dir) = std::env::var_os("IMAGE_VIEWER_DATA").map(PathBuf::from) {
        return (Paths { cache: dir.join("cache"), data: dir }, None);
    }
    if let (Some(data), Some(cache)) = (data_dir(), nsh_core::cache_dir()) {
        return (Paths { data, cache }, None);
    }
    let temp = tempfile::tempdir().expect("a directory for the run");
    let data = temp.path().to_owned();
    (Paths { cache: data.join("cache"), data }, Some(temp))
}

/// What the files that could not be made out are.
#[derive(Default)]
struct Troubles {
    unread: Vec<PathBuf>,
    broken: Vec<(PathBuf, PathBuf)>,
}
impl Troubles {
    /// What the file says, or the default with its trouble noted.
    fn load<T: serde::de::DeserializeOwned + Default>(&mut self, file: PathBuf) -> T {
        store::load(&file).unwrap_or_else(|trouble| {
            match trouble {
                Trouble::Held => self.unread.push(file),
                Trouble::Broken(aside) => self.broken.push((file, aside)),
            }
            T::default()
        })
    }
}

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
            Some(folder) if archive::is_picture(&name) => Some(Self::Book(folder.into(), Some(name))),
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

/// How many books a question names.
const NAMED: usize = 5;
/// Some names, one on a line, and how many more there are than `most`.
pub fn listed<'a>(names: impl ExactSizeIterator<Item = &'a str>, most: usize) -> String {
    let rest = names.len().saturating_sub(most);
    let mut lines: Vec<_> = names.take(most).map(|n| format!("・{n}")).collect();
    if rest > 0 {
        lines.push(format!("ほか{rest}冊"))
    }
    lines.join("\n")
}
/// What deleting them does.
fn about(books: &[Item], plans: &[Plan]) -> String {
    let mut parts = vec![];
    if books.len() > 1 {
        parts.push(listed(books.iter().map(|b| b.name.as_str()), NAMED))
    }
    parts.push("ファイルをWindowsのごみ箱へ移します。ごみ箱から元に戻せます。".into());
    for plan in plans.iter().filter(|p| !p.is_folder && p.files.len() > 1) {
        let name = library::name(&plan.book);
        parts.push(format!("「{name}」は分割RARのため、{}個のファイルをまとめて移します。", plan.files.len()))
    }
    // The pictures that go with their folder, or out of it.
    let count = |keeps: bool| {
        plans.iter().filter(|p| p.keeps_folder == keeps).filter_map(|p| p.pictures()).reduce(|a, b| a + b)
    };
    if let Some(n) = count(false) {
        parts.push(format!("画像フォルダは、中の画像{n}枚ごとフォルダ全体を移します。"))
    }
    if let Some(n) = count(true) {
        parts.push(format!("ほかのファイルも入っている画像フォルダは、フォルダを残して中の画像{n}枚だけを移します。"))
    }
    parts.join("\n\n")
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
    /// Made once, in the app's root, which its tasks live as long as.
    pub fn new() -> Self {
        let (paths, temp) = dirs();
        let spools = paths.spools();
        std::thread::spawn(move || archive::clear_spools(&spools));
        let (covers_in, covers_out) = async_channel::unbounded();
        let (save, saves) = async_channel::unbounded();
        let (scans, scanned) = async_channel::unbounded::<Scan>();
        let (outside, to_open) = async_channel::unbounded::<Outside>();
        let (moves, to_move) = async_channel::unbounded::<Move>();
        let (names, to_name) = async_channel::unbounded::<Item>();
        let (restores, to_restore) = async_channel::unbounded::<Rc<Deletion>>();
        let (deletes, to_delete) = async_channel::unbounded::<(Vec<Item>, Option<u64>)>();
        // Earlier versions kept how far a book was read: that is not to stay.
        let old = std::fs::read_to_string(paths.reading()).is_ok_and(|r| r.contains("\"pages\""));
        let mut troubles = Troubles::default();
        let settings = troubles.load(paths.settings());
        let reading = troubles.load(paths.reading());
        let favorites = troubles.load(paths.favorites());
        let Troubles { unread, broken } = troubles;
        let settings = signal(settings);
        let s = Self {
            settings,
            keys: computed(move || settings.with(|s| s.keys.clone())),
            keys_open: signal(false),
            reading: signal_with(reading, SignalEquals::Never),
            favorites: signal_with(favorites, SignalEquals::Never),
            opened: signal(0),
            items: signal(Rc::new(store::load(&paths.shelf()).unwrap_or_default())),
            missing: signal(vec![]),
            scanning: signal(false),
            covers: signal_with(HashMap::new(), SignalEquals::Never),
            tabs: signal(vec![]),
            mounted: signal(0),
            active: signal(None),
            ends: signal(Ends::default()),
            shelves: signal(vec![]),
            shelf: signal(0),
            closed: signal_with(vec![], SignalEquals::Never),
            busy: signal(false),
            picking: signal_with(None, SignalEquals::Never),
            naming: signal_with(None, SignalEquals::Never),
            moving: signal(None),
            deleting: signal(0),
            restoring: signal(false),
            notice: signal_with(None, SignalEquals::Never),
            history_open: signal(false),
            logged: signal(0),
            unsaved: signal(false),
            tell_unsaved: signal(false),
            asked: signal(false),
            closing: signal(false),
            window_full: signal_with(None, SignalEquals::Never),
            before_full: signal(WindowMode::Normal),
            peek: signal(None),
            at_bars: signal(None),
            unread: !unread.is_empty(),
            kept: stored(Kept {
                paths,
                unread,
                broken,
                loader: Loader::start(),
                thumbs: Thumbs::new(covers_in),
                readers: HashMap::new(),
                seen: vec![],
                next: 1,
                scan: Arc::default(),
                keeping: Turns::default(),
                taken: Default::default(),
                saves: 0,
                saving: Turns::default(),
                unsaved: false,
                log: Log::default(),
                save,
                scans,
                deletes,
                restores,
                moves,
                names,
                job: Arc::default(),
                outside,
                _temp: temp,
            }),
        };
        s.shelves.set(vec![Shelf::new(s, 0, Place::All)]);
        if old {
            s.save()
        }
        spawn(async move {
            while let Ok(first) = covers_out.recv().await {
                s.covers.update(|c| {
                    c.insert(first.0, first.1);
                    while let Ok((file, made)) = covers_out.try_recv() {
                        c.insert(file, made);
                    }
                });
                // One redraw for the thumbnails of a moment.
                timer(Duration::from_millis(16)).await;
            }
        });
        spawn(async move {
            while saves.recv().await.is_ok() {
                timer(Duration::from_millis(500)).await;
                while saves.try_recv().is_ok() {}
                if let Ok(done) = blocking(s.writing()).await {
                    s.wrote(done)
                }
                s.log(vec![]).await
            }
        });
        spawn(async move {
            while let Ok(scan) = scanned.recv().await {
                if s.kept.with(|k| k.scan.load(Ordering::Relaxed)) != scan.number {
                    continue;
                }
                s.keep(scan.number, scan.items.clone());
                batch(|| {
                    s.forget_covers(&scan.items);
                    s.scanning.set(false);
                    s.missing.set(scan.missing);
                    s.items.set(Rc::new(scan.items));
                });
                // What could not be read may be by now, though the books are
                // the same ones.
                if s.covers.with_untracked(|c| c.values().any(|made| !made)) {
                    s.fill_covers()
                }
            }
        });
        // Here rather than where it was asked for: the button that asks goes
        // away before the work is done, and its tasks with it.
        spawn(async move {
            while let Ok((books, from)) = to_delete.recv().await {
                s.ask_and_delete(books, from).await;
                s.busy.set(false)
            }
        });
        spawn(async move {
            while let Ok(gone) = to_restore.recv().await {
                s.restore(&gone).await;
                s.busy.set(false)
            }
        });
        spawn(async move {
            while let Ok(work) = to_move.recv().await {
                s.carry(work).await;
                s.busy.set(false)
            }
        });
        // Here for the same reason: a menu's tasks end as it closes.
        spawn(async move {
            while let Ok(book) = to_name.recv().await {
                let path = book.path.clone();
                let is_folder = blocking(move || path.is_dir()).await.unwrap_or(false);
                // Another dialog may have come meanwhile.
                if s.busy.get_untracked() || untracked(|| s.in_dialog()) {
                    continue;
                }
                let name = book.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let (title, suffix) = naming::split(&name, is_folder);
                let (title, suffix) = (title.to_owned(), suffix.to_owned());
                s.naming.set(Some(Naming { book, title, suffix, is_folder }))
            }
        });
        spawn(async move {
            while let Ok(what) = to_open.recv().await {
                let (path, went, title, about) = match what {
                    Outside::Open(path) => {
                        let went = open_path(path.clone()).await;
                        (path, went, "を標準のアプリで開けませんでした", "この種類のファイルを開くアプリが決まっていないか、ファイルが移動された可能性があります。")
                    }
                    Outside::Reveal(path) => {
                        let went = show_place(path.clone()).await;
                        (path, went, "の場所を表示できませんでした", "ドライブが接続されていないか、フォルダが移動された可能性があります。")
                    }
                };
                let Err(e) = went else { continue };
                log::warn!("{}: {e}", path.display());
                let _ = nsh_base::alert_dialog()
                    .title(format!("「{}」{title}", library::name(&path)))
                    .description(about)
                    .cancel("ok", "閉じる")
                    .close_on_escape(true)
                    .show()
                    .await;
            }
        });
        // Thumbnails of everything, behind those in view.
        effect(move || {
            s.items.get();
            untracked(|| s.fill_covers())
        });
        effect(move || {
            if let Some(id) = s.active.get() {
                s.kept.with(|k| {
                    k.seen.retain(|i| *i != id);
                    k.seen.push(id)
                })
            }
        });
        s
    }
    /// The thumbnail of a book that was gone was removed (see [`Self::keep`]):
    /// whether one is there is known only for the books listed before too.
    fn forget_covers(self, items: &[Item]) {
        let files = |items: &[Item]| -> HashSet<_> {
            items.iter().map(|i| self.cover_file(i)).collect()
        };
        let (old, new) = (self.items.with_untracked(|i| files(i)), files(items));
        let stays = |file: &PathBuf| old.contains(file) && new.contains(file);
        if self.covers.with_untracked(|c| !c.keys().all(stays)) {
            self.covers.update(|c| c.retain(|f, _| stays(f)))
        }
    }
    /// Asks for the thumbnails of all books; those there are stay.
    fn fill_covers(self) {
        let rest = self.items.with_untracked(|i| i.iter().map(|i| self.request(i)).collect());
        self.kept.with(|k| k.thumbs.fill(rest))
    }

    pub fn full(self) -> bool {
        self.window_full.get().is_some_and(|f| f.get())
    }
    /// Whether the bar is on screen.
    pub fn bar_out(self, edge: Edge) -> bool {
        !self.full()
            // The shelf has the strip above it always.
            || (edge == Edge::Top && self.active.get().is_none())
            || self.peek.get() == Some(edge)
            || self.at_bars.get() == Some(edge)
    }
    pub fn loader(self) -> Loader {
        self.kept.with(|k| k.loader.clone())
    }
    pub fn spools(self) -> PathBuf {
        self.kept.with(|k| k.paths.spools())
    }

    // Saving.

    /// Saves settings, record and favorites in a moment.
    pub fn save(self) {
        self.kept.with(|k| {
            let _ = k.save.try_send(());
        })
    }
    /// Saves them now, as the app is about to end, and says whether nothing is
    /// left unsaved. Blocks.
    pub fn save_now(self) -> bool {
        self.wrote(self.writing()());
        let (path, log) = self.kept.with(|k| (k.paths.history(), k.log.clone()));
        log.write(&path);
        self.note_unsaved();
        !self.unsaved.get_untracked()
    }
    /// Takes in what came of a save: `None` if a later one was done before.
    fn wrote(self, done: Option<bool>) {
        if let Some(done) = done {
            self.kept.with(|k| k.unsaved = !done);
            self.note_unsaved()
        }
    }
    fn note_unsaved(self) {
        let unsaved = self.kept.with(|k| k.unsaved || k.log.is_unsaved());
        batch(|| {
            self.unsaved.set(unsaved);
            self.tell_unsaved.set(unsaved)
        })
    }
    /// The work of a save, with what there is to save now.
    fn writing(self) -> impl FnOnce() -> Option<bool> + Send + 'static {
        let (paths, unread) = self.kept.with(|k| (k.paths.clone(), k.unread.clone()));
        let settings = self.settings.get_untracked();
        let reading = self.reading.with_untracked(|r| r.clone());
        let favorites = self.favorites.with_untracked(|f| f.clone());
        let (turn, saving) = self.kept.with(|k| {
            k.saves += 1;
            (k.saves, k.saving.clone())
        });
        // One at a time: a save under way ends before the last one is made.
        move || {
            let mut done = None;
            saving.take(turn, || {
                let free = |path: &PathBuf| !unread.contains(path);
                let all = [
                    Some(paths.favorites()).filter(free).is_none_or(|p| store::save(&p, &favorites)),
                    Some(paths.settings()).filter(free).is_none_or(|p| store::save(&p, &settings)),
                    Some(paths.reading()).filter(free).is_none_or(|p| store::save(&p, &reading)),
                ];
                done = Some(!all.contains(&false))
            });
            done
        }
    }
    pub fn set(self, change: impl FnOnce(&mut Settings)) {
        self.settings.update(change);
        self.save()
    }
    pub fn change_keys(self, change: impl FnOnce(&mut Changes)) {
        self.set(|s| change(&mut s.keys))
    }
    /// The keys of a command, as a tip names them.
    pub fn key_names(self, action: Action) -> SharedString {
        let keys = self.keys.with(|k| keys::of(k, action));
        keys.into_iter().map(keys::label).collect::<Vec<_>>().join(" / ").into()
    }
    /// The first of them, as a menu names it.
    pub fn key_name(self, action: Action) -> SharedString {
        let keys = self.keys.with(|k| keys::of(k, action));
        keys.first().map(|k| keys::label(*k).into()).unwrap_or_default()
    }
    pub fn record(self, path: &Path) -> Record {
        self.reading.with_untracked(|r| r.get(path).cloned()).unwrap_or_else(|| Record {
            rtl: self.settings.with_untracked(|s| s.rtl),
            ..Default::default()
        })
    }
    pub fn set_record(self, path: &Path, record: Record) {
        if self.reading.with_untracked(|r| r.get(path) != Some(&record)) {
            self.reading.update(|r| {
                r.insert(path.into(), record);
            });
            self.save()
        }
    }
    // The shelf.

    /// Whether the settings are there but could not be read.
    fn no_settings(self) -> bool {
        self.kept.with(|k| k.unread.contains(&k.paths.settings()))
    }
    /// What was lost to broken files, in words, and where these are kept.
    pub fn broken(self) -> Vec<(&'static str, PathBuf)> {
        self.kept.with(|k| {
            let name = |file: &PathBuf| match file {
                f if *f == k.paths.settings() => "登録したフォルダと設定",
                f if *f == k.paths.favorites() => "お気に入り",
                _ => "本ごとの読み方と、最後に読んだ日時",
            };
            k.broken.iter().map(|(file, aside)| (name(file), aside.clone())).collect()
        })
    }
    /// Reads the folders again as it is asked for, unless that is under way: a
    /// key pressed over and over would pile the scans up on a slow drive.
    pub fn refresh(self) {
        if !self.scanning.get_untracked() {
            self.rescan()
        }
    }
    /// The same whatever is under way, as something has changed: only the
    /// latest scan counts.
    pub fn rescan(self) {
        let no_settings = self.no_settings();
        let folders = self.settings.with_untracked(|s| s.folders.clone());
        let old = self.items.with_untracked(|i| i.to_vec());
        let (number, send) =
            self.kept.with(|k| (k.scan.fetch_add(1, Ordering::Relaxed) + 1, k.scans.clone()));
        self.scanning.set(true);
        std::thread::spawn(move || {
            let mut seen = HashSet::new();
            let (mut items, mut missing) = (vec![], vec![]);
            for folder in &folders {
                // What a drive that is not connected had stays on the shelf.
                // So does what was in a folder that could not be read.
                let found = library::scan(folder).unwrap_or_else(|| {
                    missing.push(folder.clone());
                    library::Found { items: vec![], unread: vec![folder.clone()] }
                });
                let kept = old.iter().filter(|i| found.unread.iter().any(|u| within(&i.path, u)));
                items.extend(
                    found.items.into_iter().chain(kept.cloned()).filter(|i| once(&mut seen, i)),
                );
            }
            // The folders of these are not known now: they stay as they were.
            if no_settings {
                items.extend(old.into_iter().filter(|i| once(&mut seen, i)))
            }
            // The shelves need not sort them anew each time.
            items.sort_by(library::by_name);
            let _ = send.try_send(Scan { number, items, missing });
        });
    }
    /// Remembers what the latest scan found, and removes the thumbnails of
    /// what is no longer there.
    fn keep(self, number: u64, items: Vec<Item>) {
        // Without the registered folders this is not all there is.
        if self.no_settings() {
            return;
        }
        let (paths, latest, keeping, taken) = self
            .kept
            .with(|k| (k.paths.clone(), k.scan.clone(), k.keeping.clone(), k.taken.clone()));
        // The folders lost with broken settings are registered again one by
        // one: the thumbnails of all are still good.
        let lost = self.kept.with(|k| k.broken.iter().any(|(file, _)| *file == k.paths.settings()));
        let work = move || {
            store::save(&paths.shelf(), &items);
            if lost {
                return;
            }
            let used: HashSet<_> = items.iter().map(|i| thumbs::file(&paths.thumbs(), i)).collect();
            for entry in std::fs::read_dir(paths.thumbs()).into_iter().flatten().flatten() {
                // Another scan may find books that these are not all of.
                if latest.load(Ordering::Relaxed) != number {
                    break;
                }
                let file = entry.path();
                if file.extension().is_none_or(|e| e != "jpg") || used.contains(&file) {
                    continue;
                }
                // Held until it is gone: none is copied there meanwhile.
                let taken = taken.lock().unwrap_or_else(|e| e.into_inner());
                if !taken.contains(&file) {
                    let _ = std::fs::remove_file(file);
                }
            }
        };
        std::thread::spawn(move || keeping.take(number, work));
    }
    pub fn add_folders(self, folders: Vec<PathBuf>) {
        // One registered already is shown.
        let known = self.settings.with_untracked(|s| {
            folders.iter().rev().find_map(|f| s.folders.iter().find(|g| same(f, g)).cloned())
        });
        let new: Vec<_> = self.settings.with_untracked(|s| {
            folders.into_iter().filter(|f| !s.folders.iter().any(|g| same(f, g))).collect()
        });
        if let Some(last) = new.last().cloned() {
            self.set(|s| s.folders.extend(new));
            self.here().place.set(Place::Folder(last));
            self.active.set(None);
            self.rescan()
        } else if let Some(known) = known {
            self.here().place.set(Place::Folder(known));
            self.active.set(None)
        }
    }
    pub fn remove_folder(self, folder: &Path) {
        for shelf in self.every_shelf() {
            if shelf.place.with_untracked(|p| matches!(p, Place::Folder(f) if f == folder)) {
                shelf.place.set(Place::All)
            }
        }
        self.set(|s| s.folders.retain(|f| f != folder));
        self.rescan()
    }
    pub fn ask_folders(self) {
        let answer = file_dialog().title("漫画のフォルダを登録").button_label("登録").open_folders();
        spawn(async move {
            if let Ok(folders) = answer.await {
                self.add_folders(folders)
            }
        });
    }
    /// Whether a place holds a book (reading subscribes).
    pub fn is_in(self, item: &Item, place: &Place) -> bool {
        match place {
            Place::All => true,
            Place::Favorites => self.is_favorite(&item.path),
            Place::Folder(folder) => within(&item.path, folder),
        }
    }
    pub fn cover_file(self, item: &Item) -> PathBuf {
        self.kept.with(|k| thumbs::file(&k.paths.thumbs(), item))
    }
    fn request(self, item: &Item) -> thumbs::Request {
        thumbs::Request { book: item.path.clone(), file: self.cover_file(item) }
    }
    /// The books in view: their thumbnails come first.
    pub fn in_view(self, items: &[Item]) {
        let wanted: Vec<_> = items.iter().map(|i| self.request(i)).collect();
        let wanted = self.covers.with_untracked(|c| {
            wanted.into_iter().filter(|r| !c.contains_key(&r.file)).collect()
        });
        self.kept.with(|k| k.thumbs.show(wanted))
    }

    // Favorites.

    pub fn is_favorite(self, path: &Path) -> bool {
        self.favorites.with(|f| f.contains(path))
    }
    pub fn mark<'a>(self, books: impl IntoIterator<Item = &'a Path>, favorite: bool) {
        self.favorites.update(|f| {
            for path in books {
                if favorite {
                    f.insert(path.into());
                } else {
                    f.remove(path);
                }
            }
        });
        self.save()
    }
    pub fn flip_favorite(self, path: &Path) {
        self.mark([path], !untracked(|| self.is_favorite(path)))
    }
    /// A book of the shelf by its path as it was opened (reading
    /// subscribes): `None` for one outside the registered folders.
    pub fn on_shelf(self, path: &Path) -> Option<PathBuf> {
        self.items.with(|items| {
            let mut paths = items.iter().map(|i| &i.path);
            paths.clone().find(|p| *p == path).or_else(|| paths.find(|p| same(p, path))).cloned()
        })
    }

    /// Whether a book listed before can be there still (reading subscribes).
    /// Of one outside the registered folders nothing is known.
    pub fn may_be_there(self, path: &Path) -> bool {
        self.items.with(|items| items.iter().any(|i| i.path == path))
            || !self.settings.with(|s| s.folders.iter().any(|f| within(path, f)))
    }

    // Deleting.

    /// Asks, and moves the books' files to the Recycle Bin. `from` is the
    /// shelf they were chosen on, if they were.
    pub fn delete(self, books: Vec<Item>, from: Option<u64>) {
        if books.is_empty() || self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.kept.with(|k| {
            let _ = k.deletes.try_send((books, from));
        })
    }
    /// The same for an open one, by its path.
    pub fn delete_at(self, path: &Path) {
        self.delete(vec![self.book_at(path)], None)
    }
    /// A book of the shelf by its path as it was opened, with all that is known
    /// of it: taken back, it is on the shelf again as it was.
    fn shelved(self, path: &Path) -> Option<Item> {
        untracked(|| {
            let path = self.on_shelf(path)?;
            self.items.with(|items| items.iter().find(|i| i.path == path).cloned())
        })
    }
    /// The same, or of one that is not there its name alone.
    fn book_at(self, path: &Path) -> Item {
        self.shelved(path).unwrap_or_else(|| Item {
            path: path.into(),
            name: library::name(path),
            modified: 0,
            size: 0,
            cover: 0,
        })
    }
    async fn ask_and_delete(self, books: Vec<Item>, from: Option<u64>) {
        let registered = self.settings.with_untracked(|s| s.folders.clone());
        let paths: Vec<_> = books.iter().map(|b| b.path.clone()).collect();
        let no_settings = self.no_settings();
        let look = move || {
            let plan = |p: &PathBuf| {
                // Any of them may be registered then: their folders stay.
                let own = no_settings.then(|| p.clone());
                trash::plan(p, &registered.iter().cloned().chain(own).collect::<Vec<_>>())
            };
            paths.iter().map(plan).collect::<Vec<_>>()
        };
        let Ok(plans) = blocking(look).await else { return };
        // A folder whose pictures are gone, or that never had any.
        let (books, plans): (Vec<_>, Vec<_>) =
            books.into_iter().zip(plans).filter(|(_, p)| !p.files.is_empty()).unzip();
        if books.is_empty() {
            self.rescan();
            let _ = nsh_base::alert_dialog()
                .title("削除できる画像がありません")
                .description("フォルダに画像がないか、フォルダを読み取れません。ファイルは何も移していません。")
                .cancel("ok", "閉じる")
                .close_on_escape(true)
                .show()
                .await;
            return;
        }
        let title = match &books[..] {
            // One picture opened by itself is its whole folder too.
            [one] if let Some(n) = plans[0].pictures() => {
                format!("「{}」の画像{n}枚を削除しますか？", one.name)
            }
            [one] => format!("「{}」を削除しますか？", one.name),
            many => format!("{}冊を削除しますか？", many.len()),
        };
        let answer = nsh_base::alert_dialog()
            .title(title)
            .description(about(&books, &plans))
            .cancel("cancel", "キャンセル")
            .destructive("delete", "ごみ箱へ移す")
            .close_on_escape(true)
            .show();
        if !answer.await.is_ok_and(|a| a.action.as_deref() == Some("delete")) {
            return;
        }
        // An open book has its file open. Each tab with its place, and at the
        // page it shows.
        let open: Vec<(usize, Tab)> = self.tabs.with_untracked(|t| {
            let of = |t: &Tab| books.iter().any(|b| same(&b.path, &t.path));
            t.iter().cloned().enumerate().filter(|(_, t)| of(t)).collect()
        });
        let open: Vec<_> = open.into_iter().map(|(place, tab)| (place, self.at_page(tab))).collect();
        let active = self.active.get_untracked();
        batch(|| {
            self.notice.set(None);
            self.deleting.set(books.len());
            open.iter().for_each(|(_, t)| self.take_away(t.id))
        });
        let is = self.active.get_untracked();
        let done = blocking(move || trash::recycle(plans)).await;
        let done = done.unwrap_or_else(|_| vec![Err(Failure::Other); books.len()]);
        let entries = books.iter().zip(&done).map(|(b, d)| Entry {
            at: now(),
            act: Act::Delete,
            from: b.path.clone(),
            to: None,
            why: d.as_ref().err().map(|f| f.why().into()),
        });
        self.log(entries.collect()).await;
        let gone: HashSet<_> =
            books.iter().zip(&done).filter(|(_, d)| d.is_ok()).map(|(b, _)| b.path.clone()).collect();
        let failed: Vec<_> =
            books.iter().zip(&done).filter_map(|(b, d)| Some((b, *d.as_ref().err()?))).collect();
        let deleted: Vec<_> = books
            .iter()
            .zip(&done)
            .filter_map(|(b, d)| {
                let on_shelf = self.items.with_untracked(|i| i.iter().any(|i| i.path == b.path));
                Some(Gone { book: b.clone(), bin: d.as_ref().ok()?.clone(), on_shelf })
            })
            .collect();
        let mut closed = vec![];
        batch(|| {
            self.items.update(|i| {
                *i = Rc::new(i.iter().filter(|i| !gone.contains(&i.path)).cloned().collect())
            });
            for shelf in self.every_shelf() {
                shelf.forget(&gone, failed.is_empty() && from == Some(shelf.id))
            }
            gone.iter().for_each(|path| self.forget_closed(path));
            // Opened again while it was on its way.
            for tab in self.tabs.get_untracked() {
                if gone.iter().any(|path| same(path, &tab.path)) {
                    self.take_away(tab.id)
                }
            }
            // What is still there opens again, where it was among the others.
            let again = self.tabs.get_untracked();
            let mut less = 0;
            for (place, tab) in open {
                if !failed.iter().any(|(b, _)| same(&b.path, &tab.path)) {
                    less += 1;
                    closed.push((place, tab));
                    continue;
                }
                let shown = active == Some(tab.id);
                // Unless it was opened again meanwhile.
                if again.iter().any(|t| same(&t.path, &tab.path)) {
                    less += 1;
                    continue;
                }
                self.put_back(tab, place - less, shown)
            }
        });
        self.rescan();
        // The window stays to tell of what did not go.
        if !failed.is_empty() {
            self.closing.set(false)
        }
        self.deleting.set(0);
        if !failed.is_empty() {
            let names = listed(failed.iter().map(|(b, _)| b.name.as_str()), NAMED);
            let why: Vec<_> = [Failure::Torn, Failure::NoBin, Failure::Away, Failure::Changed, Failure::Other]
                .into_iter()
                .filter(|kind| failed.iter().any(|(_, f)| f == kind))
                .map(Failure::why)
                .collect();
            let why = why.join("\n");
            let _ = nsh_base::alert_dialog()
                .title(format!("{}冊を削除できませんでした", failed.len()))
                .description(format!("{names}\n\n{why}"))
                .cancel("ok", "閉じる")
                .close_on_escape(true)
                .show()
                .await;
        }
        let text = match &deleted[..] {
            _ if self.closing.get_untracked() => return,
            [] => return,
            [one] => format!("「{}」をごみ箱へ移しました", one.book.name),
            many => format!("{}冊をごみ箱へ移しました", many.len()),
        };
        let back = if deleted.iter().any(|d| d.bin.can_restore()) {
            Back::Restore(Rc::new(Deletion { books: deleted, open: closed, was: active, is }))
        } else {
            Back::Nothing
        };
        self.notice.set(Some(Notice { id: self.next_id(), text, back }))
    }
    /// Takes the books of the last deletion out of the Recycle Bin, with
    /// their tabs. What is remembered of them was never forgotten.
    async fn restore(self, Deletion { books, open, was, is }: &Deletion) {
        batch(|| {
            self.restoring.set(true);
            self.deleting.set(books.len())
        });
        let bins: Vec<_> = books.iter().map(|b| b.bin.clone()).collect();
        let done = blocking(move || trash::restore(&bins)).await;
        let done = done.unwrap_or_else(|_| vec![Err(InBin::Other); books.len()]);
        let entries = books.iter().zip(&done).map(|(b, d)| Entry {
            at: now(),
            act: Act::Restore,
            from: b.book.path.clone(),
            to: None,
            why: d.err().map(|f| f.why().into()),
        });
        self.log(entries.collect()).await;
        let back: Vec<_> = books.iter().zip(&done).filter(|(_, d)| d.is_ok()).map(|(b, _)| b).collect();
        let failed: Vec<_> =
            books.iter().zip(&done).filter_map(|(b, d)| Some((&b.book, d.err()?))).collect();
        // A scan under way may not have seen them.
        self.rescan();
        batch(|| {
            // Their thumbnails may have been removed: they are looked for again.
            let covers: Vec<_> = back.iter().map(|b| self.cover_file(&b.book)).collect();
            self.covers.update(|c| covers.iter().for_each(|f| { c.remove(f); }));
            self.items.update(|items| {
                let new = back.iter().filter(|b| b.on_shelf).map(|b| &b.book);
                let new: Vec<_> = new.filter(|b| !items.iter().any(|i| i.path == b.path)).collect();
                *items = Rc::new(items.iter().chain(new).cloned().collect())
            });
            // Shown again if nothing else was chosen since.
            let stayed = self.active.get_untracked() == *is;
            let again = self.tabs.get_untracked();
            let mut less = 0;
            for (place, tab) in open {
                let is_back = back.iter().any(|b| same(&b.book.path, &tab.path));
                // It may have been opened again before this one was.
                if !is_back || again.iter().any(|t| same(&t.path, &tab.path)) {
                    less += 1;
                    continue;
                }
                self.put_back(tab.clone(), place - less, stayed && *was == Some(tab.id))
            }
        });
        // As in deleting.
        if !failed.is_empty() {
            self.closing.set(false)
        }
        batch(|| {
            self.deleting.set(0);
            self.restoring.set(false)
        });
        if !failed.is_empty() {
            let about: Vec<_> = [InBin::Torn, InBin::Gone, InBin::Taken, InBin::Away, InBin::Other]
                .into_iter()
                .filter_map(|kind| {
                    let names = failed.iter().filter(|(_, f)| *f == kind).map(|(b, _)| b.name.as_str());
                    let names: Vec<_> = names.collect();
                    let some = !names.is_empty();
                    some.then(|| format!("{}\n{}", kind.why(), listed(names.into_iter(), NAMED)))
                })
                .collect();
            let _ = nsh_base::alert_dialog()
                .title(format!("{}冊をごみ箱から戻せませんでした", failed.len()))
                .description(about.join("\n\n"))
                .cancel("ok", "閉じる")
                .close_on_escape(true)
                .show()
                .await;
        }
        let text = match &back[..] {
            [] => return,
            [one] => format!("「{}」を元の場所へ戻しました", one.book.name),
            many => format!("{}冊を元の場所へ戻しました", many.len()),
        };
        self.notice.set(Some(Notice { id: self.next_id(), text, back: Back::Nothing }))
    }

    // Moving.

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
        let books = books.iter().map(|b| Trip { book: b.clone(), to: folder.into(), name: None, was: None });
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
        let look = move || prepare_name(&book, OsStr::new(&name), &registered, None, no_settings).map(drop);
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
    /// Takes the books of the last move or deletion back to where they were.
    pub fn undo(self) {
        let Some(notice) = self.notice.get_untracked() else { return };
        match notice.back {
            Back::Nothing => {}
            Back::Move(books) => self.send_off(Move { books: books.to_vec(), from: None, undo: true }),
            Back::Restore(gone) => {
                if self.busy.get_untracked() {
                    return;
                }
                batch(|| {
                    self.busy.set(true);
                    self.notice.set(None)
                });
                self.kept.with(|k| {
                    let _ = k.restores.try_send(gone);
                })
            }
        }
    }
    fn send_off(self, work: Move) {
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
    /// Lets the deletion under way, or the way back of one, end, as the app is to: whether it still is
    /// then, as nothing is left to tell.
    pub async fn delete_to_close(self) -> bool {
        self.closing.set(true);
        while self.deleting.get_untracked() > 0 {
            timer(Duration::from_millis(20)).await
        }
        self.closing.get_untracked()
    }
    async fn carry(self, Move { books, from, undo }: Move) {
        let job = self.kept.with(|k| k.job.clone());
        let registered = self.settings.with_untracked(|s| s.folders.clone());
        let renames = books.iter().any(|t| t.name.is_some());
        // Those there already have nowhere to go.
        let (there, books): (Vec<_>, Vec<_>) = books.into_iter().partition(|t| {
            t.name.is_none() && t.book.path.parent().is_some_and(|p| same(p, &t.to))
        });
        let why = if renames { moving::Failure::why_named } else { moving::Failure::why };
        let many = books.len();
        let show = |at: usize, name: &str, done: f32| {
            let next = Progress { at, many, name: name.into(), done, undo, renames, stopping: job.stopped() };
            self.moving.set(Some(next))
        };
        show(1, books.first().map_or("", |t| t.book.name.as_str()), 0.);
        let all: Vec<_> = books.iter().map(|t| (t.book.path.clone(), t.to.clone())).collect();
        let weigh = move || if renames { 0 } else { moving::weigh(&all) };
        let weight = blocking(weigh).await.unwrap_or(0);
        let mut gone: HashSet<PathBuf> = there.into_iter().map(|t| t.book.path).collect();
        let no_settings = self.no_settings();
        let (mut back, mut failed) = (vec![], vec![]);
        for (i, Trip { book, to, name, was }) in books.iter().enumerate() {
            let done = || match weight {
                0 => i as f32 / many as f32 * 100.,
                all => (job.bytes() as f32 / all as f32 * 100.).min(100.),
            };
            show(i + 1, &book.name, done());
            let look = {
                let (path, to, job) = (book.path.clone(), to.clone(), job.clone());
                let (registered, was, name) = (registered.clone(), was.clone(), name.clone());
                blocking(move || {
                    if let Some(name) = name {
                        return prepare_name(&path, &name, &registered, was.as_ref(), no_settings);
                    }
                    // It may be a registered one.
                    if no_settings && path.is_dir() {
                        return Err(moving::Failure::Unknown);
                    }
                    moving::prepare_known(&path, &to, &registered, was.as_ref(), &job)
                })
            };
            let looked = async { look.await.unwrap_or(Err(moving::Failure::Other)) };
            let ready = {
                let mut looked = std::pin::pin!(looked);
                loop {
                    let tick = std::pin::pin!(timer(Duration::from_millis(100)));
                    match either(looked.as_mut(), tick).await {
                        Some(ready) => break ready,
                        None => show(i + 1, &book.name, done()),
                    }
                }
            };
            let went = match ready {
                Err(e) => Err(e),
                Ok(ready) => {
                    // What is open has its file open.
                    self.let_go(&book.path);
                    let (dir, old) = (self.kept.with(|k| k.paths.thumbs()), book.clone());
                    let (job, registered) = (job.clone(), registered.clone());
                    let taken = self.kept.with(|k| k.taken.clone());
                    let went = blocking(move || {
                        let places = ready.places();
                        let path = ready.finish(&job)?;
                        // Nothing else that is there by now goes back with it.
                        let left = trash::plan(&path, &registered).of(&places);
                        let new = Item { name: library::name(&path), path, ..old.clone() };
                        // Its cover is still good, under another name.
                        let (was, is) = (thumbs::file(&dir, &old), thumbs::file(&dir, &new));
                        // Which is the same but for the capitals.
                        let cover = if was == is {
                            is.exists()
                        } else {
                            taken.lock().unwrap_or_else(|e| e.into_inner()).insert(is.clone());
                            std::fs::copy(was, is).is_ok()
                        };
                        Ok((new, cover, left))
                    });
                    went.await.unwrap_or(Err(moving::Failure::Other))
                }
            };
            let entry = Entry {
                at: now(),
                act: match (renames, undo) {
                    (false, false) => Act::Move,
                    (false, true) => Act::Undo,
                    (true, false) => Act::Rename,
                    (true, true) => Act::Unname,
                },
                from: book.path.clone(),
                to: Some(to.join(name.as_deref().or(book.path.file_name()).unwrap_or_default())),
                why: went.as_ref().err().map(|f| why(*f).into()),
            };
            self.log(vec![entry]).await;
            match went {
                Ok((new, cover, left)) => {
                    self.follow(book, &new, cover, from);
                    let here = self.here();
                    if renames
                        && self.active.get_untracked().is_none()
                        && here.focused.with_untracked(|f| f.as_ref().is_some_and(|f| f.path == new.path))
                    {
                        // Its name may have taken it far from where it was.
                        here.to_covers.update(|n| *n += 1)
                    }
                    gone.insert(book.path.clone());
                    if let Some(was) = book.path.parent() {
                        let name = name.as_ref().and(book.path.file_name()).map(Into::into);
                        back.push(Trip { book: new, to: was.to_owned(), name, was: Some(left) })
                    }
                }
                Err(e) => {
                    // What was let go is read again where it is.
                    self.take_up(&book.path, &book.path);
                    failed.push((book, e))
                }
            }
        }
        let stopped = failed.iter().filter(|(_, e)| *e == moving::Failure::Stopped).count();
        if let Some(shelf) = self.every_shelf().into_iter().find(|s| Some(s.id) == from) {
            shelf.forget(&gone, failed.is_empty())
        }
        failed.retain(|(_, e)| *e != moving::Failure::Stopped);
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
            let (title, mut about) = (
                if renames {
                    let what = if undo { "元に戻せませんでした" } else { "変更できませんでした" };
                    format!("「{}」の名前を{what}", failed[0].0.name)
                } else if undo {
                    format!("{}冊を元の場所へ戻せませんでした", failed.len())
                } else {
                    format!("{}冊を移動できませんでした", failed.len())
                },
                vec![],
            );
            let mut kinds: Vec<moving::Failure> = vec![];
            for (_, e) in &failed {
                if !kinds.contains(e) {
                    kinds.push(*e)
                }
            }
            for kind in kinds {
                let names: Vec<_> =
                    failed.iter().filter(|(_, e)| *e == kind).map(|(b, _)| b.name.as_str()).collect();
                about.push(if renames {
                    why(kind).to_owned()
                } else {
                    format!("{}\n{}", why(kind), listed(names.into_iter(), NAMED))
                })
            }
            let _ = nsh_base::alert_dialog()
                .title(title)
                .description(about.join("\n\n"))
                .cancel("ok", "閉じる")
                .close_on_escape(true)
                .show()
                .await;
        }
        let text = match (&back[..], undo) {
            ([], _) if stopped > 0 => "移動を中止しました".to_owned(),
            ([], _) => return,
            ([Trip { book: one, name: Some(was), .. }], undo) => {
                let was = library::name(&one.path.with_file_name(was));
                let what = if undo { "戻しました" } else { "変更しました" };
                format!("「{was}」の名前を「{}」に{what}", one.name)
            }
            ([Trip { book: one, .. }], true) => format!("「{}」を元の場所へ戻しました", one.name),
            (some, true) => format!("{}冊を元の場所へ戻しました", some.len()),
            ([Trip { book: one, .. }], false) => format!("「{}」を「{}」へ移動しました", one.name, place_of(one)),
            (some, false) => format!("{}冊を「{}」へ移動しました", some.len(), place_of(&some[0].book)),
        };
        let text = if stopped > 0 && !back.is_empty() { format!("中止しました。{text}") } else { text };
        let back = if undo || back.is_empty() { Back::Nothing } else { Back::Move(Rc::new(back)) };
        self.notice.set(Some(Notice { id: self.next_id(), text, back }))
    }
    /// All that is known of a book goes with it to its new place.
    fn follow(self, old: &Item, new: &Item, cover: bool, from: Option<u64>) {
        batch(|| {
            // What was known of another that once was there does not hold.
            self.favorites.update(|f| {
                if f.remove(&old.path) { f.insert(new.path.clone()) } else { f.remove(&new.path) };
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
                    if let Closed::Book { tab, .. } = c
                    {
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

    // What was done to the files.

    /// Adds them to the history, after those that could not be before.
    async fn log(self, entries: Vec<Entry>) {
        let (path, log) = self.kept.with(|k| (k.paths.history(), k.log.clone()));
        log.push(entries);
        if log.is_empty() {
            return;
        }
        let _ = blocking(move || log.write(&path)).await;
        self.note_unsaved();
        self.logged.update(|n| *n += 1)
    }
    /// Clears the history, with what is still to go into it. Says whether it
    /// did: another program may hold the file.
    pub async fn clear_log(self) -> bool {
        let (path, log) = self.kept.with(|k| (k.paths.history(), k.log.clone()));
        let done = match blocking(move || log.clear(&path)).await {
            Ok(Ok(())) => true,
            other => {
                log::warn!("history: {other:?}");
                false
            }
        };
        self.note_unsaved();
        self.logged.update(|n| *n += 1);
        done
    }
    pub fn history_file(self) -> PathBuf {
        self.kept.with(|k| k.paths.history())
    }
    /// A dialog of the app's own has the keyboard: no shortcut runs.
    pub fn in_dialog(self) -> bool {
        self.keys_open.get() || self.history_open.get() || self.picking.with(|p| p.is_some())
            || self.naming.with(|n| n.is_some())
    }

    /// Opens a book in the app Windows has for its kind of file; a folder
    /// of pictures in Explorer.
    pub fn open_outside(self, path: PathBuf) {
        self.kept.with(|k| {
            let _ = k.outside.try_send(Outside::Open(path));
        })
    }
    /// Shows a book or a folder in Explorer.
    pub fn reveal(self, path: PathBuf) {
        self.kept.with(|k| {
            let _ = k.outside.try_send(Outside::Reveal(path));
        })
    }

    // Tabs.

    fn next_id(self) -> u64 {
        self.kept.with(|k| {
            k.next += 1;
            k.next - 1
        })
    }
    /// The shelf shown, or the one a closed book comes back to.
    pub fn here(self) -> Shelf {
        let id = self.shelf.get_untracked();
        self.shelves.with_untracked(|s| *s.iter().find(|s| s.id == id).unwrap_or(&s[0]))
    }
    /// The shelves there are, and the closed ones that can come back.
    fn every_shelf(self) -> Vec<Shelf> {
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
    fn forget_closed(self, path: &Path) {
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
                Closed::Book { tab, place } => {
                    self.put_back(tab, place, true)
                }
                Closed::Shelf { shelf, place } => {
                    self.shelves.update(|s| s.insert(place.min(s.len()), *shelf));
                    self.show_shelf(shelf.id)
                }
            }
        })
    }

    /// Opens a tab taken away before again, in its place.
    fn put_back(self, tab: Tab, place: usize, show: bool) {
        let id = self.next_id();
        self.tabs.update(|t| t.insert(place.min(t.len()), Tab { id, ..tab }));
        if show {
            self.active.set(Some(id))
        }
    }
    /// The tab, to open again at the page it shows. One not read yet keeps
    /// where it was to start.
    fn at_page(self, tab: Tab) -> Tab {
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
        let last = self.kept.with(|k| {
            k.seen.iter().rev().find_map(|id| found.iter().position(|t| t.id == *id))
        });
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
                        t.iter_mut().filter(|t| t.id == tab.id).for_each(|t| t.at = Some(at.clone()))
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
        let at = left.iter().find(|(p, _)| !from_end && same(p, path)).map(|(_, page)| page.clone());
        let (path, name) = (path.into(), library::name(path));
        self.renew(Tab { path, name, at, from_end, left, look: None, ..tab }, false)
    }
    /// Reads the book of a tab again as it is given now: for a picture that
    /// came into its folder, or from another place.
    fn renew(self, tab: Tab, behind: bool) {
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
        spawn(async move {
            self.open_given(answer.await.unwrap_or_default(), false, true).await
        });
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
    fn take_away(self, id: u64) {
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
    fn reader_of(self, id: u64) -> Option<Reader> {
        self.kept.with(|k| k.readers.get(&id).copied())
    }
    /// The reader shown.
    pub fn reader(self) -> Option<Reader> {
        self.reader_of(self.active.get_untracked()?)
    }
}

/// Shows `path` in Explorer; if it is gone, the folder nearest to where it was.
async fn show_place(path: PathBuf) -> Result<(), String> {
    let look = {
        let path = path.clone();
        move || path.ancestors().find(|p| p.exists()).map(Path::to_owned)
    };
    match blocking(look).await.ok().flatten() {
        Some(there) if there == path => reveal_path(path).await,
        Some(near) => open_path(near).await,
        None => Err("nothing is there".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_folder_holds_its_books_whatever_their_case() {
        let within = |a: &str, b: &str| within(Path::new(a), Path::new(b));
        assert!(within(r"D:\Manga\甲\1.zip", r"d:\manga") && within(r"D:\Manga", r"D:\MANGA\"));
        assert!(!within(r"D:\Manga2\1.zip", r"D:\Manga") && !within(r"D:\", r"D:\Manga"));
    }
    #[test]
    fn a_drag_says_what_its_drop_does() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, book, other) =
            (dir.path().join("漫画"), dir.path().join("本.zip"), dir.path().join("メモ.txt"));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&book, "").unwrap();
        std::fs::write(&other, "").unwrap();
        let on_shelf = |paths: &[&PathBuf]| invitation(paths.iter().map(|p| (*p).clone()).collect(), true);
        assert_eq!(on_shelf(&[&folder]), "ドロップしてフォルダを登録");
        assert_eq!(on_shelf(&[&book, &other]), "ドロップして開く");
        assert_eq!(on_shelf(&[&book, &folder]), "ドロップしてフォルダを登録し、ファイルを開く");
        assert_eq!(on_shelf(&[&other]), "対応していないファイルです");
        // On a book it opens, as everything does there.
        assert_eq!(invitation(vec![folder], false), "ドロップして開く");
    }
}
