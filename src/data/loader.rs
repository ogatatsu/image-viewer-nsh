//! Decodes the pages the readers want on a pool of threads, nearest first.
use super::archive::{Book, Error, Walk, page_named};
use super::picture::{self, Shared};
use super::spread::Size;
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// A page at the size it is drawn, in device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Want {
    pub page: usize,
    pub width: u32,
    pub height: u32,
}
/// What the pool and the book openers tell a reader.
pub enum News {
    Opened(Result<Arc<Book>, Error>),
    /// The page sizes read so far, `(0, 0)` for a page that does not say;
    /// `true` once these are all of them.
    Sizes(Vec<Option<(u32, u32)>>, bool),
    Page(Want, Result<Shared, String>),
}
type Send = async_channel::Sender<News>;

struct Queue {
    book: Arc<Book>,
    wants: VecDeque<Want>,
    send: Send,
}
#[derive(Default)]
struct State {
    queues: HashMap<u64, Queue>,
    /// Books by when they last asked, the latest first.
    order: Vec<u64>,
    running: HashSet<(u64, Want)>,
}
#[derive(Default)]
struct Pool {
    state: Mutex<State>,
    work: Condvar,
}
#[derive(Clone)]
pub struct Loader(Arc<Pool>);

impl Loader {
    /// A pool with its threads running.
    pub fn start() -> Self {
        let pool = Arc::new(Pool::default());
        // The rest is the UI's, the renderer's and the unpacking's.
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 8);
        for i in 0..threads {
            let pool = Arc::downgrade(&pool);
            std::thread::Builder::new()
                .name(format!("page-{i}"))
                .spawn(move || {
                    while let Some(pool) = pool.upgrade() {
                        run(&pool)
                    }
                })
                .expect("page thread");
        }
        Self(pool)
    }
    /// Replaces what `book` waits for, the most urgent first. Pages being
    /// decoded are finished and reported all the same.
    pub fn want(&self, id: u64, book: &Arc<Book>, wants: Vec<Want>, send: &Send) {
        let mut state = self.0.state.lock().unwrap();
        state.order.retain(|b| *b != id);
        state.order.insert(0, id);
        let queue = Queue { book: book.clone(), wants: wants.into(), send: send.clone() };
        state.queues.insert(id, queue);
        drop(state);
        self.0.work.notify_all();
    }
    pub fn forget(&self, id: u64) {
        let mut state = self.0.state.lock().unwrap();
        state.order.retain(|b| *b != id);
        state.queues.remove(&id);
    }
}

/// Takes one page, or waits a while for one.
fn run(pool: &Pool) {
    let mut state = pool.state.lock().unwrap();
    let mut waiting = false;
    let mut next = None;
    let order = state.order.clone();
    'books: for id in order {
        let State { queues, running, .. } = &mut *state;
        let Some(queue) = queues.get_mut(&id) else { continue };
        queue.wants.retain(|w| !running.contains(&(id, *w)));
        for i in 0..queue.wants.len() {
            // A page not unpacked yet does not hold a thread others need.
            if queue.book.is_ready(queue.wants[i].page) {
                let want = queue.wants.remove(i).expect("in the queue");
                next = Some((id, want, queue.book.clone(), queue.send.clone()));
                break 'books;
            }
            waiting = true;
        }
    }
    let Some((id, want, book, send)) = next else {
        let pause = Duration::from_millis(if waiting { 8 } else { 1000 });
        drop(pool.work.wait_timeout(state, pause).unwrap());
        return;
    };
    state.running.insert((id, want));
    drop(state);
    let started = Instant::now();
    // A decoder that panics on a broken file costs its page, not the thread.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let bytes = book.read(want.page)?;
        let read = started.elapsed();
        let pixels = picture::decode(&bytes, (want.width, want.height))?;
        log::debug!(
            "page {} {}x{}: read {read:?}, all {:?}",
            want.page,
            want.width,
            want.height,
            started.elapsed()
        );
        Ok(Shared(Arc::new(pixels)))
    }))
    .unwrap_or_else(|_| Err("broken picture".into()));
    pool.state.lock().unwrap().running.remove(&(id, want));
    let _ = send.try_send(News::Page(want, result));
}

