//! What the window shows and what is remembered, shared by its screens.
use crate::data::library::{self, Item};
use crate::data::loader::Loader;
use crate::data::store::{self, Favorites, Paths, Record, Reading, Settings, Trouble, Turns};
use crate::data::thumbs::{self, Thumbs};
use crate::data::trash::{self, Failure, Plan};
use crate::data::archive;
use crate::keys::{self, Action, Changes};
use crate::reader::Reader;
use crate::tab::Shelf;
use nsh_core::desktop::WindowMode;
use nsh_core::element::Stored;
use nsh_core::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    /// The picture to start at (one opened by itself, in its folder).
    pub at: Option<String>,
}
/// A tab that was closed, and its place among those of its kind.
#[derive(Clone)]
enum Closed {
    /// `at` is the picture it showed.
    Book { tab: Tab, place: usize },
    Shelf { shelf: Shelf, place: usize },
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
    next: u64,
    /// The number of the latest scan.
    scan: Arc<AtomicU64>,
    /// Keeping what a scan found.
    keeping: Turns,
    saves: u64,
    saving: Turns,
    save: async_channel::Sender<()>,
    scans: async_channel::Sender<Scan>,
    /// The books, and the shelf they were chosen on.
    deletes: async_channel::Sender<(Vec<Item>, Option<u64>)>,
    /// Books to open in another app.
    outside: async_channel::Sender<PathBuf>,
    /// Where a run without a data directory (a test) keeps its files.
    _temp: Option<tempfile::TempDir>,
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
    pub tabs: Signal<Vec<Tab>>,
    /// The open book shown, or none: a shelf is.
    pub active: Signal<Option<u64>>,
    /// The shelf tabs, never none.
    pub shelves: Signal<Vec<Shelf>>,
    /// The shelf shown, or the one that was before a book.
    pub shelf: Signal<u64>,
    /// The tabs closed in this run, the latest last. None of its books is open.
    closed: Signal<Vec<Closed>>,
    /// The books being deleted are asked about, or on their way.
    deleting: Signal<bool>,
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
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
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

impl State {
    /// Made once, in the app's root, which its tasks live as long as.
    pub fn new() -> Self {
        let (paths, temp) = dirs();
        let spools = paths.spools();
        std::thread::spawn(move || archive::clear_spools(&spools));
        let (covers_in, covers_out) = async_channel::unbounded();
        let (save, saves) = async_channel::unbounded();
        let (scans, scanned) = async_channel::unbounded::<Scan>();
        let (outside, to_open) = async_channel::unbounded::<PathBuf>();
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
            active: signal(None),
            shelves: signal(vec![]),
            shelf: signal(0),
            closed: signal_with(vec![], SignalEquals::Never),
            deleting: signal(false),
            window_full: signal_with(None, SignalEquals::Never),
            before_full: signal(WindowMode::Normal),
            peek: signal(None),
            at_bars: signal(None),
            unread: !unread.is_empty(),
            kept: stored(Kept {
                paths,
                unread,
                broken,
                loader: Loader::new(),
                thumbs: Thumbs::new(covers_in),
                readers: HashMap::new(),
                next: 1,
                scan: Arc::default(),
                keeping: Turns::default(),
                saves: 0,
                saving: Turns::default(),
                save,
                scans,
                deletes,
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
                s.save_now(false);
            }
        });
        spawn(async move {
            while let Ok(scan) = scanned.recv().await {
                if s.kept.with(|k| k.scan.load(Ordering::Relaxed)) != scan.number {
                    continue;
                }
                s.keep(scan.number, scan.items.clone());
                batch(|| {
                    s.scanning.set(false);
                    s.missing.set(scan.missing);
                    s.items.set(Rc::new(scan.items));
                });
            }
        });
        // Here rather than where it was asked for: the button that asks goes
        // away before the work is done, and its tasks with it.
        spawn(async move {
            while let Ok((books, from)) = to_delete.recv().await {
                s.ask_and_delete(books, from).await;
                s.deleting.set(false)
            }
        });
        // Here for the same reason: a menu's tasks end as it closes.
        spawn(async move {
            while let Ok(path) = to_open.recv().await {
                let Err(e) = open_path(path.clone()).await else { continue };
                log::warn!("{}: {e}", path.display());
                let _ = nsh_base::alert_dialog()
                    .title(format!("「{}」を標準のアプリで開けませんでした", library::name(&path)))
                    .description("この種類のファイルを開くアプリが決まっていないか、ファイルが移動された可能性があります。")
                    .cancel("ok", "閉じる")
                    .close_on_escape(true)
                    .show()
                    .await;
            }
        });
        // Thumbnails of everything, behind those in view.
        effect(move || {
            let items = s.items.get();
            untracked(|| {
                let rest = items.iter().map(|i| s.request(i)).collect();
                s.kept.with(|k| k.thumbs.fill(rest))
            })
        });
        s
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
    fn save(self) {
        self.kept.with(|k| {
            let _ = k.save.try_send(());
        })
    }
    /// Saves them now: `wait` as the app is about to end.
    pub fn save_now(self, wait: bool) {
        let (paths, unread) = self.kept.with(|k| (k.paths.clone(), k.unread.clone()));
        let settings = self.settings.get_untracked();
        let reading = self.reading.with_untracked(|r| r.clone());
        let favorites = self.favorites.with_untracked(|f| f.clone());
        let (turn, saving) = self.kept.with(|k| {
            k.saves += 1;
            (k.saves, k.saving.clone())
        });
        // One at a time: a save under way ends before the last one is made.
        let write = move || {
            saving.take(turn, || {
                let free = |path: &PathBuf| !unread.contains(path);
                Some(paths.favorites()).filter(free).inspect(|p| store::save(p, &favorites));
                Some(paths.settings()).filter(free).inspect(|p| store::save(p, &settings));
                Some(paths.reading()).filter(free).inspect(|p| store::save(p, &reading));
            })
        };
        if wait { write() } else { drop(blocking(write)) }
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
                let kept = old.iter().filter(|i| found.unread.iter().any(|u| i.path.starts_with(u)));
                items.extend(
                    found.items.into_iter().chain(kept.cloned()).filter(|i| seen.insert(i.path.clone())),
                );
            }
            // The folders of these are not known now: they stay as they were.
            if no_settings {
                items.extend(old.into_iter().filter(|i| seen.insert(i.path.clone())))
            }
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
        let (paths, latest, keeping) =
            self.kept.with(|k| (k.paths.clone(), k.scan.clone(), k.keeping.clone()));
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
                if file.extension().is_some_and(|e| e == "jpg") && !used.contains(&file) {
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
            Place::Folder(folder) => item.path.starts_with(folder),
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

    // Deleting.

    /// Asks, and moves the books' files to the Recycle Bin. `from` is the
    /// shelf they were chosen on, if they were.
    pub fn delete(self, books: Vec<Item>, from: Option<u64>) {
        if books.is_empty() || self.deleting.get_untracked() {
            return;
        }
        self.deleting.set(true);
        self.kept.with(|k| {
            let _ = k.deletes.try_send((books, from));
        })
    }
    async fn ask_and_delete(self, books: Vec<Item>, from: Option<u64>) {
        let registered = self.settings.with_untracked(|s| s.folders.clone());
        let paths: Vec<_> = books.iter().map(|b| b.path.clone()).collect();
        let look = move || paths.iter().map(|p| trash::plan(p, &registered)).collect::<Vec<_>>();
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
        // An open book has its file open.
        let open: Vec<Tab> = self.tabs.with_untracked(|t| {
            t.iter().filter(|t| books.iter().any(|b| same(&b.path, &t.path))).cloned().collect()
        });
        let active = self.active.get_untracked();
        batch(|| open.iter().for_each(|t| self.take_away(t.id)));
        let done = blocking(move || trash::recycle(plans)).await;
        let done = done.unwrap_or_else(|_| vec![Err(Failure::Other); books.len()]);
        let gone: HashSet<_> =
            books.iter().zip(&done).filter(|(_, d)| d.is_ok()).map(|(b, _)| b.path.clone()).collect();
        let failed: Vec<_> =
            books.iter().zip(&done).filter_map(|(b, d)| Some((b, d.err()?))).collect();
        batch(|| {
            self.items.update(|i| {
                *i = Rc::new(i.iter().filter(|i| !gone.contains(&i.path)).cloned().collect())
            });
            for shelf in self.every_shelf() {
                shelf.forget(&gone, failed.is_empty() && from == Some(shelf.id))
            }
            gone.iter().for_each(|path| self.forget_closed(path));
            // What is still there opens again.
            for tab in open.iter().filter(|t| failed.iter().any(|(b, _)| same(&b.path, &t.path))) {
                self.open(&tab.path, active != Some(tab.id))
            }
        });
        self.rescan();
        if !failed.is_empty() {
            let names = listed(failed.iter().map(|(b, _)| b.name.as_str()), NAMED);
            let why = [
                (Failure::NoBin, "ごみ箱を使えないドライブにあるため、完全に消えてしまわないよう削除を中止しました。"),
                (Failure::Away, "ドライブがつながっていません。つなぎ直してから、もう一度お試しください。"),
                (Failure::Changed, "確認している間にファイルの中身が変わったため、削除を中止しました。もう一度お試しください。"),
                (Failure::Other, "ほかのアプリで開いているか、削除する権限がない可能性があります。"),
            ];
            let why: Vec<_> = why
                .into_iter()
                .filter(|(kind, _)| failed.iter().any(|(_, f)| f == kind))
                .map(|(_, why)| why)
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
    }

    /// Opens a book in the app Windows has for its kind of file; a folder
    /// of pictures in Explorer.
    pub fn open_outside(self, path: PathBuf) {
        self.kept.with(|k| {
            let _ = k.outside.try_send(path);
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
                Closed::Shelf { shelf, .. } => Some(*shelf),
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
            self.keep_closed(Closed::Shelf { shelf: shelves[i], place: i })
        })
    }

    fn keep_closed(self, one: Closed) {
        self.closed.update(|c| {
            c.push(one);
            let over = c.len().saturating_sub(CLOSED);
            c.drain(..over);
        })
    }
    /// A book that is open again, or gone, does not come back.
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
                    let id = self.next_id();
                    self.tabs.update(|t| t.insert(place.min(t.len()), Tab { id, ..tab }));
                    self.active.set(Some(id))
                }
                Closed::Shelf { shelf, place } => {
                    self.shelves.update(|s| s.insert(place.min(s.len()), shelf));
                    self.show_shelf(shelf.id)
                }
            }
        })
    }

    /// Opens a book, or shows its tab.
    pub fn open(self, path: &Path, behind: bool) {
        self.open_at(path, None, behind)
    }
    /// The same, at the page of that name.
    fn open_at(self, path: &Path, at: Option<String>, behind: bool) {
        let open = self.tabs.with_untracked(|t| t.iter().find(|t| same(&t.path, path)).cloned());
        let id = match open {
            Some(tab) => {
                match (at, self.reader_of(tab.id)) {
                    (Some(at), Some(reader)) => {
                        if !reader.go_to_name(&at) {
                            return self.reopen(tab, at, behind);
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
                let tab = Tab { id, path: path.into(), name: library::name(path), at };
                self.tabs.update(|t| t.push(tab));
                self.forget_closed(path);
                id
            }
        };
        if !behind {
            self.active.set(Some(id))
        }
    }
    /// Reads the folder of a tab again, for a picture that came into it.
    fn reopen(self, old: Tab, at: String, behind: bool) {
        let id = self.next_id();
        let show = !behind || self.active.get_untracked() == Some(old.id);
        batch(|| {
            self.tabs.update(|t| {
                if let Some(t) = t.iter_mut().find(|t| t.id == old.id) {
                    *t = Tab { id, at: Some(at), ..old }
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
            books.into_iter().for_each(|(path, at)| self.open_at(&path, at, false))
        })
    }
    pub fn close(self, id: u64) {
        let tabs = self.tabs.get_untracked();
        let Some(place) = tabs.iter().position(|t| t.id == id) else { return };
        let mut tab = tabs[place].clone();
        // One closed before it was read keeps where it was to start.
        if let Some(at) = self.reader_of(id).and_then(|r| r.page_name()) {
            tab.at = Some(at)
        }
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
            self.tabs.update(|t| t.retain(|t| t.id != id))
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
        let on_shelf = |paths: &[&PathBuf]| invitation(paths.iter().map(|p| (*p).clone()).collect(), true);
        assert_eq!(on_shelf(&[&folder]), "ドロップしてフォルダを登録");
        assert_eq!(on_shelf(&[&book, &other]), "ドロップして開く");
        assert_eq!(on_shelf(&[&book, &folder]), "ドロップしてフォルダを登録し、ファイルを開く");
        assert_eq!(on_shelf(&[&other]), "対応していないファイルです");
        // On a book it opens, as everything does there.
        assert_eq!(invitation(vec![folder], false), "ドロップして開く");
    }
}
