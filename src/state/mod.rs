//! What the window shows and what is remembered, shared by its screens.
mod books;
mod delete;
mod moves;
mod notice;
mod save;
mod tabs;

pub use moves::{Naming, Pick, Progress};
pub use notice::{Notice, listed};
pub use tabs::{Ends, Tab, invitation};
use books::Scan;
use delete::Deletion;
use moves::Move;
use save::{Troubles, dirs};
use tabs::Closed;
use crate::data::archive;
use crate::data::history::Log;
use crate::data::library::{self, Item};
use crate::data::loader::Loader;
use crate::data::moving::Job;
use crate::data::naming;
use crate::data::store::{self, Favorites, Paths, Reading, Settings, Turns};
use crate::data::thumbs::Thumbs;
use crate::keys::Changes;
use crate::reader::Reader;
use crate::tab::Shelf;
use nsh_core::desktop::WindowMode;
use nsh_core::element::Stored;
use nsh_core::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
    fn next_id(self) -> u64 {
        self.kept.with(|k| {
            k.next += 1;
            k.next - 1
        })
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