/// Where reading starts: at the page of a name, else at the end asked for.
#[derive(Debug, Clone, Default)]
pub struct Start {
    pub at: Option<String>,
    pub from_end: bool,
}
impl Start {
    fn page(&self, names: &[String]) -> usize {
        let other = if self.from_end { names.len().saturating_sub(1) } else { 0 };
        self.at.as_ref().and_then(|at| page_named(names, at)).unwrap_or(other)
    }
}
/// Opens the book at `path` and reads its pages' sizes in the background,
/// those around its `start` first. They come once it is known how the pages
/// there pair (or after a moment, those known by then), then as more of them
/// are: an archive that only reads from its start gives them one by one.
pub fn open(path: PathBuf, spools: PathBuf, start: Start, send: Send) -> Opening {
    let opening = Opening::default();
    let own = opening.clone();
    std::thread::spawn(move || {
        // What reads an archive's index may panic on a broken one.
        let book = std::panic::catch_unwind(|| Book::open(&path, &spools));
        let book = match book.unwrap_or_else(|_| Err(Error::Broken)) {
            Ok(book) if book.is_empty() => {
                let why = if path.is_dir() { Error::EmptyFolder } else { Error::NoPictures };
                let _ = send.try_send(News::Opened(Err(why)));
                return;
            }
            Ok(book) => Arc::new(book),
            Err(e) => {
                let _ = send.try_send(News::Opened(Err(e)));
                return;
            }
        };
        if !own.has(&book) {
            return;
        }
        let _ = send.try_send(News::Opened(Ok(book.clone())));
        measure(&book, start.page(&book.names), &send)
    });
    opening
}
/// A book being opened, or open: what its reader ends it with, however far
/// it has come.
#[derive(Clone, Default)]
pub struct Opening(Arc<Mutex<Stage>>);
#[derive(Default)]
enum Stage {
    #[default]
    Coming,
    Open(std::sync::Weak<Book>),
    Closed,
}
impl Opening {
    /// Whether the book that is there now is still wanted.
    fn has(&self, book: &Arc<Book>) -> bool {
        let mut stage = self.0.lock().unwrap();
        if matches!(*stage, Stage::Closed) {
            book.close();
            return false;
        }
        *stage = Stage::Open(Arc::downgrade(book));
        true
    }
    pub fn close(&self) {
        let stage = std::mem::replace(&mut *self.0.lock().unwrap(), Stage::Closed);
        if let Stage::Open(book) = stage
            && let Some(book) = book.upgrade()
        {
            book.close()
        }
    }
}
/// The pages by how soon their sizes are wanted: the next few, then the others
/// by how far they are from `anchor`.
fn nearest(count: usize, anchor: usize) -> Vec<usize> {
    let mut pages: Vec<_> = (0..count).collect();
    pages.sort_by_key(|p| if *p < anchor { anchor - p } else { (p - anchor).saturating_sub(NEXT) });
    pages
}
/// The pages after the first one shown that are wanted with it.
const NEXT: usize = 3;
/// Whether it is known how the pages pair from `anchor` on. Pairs start anew
/// after a wide page: what comes before the last of those does not matter.
fn settled(sizes: &[Size], anchor: usize) -> bool {
    let after = sizes.iter().skip(anchor).take(NEXT + 1).all(|s| s.is_some());
    let before = sizes[..anchor].iter().rev().find(|s| s.is_none_or(|(w, h)| w > h));
    after && before.is_none_or(|s| s.is_some())
}
/// Takes pages from `left` in the order the archive has them, those around
/// `anchor` in a walk of their own before the others. Several threads share
/// the pages, each on its own walk. What no walk comes to stays in `left`.
fn walk(book: &Book, anchor: usize, left: &Mutex<Vec<usize>>, tell: &dyn Fn(usize, Size)) {
    /// The pages of the first walk, to tell how those shown pair.
    const AROUND: usize = 16;
    let all = nearest(book.len(), anchor);
    let around = &all[..all.len().min(AROUND)];
    for wanted in [around, &all] {
        let all = wanted.len() == all.len();
        // A broken page ends a walk: the next one goes on without it.
        loop {
            let taken = Cell::new(None);
            let wants = |page| {
                let mut left = left.lock().unwrap();
                if left.is_empty() || !all && !left.iter().any(|p| wanted.contains(p)) {
                    return Walk::Stop;
                }
                match left.iter().position(|p| *p == page).filter(|_| all || wanted.contains(&page))
                {
                    Some(i) => {
                        left.remove(i);
                        taken.set(Some(page));
                        Walk::Take
                    }
                    None => Walk::Pass,
                }
            };
            let found = |page, size| {
                taken.set(None);
                tell(page, size)
            };
            // A decoder may panic on a broken file.
            let work = std::panic::AssertUnwindSafe(|| book.walk_sizes(wants, found));
            let _ = std::panic::catch_unwind(work);
            match taken.get() {
                Some(broken) if !book.is_closed() => tell(broken, None),
                _ => break,
            }
        }
    }
}
/// Reads the sizes of the book's pages and tells them as [`open`] says.
fn measure(book: &Book, anchor: usize, send: &Send) {
    let count = book.len();
    let (left, sizes) = (Mutex::new(nearest(count, anchor)), Mutex::new(vec![None; count]));
    let changed = Condvar::new();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                if book.is_walked() {
                    walk(book, anchor, &left, &|page, size| {
                        sizes.lock().unwrap()[page] = size.or(Some((0, 0)));
                        changed.notify_all();
                    })
                }
                while !book.is_closed() {
                    // Whatever is unpacked: waiting for the nearest
                    // pages would hold up those there are.
                    let next = {
                        let mut left = left.lock().unwrap();
                        if left.is_empty() {
                            break;
                        }
                        left.iter().position(|p| book.is_ready(*p)).map(|i| left.remove(i))
                    };
                    let Some(page) = next else {
                        std::thread::sleep(Duration::from_millis(8));
                        continue;
                    };
                    // A decoder may panic on a broken file.
                    let size =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| book.size(page)));
                    let size = size.ok().flatten().or(Some((0, 0)));
                    sizes.lock().unwrap()[page] = size;
                    changed.notify_all();
                }
            });
        }
        // As the sizes are once `enough` of them are known, or time is up.
        let wait = |time, enough: &dyn Fn(&[Size]) -> bool| {
            let guard = sizes.lock().unwrap();
            changed.wait_timeout_while(guard, time, |s| !enough(s)).unwrap().0.clone()
        };
        let known = wait(Duration::from_millis(250), &|s| settled(s, anchor));
        let mut told = known.iter().flatten().count();
        let _ = send.try_send(News::Sizes(known, false));
        // At most this often: the reader pairs its pages anew each time.
        let pause = Duration::from_millis(100);
        while told < count && !book.is_closed() {
            let known = wait(pause, &|s| s.iter().all(|s| s.is_some()));
            let now = known.iter().flatten().count();
            if now > told && now < count {
                let _ = send.try_send(News::Sizes(known, false));
            }
            told = now
        }
    });
    if !book.is_closed() {
        let _ = send.try_send(News::Sizes(sizes.into_inner().unwrap(), true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::archive::tests::write_zip;
    use crate::data::picture::{Pixels, to_jpeg};

    /// The sizes come while the archive is still being unpacked, whatever
    /// the order of its files.
    #[test]
    fn sizes_come_as_the_pages_are_unpacked() {
        let dir = tempfile::tempdir().unwrap();
        let wide =
            to_jpeg(&Pixels { width: 140, height: 100, data: vec![200; 56_000] }, 80).unwrap();
        let (unpack, book) = crate::data::archive::tests::unpacking(dir.path(), 12);
        let (send, news) = async_channel::unbounded();
        let work = std::thread::spawn(move || measure(&book, 0, &send));
        for page in [11, 4] {
            unpack.send((page, wide.clone())).unwrap();
            loop {
                let News::Sizes(sizes, all) = news.recv_blocking().unwrap() else {
                    panic!("sizes expected")
                };
                assert!(!all);
                if sizes[page] == Some((140, 100)) {
                    assert_eq!(sizes[0], None);
                    break;
                }
            }
        }
        // The rest is not in the archive: read, and saying nothing.
        drop(unpack);
        let mut last = None;
        while let Ok(News::Sizes(sizes, all)) = news.recv_blocking() {
            last = Some((sizes[0], all))
        }
        assert_eq!(last, Some((Some((0, 0)), true)));
        work.join().unwrap();
    }
    /// The first told are of the pages reading starts at, with the book far
    /// from read through.
    #[test]
    fn the_first_sizes_are_those_where_reading_starts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        let page = |w: u32| {
            to_jpeg(&Pixels { width: w, height: 100, data: vec![200; (w * 400) as usize] }, 80)
                .unwrap()
        };
        let (tall, wide) = (page(70), page(140));
        let names: Vec<_> = (0..3000).map(|p| format!("{p}.jpg")).collect();
        let files: Vec<(&[u8], &[u8])> = names
            .iter()
            .enumerate()
            .map(|(p, n)| (n.as_bytes(), if p == 2899 { &wide[..] } else { &tall[..] }))
            .collect();
        write_zip(&path, &files);
        let (send, news) = async_channel::unbounded();
        let start = Start { at: Some("2900.jpg".into()), from_end: false };
        let opening = open(path, dir.path().into(), start, send);
        let Ok(News::Opened(Ok(_book))) = news.recv_blocking() else { panic!("not opened") };
        let Ok(News::Sizes(sizes, false)) = news.recv_blocking() else { panic!("sizes expected") };
        opening.close();
        assert!(sizes[2899..2904].iter().all(|s| s.is_some()));
        assert_eq!(sizes[0], None);
    }
    #[test]
    fn the_nearest_pages_are_sized_first_and_settle_the_pairs() {
        let names: Vec<_> = (0..200).map(|p| format!("P{p}.jpg")).collect();
        let start =
            |at: Option<&str>, from_end| Start { at: at.map(Into::into), from_end }.page(&names);
        assert_eq!(start(None, false), 0);
        assert_eq!(start(None, true), 199);
        assert_eq!(start(Some("p150.JPG"), false), 150);
        assert_eq!(start(Some("gone.jpg"), false), 0);
        assert_eq!(start(Some("gone.jpg"), true), 199);

        assert_eq!(nearest(6, 0), [0, 1, 2, 3, 4, 5]);
        assert_eq!(nearest(10, 5), [5, 6, 7, 8, 4, 9, 3, 2, 1, 0]);
        assert_eq!(nearest(5, 4), [4, 3, 2, 1, 0]);

        let (tall, wide) = (Some((70, 100)), Some((140, 100)));
        let mut sizes = vec![None; 12];
        sizes[6..10].fill(tall);
        assert!(!settled(&sizes, 6));
        sizes[5] = tall;
        assert!(!settled(&sizes, 6));
        // The pairs start anew after it.
        sizes[4] = wide;
        assert!(settled(&sizes, 6));
        assert!(!settled(&sizes, 7));
        sizes[..].fill(tall);
        assert!(settled(&sizes, 6) && settled(&sizes, 11) && settled(&[], 0));
    }
    #[test]
    fn a_book_closed_while_it_opens_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let book = || Arc::new(crate::data::archive::tests::unpacking(dir.path(), 3).1);
        let (early, late) = (book(), book());
        let opening = Opening::default();
        assert!(opening.has(&early) && !early.is_closed());
        opening.close();
        assert!(early.is_closed());
        assert!(!opening.has(&late) && late.is_closed());
    }
    #[test]
    fn opens_sizes_and_decodes_nearest_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        let page = |w: u32, h: u32| {
            to_jpeg(&Pixels { width: w, height: h, data: vec![200; (w * h * 4) as usize] }, 80)
                .unwrap()
        };
        let (tall, wide) = (page(70, 100), page(140, 100));
        write_zip(&path, &[(b"1.jpg", &tall), (b"2.jpg", &wide), (b"3.jpg", b"broken")]);
        let (send, news) = async_channel::unbounded();
        open(path, dir.path().into(), Start::default(), send.clone());
        let Ok(News::Opened(Ok(book))) = news.recv_blocking() else { panic!("not opened") };
        let sizes = loop {
            match news.recv_blocking().unwrap() {
                News::Sizes(s, true) => break s,
                News::Sizes(..) => {}
                _ => panic!("sizes expected"),
            }
        };
        assert_eq!(sizes, [Some((70, 100)), Some((140, 100)), Some((0, 0))]);
        let loader = Loader::start();
        let want = |page| Want { page, width: 35, height: 50 };
        loader.want(1, &book, vec![want(0), want(1), want(2)], &send);
        let mut ok = [None; 3];
        for _ in 0..3 {
            let News::Page(w, r) = news.recv_blocking().unwrap() else { panic!("page expected") };
            ok[w.page] = Some(r.is_ok_and(|p| (p.0.width, p.0.height) == (35, 50)));
        }
        assert_eq!(ok, [Some(true), Some(true), Some(false)]);
    }
}
