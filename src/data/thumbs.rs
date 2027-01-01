//! Cover thumbnails, kept as small JPEG files so the shelf shows at once on
//! the next start.
use super::library::Item;
use super::{archive, picture};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

/// Covers a shelf cell at twice the points.
const BOUNDS: (u32, u32) = (640, 480);
const QUALITY: u8 = 82;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Request {
    pub book: PathBuf,
    pub file: PathBuf,
}
/// A thumbnail's file, and whether it is there now.
pub type Done = (PathBuf, bool);

#[derive(Default)]
struct State {
    /// What the shelf shows now, the first first.
    visible: VecDeque<Request>,
    rest: VecDeque<Request>,
    /// What `rest` is to be, once those there already are told from it.
    unsorted: Option<Vec<Request>>,
    /// Counts the times `rest` was asked for anew.
    fills: u64,
    running: HashSet<Request>,
}
#[derive(Default)]
struct Pool {
    state: Mutex<State>,
    work: Condvar,
}
#[derive(Clone)]
pub struct Thumbs(Arc<Pool>);

/// The thumbnail's file for a book: another once the book changes.
pub fn file(dir: &Path, item: &Item) -> PathBuf {
    let Item { modified, size, cover, .. } = item;
    let mut key = format!("{}|{modified}|{size}", item.path.to_string_lossy().to_lowercase());
    if *cover != 0 {
        key += &format!("|{cover}")
    }
    dir.join(format!("{:032x}.jpg", hash(&key)))
}
pub fn hash(key: &str) -> u128 {
    // FNV-1a, 128 bits: the names must stay the same between builds.
    let mut hash = 0x6c62272e07bb014262b821756295c58d_u128;
    for b in key.bytes() {
        hash = (hash ^ b as u128).wrapping_mul(0x0000000001000000000000000000013B);
    }
    hash
}

impl Thumbs {
    pub fn new(send: async_channel::Sender<Done>) -> Self {
        let pool = Arc::new(Pool::default());
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 4).clamp(2, 4);
        for i in 0..threads {
            let (pool, send) = (Arc::downgrade(&pool), send.clone());
            std::thread::Builder::new()
                .name(format!("thumb-{i}"))
                .spawn(move || {
                    while let Some(pool) = pool.upgrade() {
                        // One thread stays free for what comes into view.
                        run(&pool, &send, i > 0)
                    }
                })
                .expect("thumbnail thread");
        }
        Self(pool)
    }
    /// The books in view whose thumbnails are missing.
    pub fn show(&self, visible: Vec<Request>) {
        self.0.state.lock().unwrap().visible = visible.into();
        self.0.work.notify_all();
    }
    /// The other books to make thumbnails for when nothing in view waits.
    pub fn fill(&self, rest: Vec<Request>) {
        let mut state = self.0.state.lock().unwrap();
        state.rest.clear();
        state.unsorted = Some(rest);
        state.fills += 1;
        drop(state);
        self.0.work.notify_all();
    }
}

fn run(pool: &Pool, send: &async_channel::Sender<Done>, rest: bool) {
    let mut state = pool.state.lock().unwrap();
    if rest
        && state.visible.is_empty()
        && let Some(all) = state.unsorted.take()
    {
        let fill = state.fills;
        drop(state);
        let (there, missing) = sort(all);
        for request in there {
            let _ = send.try_send((request.file, true));
        }
        let mut state = pool.state.lock().unwrap();
        // Unless others were asked for meanwhile.
        if state.fills == fill {
            state.rest = missing.into();
            drop(state);
            pool.work.notify_all()
        }
        return;
    }
    let next = match state.visible.pop_front() {
        None if rest => state.rest.pop_front(),
        next => next,
    };
    let Some(request) = next else {
        let pause = std::time::Duration::from_secs(1);
        drop(pool.work.wait_timeout(state, pause).unwrap());
        return;
    };
    if !state.running.insert(request.clone()) {
        return;
    }
    drop(state);
    let made = request.file.exists()
        || std::panic::catch_unwind(|| make(&request))
            .unwrap_or_else(|_| Err("broken picture".into()))
            .inspect_err(|e| log::info!("no thumbnail for {}: {e}", request.book.display()))
            .is_ok();
    pool.state.lock().unwrap().running.remove(&request);
    let _ = send.try_send((request.file, made));
}
/// Those whose thumbnails are there, and the others. Reads the directory once:
/// to ask for each file takes a hundred times as long.
fn sort(all: Vec<Request>) -> (Vec<Request>, Vec<Request>) {
    let dirs: HashSet<_> = all.iter().filter_map(|r| r.file.parent()).collect();
    let files = dirs.into_iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten();
    let there: HashSet<_> = files.map(|f| f.path()).collect();
    all.into_iter().partition(|r| there.contains(&r.file))
}
fn make(request: &Request) -> Result<(), String> {
    let bytes = archive::cover(&request.book)?;
    let jpeg = picture::to_jpeg(&picture::decode_within(&bytes, BOUNDS)?, QUALITY)?;
    super::store::write(&request.file, &jpeg).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(book: &Path, modified: u64) -> Item {
        Item { path: book.into(), name: "".into(), modified, size: 2, cover: 0 }
    }
    #[test]
    fn those_there_are_told_from_those_to_make() {
        let dir = tempfile::tempdir().unwrap();
        let request = |name: &str, folder: &str| Request {
            book: name.into(),
            file: dir.path().join(folder).join(name),
        };
        std::fs::write(dir.path().join("a.jpg"), "x").unwrap();
        let (here, other, gone) = (request("a.jpg", ""), request("b.jpg", ""), request("a.jpg", "no"));
        let (there, missing) = sort(vec![other.clone(), here.clone(), gone.clone()]);
        assert_eq!((there, missing), (vec![here], vec![other, gone]));
    }
    #[test]
    fn makes_the_file_and_reports_broken_books() {
        let dir = tempfile::tempdir().unwrap();
        let page = picture::Pixels { width: 700, height: 1000, data: vec![9; 2_800_000] };
        let good = dir.path().join("good.zip");
        archive::tests::write_zip(&good, &[(b"1.jpg", &picture::to_jpeg(&page, 80).unwrap())]);
        let bad = dir.path().join("bad.zip");
        std::fs::write(&bad, "junk").unwrap();
        let (send, done) = async_channel::unbounded();
        let thumbs = Thumbs::new(send);
        let request = |book: &Path| Request {
            book: book.into(),
            file: file(
                &dir.path().join("thumbs"),
                &item(book, 1),
            ),
        };
        thumbs.show(vec![request(&good)]);
        thumbs.fill(vec![request(&bad)]);
        let mut results = [done.recv_blocking().unwrap(), done.recv_blocking().unwrap()];
        results.sort_by_key(|r| r.1);
        assert_eq!(results, [(request(&bad).file, false), (request(&good).file, true)]);
        let made = std::fs::read(request(&good).file).unwrap();
        assert_eq!(picture::size(&made), Some((336, 480)));
        // A changed book gets another file.
        assert_ne!(file(dir.path(), &item(&good, 1)), file(dir.path(), &item(&good, 2)));
    }
}
