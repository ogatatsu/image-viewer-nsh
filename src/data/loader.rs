//! Decodes the pages the readers want on a pool of threads, nearest first.
use super::archive::Book;
use super::picture::{self, Shared};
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
    Opened(Result<Arc<Book>, String>),
    /// The page sizes read so far, `(0, 0)` for a page that does not say;
    /// `true` once these are all of them.
    Sizes(Vec<Option<(u32, u32)>>, bool),
    Page(Want, Result<Shared, String>),
}
type Send = async_channel::Sender<News>;
/// The error of a folder with no pictures of its own: it is no book, and
/// there is nothing to delete.
pub const NOTHING: &str = "no pictures in the folder";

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
    pub fn new() -> Self {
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

/// Opens the book at `path` and reads its pages' sizes in the background.
/// The sizes come once the pages up to `anchor`, where reading starts, are
/// known (or after a moment, those known by then), then as more of them are:
/// an archive that only reads from its start gives them one by one.
pub fn open(path: PathBuf, spools: PathBuf, anchor: usize, send: Send) -> Opening {
    let opening = Opening::default();
    let own = opening.clone();
    std::thread::spawn(move || {
        // What reads an archive's index may panic on a broken one.
        let book = std::panic::catch_unwind(|| Book::open(&path, &spools));
        let book = match book.unwrap_or_else(|_| Err("broken archive".into())) {
            Ok(book) if book.is_empty() => {
                let why = if path.is_dir() { NOTHING } else { "no pictures" };
                let _ = send.try_send(News::Opened(Err(why.into())));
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
        measure(&book, anchor, &send)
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
/// Reads the sizes of the book's pages and tells them as [`open`] says.
fn measure(book: &Book, anchor: usize, send: &Send) {
    let count = book.len();
    let first = (anchor + 4).min(count);
    let (left, sizes) = (Mutex::new((0..count).collect::<Vec<_>>()), Mutex::new(vec![None; count]));
    let done = Mutex::new(0usize);
    let changed = Condvar::new();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !book.is_closed() {
                    // Whatever is unpacked, in any order: waiting for
                    // the first pages would hold up those there are.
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
                    let size = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| book.size(page)));
                    let size = size.ok().flatten().or(Some((0, 0)));
                    sizes.lock().unwrap()[page] = size;
                    *done.lock().unwrap() += 1;
                    changed.notify_all();
                }
            });
        }
        // The pages are taken in order, so once this many are done all
        // but the last few of them are the first ones.
        let deadline = Duration::from_millis(250);
        let guard = done.lock().unwrap();
        let _ = changed
            .wait_timeout_while(guard, deadline, |done| *done < (first + 3).min(count))
            .unwrap();
        let known = sizes.lock().unwrap().clone();
        let mut told = known.iter().flatten().count();
        let _ = send.try_send(News::Sizes(known, false));
        // At most this often: the reader pairs its pages anew each time.
        let pause = Duration::from_millis(100);
        while told < count && !book.is_closed() {
            let guard = done.lock().unwrap();
            drop(changed.wait_timeout_while(guard, pause, |done| *done < count).unwrap());
            let known = sizes.lock().unwrap().clone();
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
        let wide = to_jpeg(&Pixels { width: 140, height: 100, data: vec![200; 56_000] }, 80).unwrap();
        let (unpack, book) = crate::data::archive::tests::unpacking(dir.path(), 12);
        let (send, news) = async_channel::unbounded();
        let work = std::thread::spawn(move || measure(&book, 0, &send));
        for page in [11, 4] {
            unpack.send((page, wide.clone())).unwrap();
            loop {
                let News::Sizes(sizes, all) = news.recv_blocking().unwrap() else { panic!("sizes expected") };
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
            to_jpeg(&Pixels { width: w, height: h, data: vec![200; (w * h * 4) as usize] }, 80).unwrap()
        };
        let (tall, wide) = (page(70, 100), page(140, 100));
        write_zip(&path, &[(b"1.jpg", &tall), (b"2.jpg", &wide), (b"3.jpg", b"broken")]);
        let (send, news) = async_channel::unbounded();
        open(path, dir.path().into(), 0, send.clone());
        let Ok(News::Opened(Ok(book))) = news.recv_blocking() else { panic!("not opened") };
        let sizes = loop {
            match news.recv_blocking().unwrap() {
                News::Sizes(s, true) => break s,
                News::Sizes(..) => {}
                _ => panic!("sizes expected"),
            }
        };
        assert_eq!(sizes, [Some((70, 100)), Some((140, 100)), Some((0, 0))]);
        let loader = Loader::new();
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
