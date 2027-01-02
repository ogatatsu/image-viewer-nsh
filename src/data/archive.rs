//! A book: the pages of an archive or of a folder of pictures, read in any
//! order from any thread.
use super::natural;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

pub const PICTURES: [&str; 14] = [
    "jpg", "jpeg", "jpe", "jfif", "png", "webp", "gif", "bmp", "tif", "tiff", "avif", "heic",
    "heif", "jxl",
];
pub const EXTENSIONS: [&str; 6] = ["zip", "cbz", "rar", "cbr", "7z", "cb7"];
// UnRAR calls the Windows crypto API and does not name its library; a
// debug build has it from another crate, a release build has not.
#[link(name = "advapi32")]
unsafe extern "system" {}

/// One page never needs more; a crafted archive could claim to.
const MAX_PAGE: u64 = 512 << 20;

/// Why a book, or a page of one, cannot be read.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// It needs a password.
    Locked,
    NoPictures,
    /// A folder with no pictures of its own: it is no book, and there is
    /// nothing to delete.
    EmptyFolder,
    /// The page is larger than any is read.
    TooLarge,
    /// The archive has no such page, or ended before it.
    Missing,
    /// What reads the archive panicked on it.
    Broken,
    /// Anything else, in the words of what failed: for the log.
    Other(String),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Self::Locked => "password protected",
            Self::NoPictures => "no pictures",
            Self::EmptyFolder => "no pictures in the folder",
            Self::TooLarge => "page too large",
            Self::Missing => "missing in the archive",
            Self::Broken => "broken archive",
            Self::Other(why) => why,
        })
    }
}
impl std::error::Error for Error {}
/// Where only the log is told.
impl From<Error> for String {
    fn from(e: Error) -> Self {
        e.to_string()
    }
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Other(e.to_string())
    }
}
impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        use zip::result::ZipError;
        match e {
            ZipError::InvalidPassword
            | ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => Self::Locked,
            e => Self::Other(e.to_string()),
        }
    }
}
impl From<unrar::error::UnrarError> for Error {
    fn from(e: unrar::error::UnrarError) -> Self {
        use unrar::error::{Code, When};
        match (e.code, e.when) {
            (Code::MissingPassword | Code::BadPassword, _) => Self::Locked,
            // An encryption it does not know.
            (Code::UnknownFormat, When::Open) => Self::Locked,
            _ => Self::Other(e.to_string()),
        }
    }
}
impl From<sevenz_rust2::Error> for Error {
    fn from(e: sevenz_rust2::Error) -> Self {
        use sevenz_rust2::{EncoderMethod, Error};
        match e {
            Error::PasswordRequired | Error::MaybeBadPassword(_) => Self::Locked,
            // Its list of files is encrypted too, and this build does not
            // decrypt.
            Error::UnsupportedCompressionMethod(m) if m == EncoderMethod::AES256_SHA256.name() => {
                Self::Locked
            }
            e => Self::Other(e.to_string()),
        }
    }
}

fn extension(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}
pub fn is_picture(name: &str) -> bool {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    // macOS leaves `__MACOSX/._page.jpg` beside every page.
    !file.starts_with("._") && PICTURES.contains(&extension(name).as_str())
}
/// The page of that name, in whatever case.
pub fn page_named(names: &[String], name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    names.iter().position(|n| n.to_lowercase() == name)
}
/// Whether `path` is named as an archive.
pub fn is_archive(path: &Path) -> bool {
    EXTENSIONS.contains(&extension(&path.to_string_lossy()).as_str())
}
/// Whether a book can be read from the archive at `path`: not from a later
/// part of a split RAR. Reads the file when its name may be such a part's,
/// which a book of its own may have too.
pub fn is_book(path: &Path) -> bool {
    use unrar::VolumeInfo;
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    is_archive(path)
        && (part(&name).is_none_or(|(_, n)| n.parse() == Ok(1))
            || matches!(volume(path), Some(VolumeInfo::None | VolumeInfo::First)))
}
/// Splits `book.part2.rar`, in lower case, into `book` and `2`.
pub(super) fn part(name: &str) -> Option<(&str, &str)> {
    let (base, n) = name.strip_suffix(".rar")?.rsplit_once(".part")?;
    (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some((base, n))
}
/// Where a RAR says it is in a split one. Names alone do not tell.
pub(super) fn volume(path: &Path) -> Option<unrar::VolumeInfo> {
    // One that panics on a broken archive must not end a scan of the others.
    let look = || unrar::Archive::new(path).open_for_listing().ok().map(|a| a.volume_info());
    std::panic::catch_unwind(look).ok().flatten()
}

/// A file read at positions of their own by several threads at once.
#[derive(Clone)]
struct SharedFile {
    file: Arc<File>,
    at: u64,
    len: u64,
    /// What was read last, from `start`: an archive's index is read in
    /// pieces of a few bytes.
    buffer: Vec<u8>,
    start: u64,
}
impl SharedFile {
    fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        Ok(Self { file: Arc::new(file), at: 0, len, buffer: vec![], start: 0 })
    }
}
impl Read for SharedFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        const BLOCK: usize = 64 << 10;
        let kept = self.start..self.start + self.buffer.len() as u64;
        let n = if buf.len() >= BLOCK && !kept.contains(&self.at) {
            self.file.seek_read(buf, self.at)?
        } else {
            if !kept.contains(&self.at) {
                self.buffer.resize(BLOCK, 0);
                let n = self.file.seek_read(&mut self.buffer, self.at);
                self.buffer.truncate(*n.as_ref().unwrap_or(&0));
                self.start = self.at;
                n?;
            }
            let ready = &self.buffer[(self.at - self.start) as usize..];
            let n = ready.len().min(buf.len());
            buf[..n].copy_from_slice(&ready[..n]);
            n
        };
        self.at += n as u64;
        Ok(n)
    }
}
impl Seek for SharedFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

type Zip = zip::ZipArchive<SharedFile>;

/// From where in the spool a page is, and its length; or why it is not there.
type Unpacked = Result<(u64, usize), Error>;
/// The pages of a compressed stream that only reads from its start (solid
/// RAR, 7z): one thread unpacks them in stream order into a file of the
/// cache, and readers wait for the page they want. Windows deletes the file
/// as it is closed, so also with the app, however that ends.
struct Spool {
    file: File,
    /// Where each page is in the file, once it is.
    state: Mutex<Vec<Option<Unpacked>>>,
    ready: Condvar,
    closed: AtomicBool,
}
impl Spool {
    fn start(
        pages: usize,
        root: &Path,
        unpack: impl FnOnce(&Spool) -> Result<(), Error> + Send + 'static,
    ) -> io::Result<Arc<Self>> {
        std::fs::create_dir_all(root)?;
        let spool = Arc::new(Self {
            file: tempfile::tempfile_in(root)?,
            state: Mutex::new(vec![None; pages]),
            ready: Condvar::new(),
            closed: AtomicBool::new(false),
        });
        let own = spool.clone();
        std::thread::Builder::new().name("unpack".into()).spawn(move || {
            // One that panics on a broken archive must not leave the readers
            // waiting for pages that never come.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unpack(&own)))
                .unwrap_or(Err(Error::Broken));
            let why = result.err().unwrap_or(Error::Missing);
            for page in own.state.lock().unwrap().iter_mut().filter(|p| p.is_none()) {
                *page = Some(Err(why.clone()));
            }
            own.ready.notify_all();
        })?;
        Ok(spool)
    }
    /// Adds a page at the end of the file. Only the unpacking thread does.
    fn put(&self, page: usize, bytes: &[u8]) {
        let end = self
            .state
            .lock()
            .unwrap()
            .iter()
            .flatten()
            .flatten()
            .map(|(at, n)| at + *n as u64)
            .max();
        let start = end.unwrap_or(0);
        let write = || {
            let mut done = 0;
            while done < bytes.len() {
                match self.file.seek_write(&bytes[done..], start + done as u64)? {
                    0 => return Err(io::ErrorKind::WriteZero.into()),
                    n => done += n,
                }
            }
            Ok((start, done))
        };
        self.tell(page, write().map_err(|e: io::Error| e.into()))
    }
    /// Where a page is, or why it is not there.
    fn tell(&self, page: usize, result: Unpacked) {
        self.state.lock().unwrap()[page] = Some(result);
        self.ready.notify_all();
    }
    fn closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }
    fn read(&self, page: usize) -> Result<Vec<u8>, Error> {
        let mut state = self.state.lock().unwrap();
        let (start, len) = loop {
            match &state[page] {
                Some(at) => break at.clone()?,
                None => state = self.ready.wait(state).unwrap(),
            }
        };
        drop(state);
        let (mut bytes, mut done) = (vec![0; len], 0);
        while done < len {
            match self.file.seek_read(&mut bytes[done..], start + done as u64) {
                Ok(0) => return Err(Error::Other("the unpacked page is cut off".into())),
                Ok(n) => done += n,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(bytes)
    }
}
/// Dropped with the last reader: stops the unpacking, whose thread holds the
/// file until then.
struct SpoolHandle(Arc<Spool>);
impl Drop for SpoolHandle {
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::Relaxed)
    }
}
/// Removes what earlier versions, or a power cut, left unpacked, and nothing
/// that is not named as such. A file in use cannot be deleted, and stays.
pub fn clear_spools(root: &Path) {
    let entries = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten();
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    for entry in entries(root) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { continue };
        // Folders were "process-count", with a file for each page's number.
        if kind.is_dir() && name.split_once('-').is_some_and(|(a, b)| number(a) && number(b)) {
            for page in entries(&entry.path()) {
                if number(&page.file_name().to_string_lossy()) {
                    let _ = std::fs::remove_file(page.path());
                }
            }
            // Only an empty one goes.
            let _ = std::fs::remove_dir(entry.path());
        }
        // The names `tempfile` gives.
        let temporary = |n: &str| n.len() == 6 && n.bytes().all(|b| b.is_ascii_alphanumeric());
        if kind.is_file() && name.strip_prefix(".tmp").is_some_and(temporary) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
/// A picture's file, unless it is larger than any page.
fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    if len > MAX_PAGE {
        return Err(Error::TooLarge);
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(MAX_PAGE).read_to_end(&mut bytes)?;
    Ok(bytes)
}

enum Source {
    Folder(Vec<PathBuf>),
    /// Idle readers, each with its own position; all share the index.
    Zip(Vec<usize>, Mutex<Vec<Zip>>, Zip),
    /// Entry names; each read walks the headers to its page.
    Rar(PathBuf, Vec<PathBuf>),
    Spool(SpoolHandle),
}

/// What an archive is by its content, whatever it is named: many a `.cbr` is
/// a ZIP.
enum Format {
    Rar,
    Seven,
    /// Or nothing known, which fails as it is read.
    Zip,
}
impl Format {
    fn of(path: &Path) -> Result<Self, Error> {
        let mut magic = [0; 6];
        let n = File::open(path).and_then(|mut f| f.read(&mut magic))?;
        Ok(match &magic[..n] {
            m if m.starts_with(b"Rar!") => Self::Rar,
            m if m.starts_with(b"7z\xBC\xAF\x27\x1C") => Self::Seven,
            _ => Self::Zip,
        })
    }
}

pub struct Book {
    pub names: Vec<String>,
    source: Source,
    closed: AtomicBool,
}

impl Book {
    /// Opens the book at `path`. `spools` is where archives that only read
    /// from their start are unpacked while the book is open.
    pub fn open(path: &Path, spools: &Path) -> Result<Self, Error> {
        if path.is_dir() {
            return Self::folder(path);
        }
        match Format::of(path)? {
            Format::Rar => Self::rar(path, spools),
            Format::Seven => Self::seven(path, spools),
            Format::Zip => {
                let book = Self::zip(path)?;
                if book.is_locked() { Err(Error::Locked) } else { Ok(book) }
            }
        }
    }
    /// Whether no page of a ZIP can be read without a password.
    fn is_locked(&self) -> bool {
        let Source::Zip(index, _, archive) = &self.source else { return false };
        !index.is_empty()
            && index.iter().all(|i| archive.by_index_data(*i).is_ok_and(|e| e.encrypted()))
    }
    pub fn len(&self) -> usize {
        self.names.len()
    }
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    fn folder(path: &Path) -> Result<Self, Error> {
        let mut files: Vec<(String, PathBuf)> = std::fs::read_dir(path)?
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| !t.is_dir()))
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
            .filter(|(n, _)| is_picture(n))
            .collect();
        files.sort_by(|a, b| natural::compare(&a.0, &b.0));
        let (names, paths) = files.into_iter().unzip();
        Ok(Self { names, source: Source::Folder(paths), closed: AtomicBool::new(false) })
    }

    fn zip(path: &Path) -> Result<Self, Error> {
        let file = SharedFile::open(path)?;
        let archive = Zip::new(file)?;
        let mut pages: Vec<(String, usize)> = archive
            .file_names_raw()
            .enumerate()
            .map(|(i, raw)| (zip_name(raw), i))
            .filter(|(n, _)| is_picture(n))
            .collect();
        pages.sort_by(|a, b| natural::compare(&a.0, &b.0));
        let (names, index) = pages.into_iter().unzip();
        Ok(Self {
            names,
            source: Source::Zip(index, Mutex::default(), archive),
            closed: AtomicBool::new(false),
        })
    }

    fn rar(path: &Path, spools: &Path) -> Result<Self, Error> {
        let (names, entries, solid) = rar_pages(path)?;
        let source = if solid {
            let (path, wanted, count) = (path.to_owned(), entries, names.len());
            Source::Spool(SpoolHandle(Spool::start(count, spools, move |spool| {
                rar_each(
                    &path,
                    |name| {
                        if spool.closed() {
                            return Step::Stop;
                        }
                        match wanted.iter().position(|w| w == name) {
                            Some(page) => Step::Read(page),
                            None => Step::Skip,
                        }
                    },
                    |page, bytes| spool.put(page, &bytes),
                )
            })?))
        } else {
            Source::Rar(path.to_owned(), entries)
        };
        Ok(Self { names, source, closed: AtomicBool::new(false) })
    }

    fn seven(path: &Path, spools: &Path) -> Result<Self, Error> {
        let (names, entries, locked) = seven_pages(path)?;
        if locked {
            return Err(Error::Locked);
        }
        let (path, count) = (path.to_owned(), names.len());
        let spool = Spool::start(count, spools, move |spool| {
            seven_each(&path, |entry, read| {
                let mut read = Until { read, closed: &spool.closed };
                match entries.iter().position(|e| *e == entry.name) {
                    Some(page) if entry.size > MAX_PAGE => spool.tell(page, Err(Error::TooLarge)),
                    Some(page) => {
                        let mut bytes = vec![];
                        read.by_ref().take(MAX_PAGE).read_to_end(&mut bytes)?;
                        spool.put(page, &bytes)
                    }
                    None => {}
                }
                // The next one comes after what is not wanted too. Read here,
                // that ends as well once the book is closed.
                io::copy(&mut read, &mut io::sink())?;
                Ok(())
            })
        })?;
        Ok(Self {
            names,
            source: Source::Spool(SpoolHandle(spool)),
            closed: AtomicBool::new(false),
        })
    }

    /// Ends the work still going on for the book: its unpacking stops, and
    /// whoever waits for a page gets an error.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        if let Source::Spool(s) = &self.source {
            s.0.closed.store(true, Ordering::Relaxed)
        }
    }
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }
    /// Whether [`Self::read`] of the page would not wait for the unpacking.
    pub fn is_ready(&self, page: usize) -> bool {
        match &self.source {
            Source::Spool(s) => s.0.state.lock().unwrap()[page].is_some(),
            _ => true,
        }
    }
    /// The picture size of a page, read from the start of its file where
    /// the archive allows it.
    pub fn size(&self, page: usize) -> Option<(u32, u32)> {
        const HEAD: u64 = 64 << 10;
        let head = match &self.source {
            Source::Folder(paths) => File::open(&paths[page]).ok().and_then(|f| {
                let mut head = vec![];
                f.take(HEAD).read_to_end(&mut head).ok()?;
                Some(head)
            }),
            Source::Zip(index, ..) => self.zip_entry(index[page], Some(HEAD)).ok(),
            _ => None,
        };
        head.and_then(|h| super::picture::size(&h))
            .or_else(|| super::picture::size(&self.read(page).ok()?))
    }
    /// Whether the sizes of many pages are to be had by [`Self::walk_sizes`]:
    /// [`Self::size`] of each would walk a RAR to its page anew.
    pub fn is_walked(&self) -> bool {
        matches!(self.source, Source::Rar(..))
    }
    /// Walks the archive once, and tells the sizes of the pages that `wants`
    /// takes. An error, as of a broken page, ends the walk.
    pub fn walk_sizes(
        &self,
        mut wants: impl FnMut(usize) -> Walk,
        mut tell: impl FnMut(usize, Option<(u32, u32)>),
    ) -> Result<(), Error> {
        let Source::Rar(path, entries) = &self.source else { return Ok(()) };
        let pages: HashMap<&Path, usize> =
            entries.iter().enumerate().map(|(page, e)| (e.as_path(), page)).collect();
        rar_each(
            path,
            |name| {
                if self.is_closed() {
                    return Step::Stop;
                }
                let Some(page) = pages.get(name).copied() else { return Step::Skip };
                match wants(page) {
                    Walk::Take => Step::Read(page),
                    Walk::Pass => Step::Skip,
                    Walk::Stop => Step::Stop,
                }
            },
            |page, bytes| tell(page, super::picture::size(&bytes)),
        )
    }
    /// The bytes of an entry, or its first `head`.
    fn zip_entry(&self, index: usize, head: Option<u64>) -> Result<Vec<u8>, Error> {
        let Source::Zip(_, idle, first) = &self.source else {
            return Err(Error::Other("not a zip".into()));
        };
        let taken = idle.lock().unwrap().pop();
        let mut zip = taken.unwrap_or_else(|| first.clone());
        let bytes = zip_entry(&mut zip, index, head);
        idle.lock().unwrap().push(zip);
        bytes
    }

    /// The bytes of a page's file. Blocks: on the disk, and for a page not
    /// unpacked yet on the thread that unpacks it.
    pub fn read(&self, page: usize) -> Result<Vec<u8>, Error> {
        match &self.source {
            Source::Folder(paths) => read_file(&paths[page]),
            Source::Zip(index, ..) => self.zip_entry(index[page], None),
            Source::Rar(path, entries) => rar_page(path, &entries[page]),
            Source::Spool(spool) => spool.0.read(page),
        }
    }
}

/// The first page of the book at `path`, without unpacking more of it than
/// the page needs.
pub fn cover(path: &Path) -> Result<Vec<u8>, Error> {
    if !path.is_dir() {
        match Format::of(path)? {
            Format::Rar => return rar_cover(path),
            Format::Seven => return seven_cover(path),
            Format::Zip => {}
        }
    }
    let book = Book::open(path, Path::new(""))?;
    if book.is_empty() {
        return Err(Error::NoPictures);
    }
    book.read(0)
}
fn rar_cover(path: &Path) -> Result<Vec<u8>, Error> {
    let (_, entries, _) = rar_pages(path)?;
    let first = entries.first().ok_or(Error::NoPictures)?;
    rar_page(path, first)
}
fn seven_cover(path: &Path) -> Result<Vec<u8>, Error> {
    let (_, entries, _) = seven_pages(path)?;
    let first = entries.first().ok_or(Error::NoPictures)?;
    let file = SharedFile::open(path)?;
    let mut reader = sevenz_rust2::ArchiveReader::new(file, sevenz_rust2::Password::empty())?;
    // Read whole, up to the size it is said to have.
    if reader.archive().files.iter().any(|f| f.name == *first && f.size > MAX_PAGE) {
        return Err(Error::TooLarge);
    }
    Ok(reader.read_file(first)?)
}

/// What a book's file says of it, without unpacking anything.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub kind: &'static str,
    pub pages: usize,
    /// Of all its files.
    pub bytes: u64,
}
fn sum(files: &[PathBuf]) -> u64 {
    files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum()
}
/// The size of an archive with its parts, or without them while those cannot
/// be told.
fn volumes_bytes(path: &Path) -> u64 {
    sum(&super::trash::volumes(path).unwrap_or_else(|_| vec![path.to_owned()]))
}
/// How much a book takes, all its files together.
pub fn bytes(path: &Path) -> u64 {
    if !path.is_dir() {
        return volumes_bytes(path);
    }
    match Book::folder(path).map(|b| b.source) {
        Ok(Source::Folder(files)) => sum(&files),
        _ => 0,
    }
}
pub fn facts(path: &Path) -> Result<Facts, Error> {
    if path.is_dir() {
        let book = Book::folder(path)?;
        let Source::Folder(files) = &book.source else {
            return Err(Error::Other("not a folder".into()));
        };
        return Ok(Facts { kind: "画像フォルダ", pages: book.len(), bytes: sum(files) });
    }
    let (kind, pages) = match Format::of(path)? {
        Format::Rar => ("RARアーカイブ", rar_pages(path)?.0.len()),
        Format::Seven => ("7zアーカイブ", seven_pages(path)?.0.len()),
        Format::Zip => ("ZIPアーカイブ", Book::zip(path)?.len()),
    };
    Ok(Facts { kind, pages, bytes: volumes_bytes(path) })
}

fn zip_entry(zip: &mut Zip, index: usize, head: Option<u64>) -> Result<Vec<u8>, Error> {
    let file = zip.by_index(index)?;
    if head.is_none() && file.size() > MAX_PAGE {
        return Err(Error::TooLarge);
    }
    // One more than there may be: it may hold more than it says.
    let limit = head.unwrap_or(MAX_PAGE + 1);
    let mut bytes = Vec::with_capacity(file.size().min(limit).min(64 << 20) as usize);
    file.take(limit).read_to_end(&mut bytes)?;
    if head.is_none() && bytes.len() as u64 > MAX_PAGE {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}
/// A ZIP's names carry no reliable encoding: UTF-8 when they are valid as
/// that, else what Japanese Windows writes.
fn zip_name(raw: &[u8]) -> String {
    let name = match std::str::from_utf8(raw) {
        Ok(name) => name.to_owned(),
        Err(_) => encoding_rs::SHIFT_JIS.decode(raw).0.into_owned(),
    };
    name.replace('\\', "/")
}

/// What [`Book::walk_sizes`] does at a page.
pub enum Walk {
    Take,
    Pass,
    /// Ends the walk.
    Stop,
}
enum Step {
    Skip,
    Read(usize),
    /// Reads this one and ends the walk.
    Last(usize),
    Stop,
}
/// Walks a RAR to the file named `entry`, and reads it.
fn rar_page(path: &Path, entry: &Path) -> Result<Vec<u8>, Error> {
    let mut found = None;
    rar_each(
        path,
        |name| {
            if name == entry { Step::Last(0) } else { Step::Skip }
        },
        |_, bytes| found = Some(bytes),
    )?;
    found.ok_or(Error::Missing)
}
/// Walks a RAR's files in archive order.
fn rar_each(
    path: &Path,
    mut choose: impl FnMut(&Path) -> Step,
    mut take: impl FnMut(usize, Vec<u8>),
) -> Result<(), Error> {
    let mut archive = unrar::Archive::new(path).open_for_processing()?;
    while let Some(header) = archive.read_header()? {
        let step = choose(&header.entry().filename);
        let (page, last) = match step {
            Step::Stop => return Ok(()),
            Step::Skip => {
                archive = header.skip()?;
                continue;
            }
            Step::Read(page) => (page, false),
            Step::Last(page) => (page, true),
        };
        if header.entry().unpacked_size > MAX_PAGE {
            return Err(Error::TooLarge);
        }
        let (bytes, next) = header.read()?;
        take(page, bytes);
        if last {
            return Ok(());
        }
        archive = next;
    }
    Ok(())
}
/// A RAR's pages in reading order: their names, their entries, and whether
/// the archive is solid.
fn rar_pages(path: &Path) -> Result<(Vec<String>, Vec<PathBuf>, bool), Error> {
    let list = unrar::Archive::new(path).open_for_listing()?;
    let solid = list.is_solid();
    let mut pages: Vec<(String, PathBuf)> = vec![];
    for entry in list {
        let entry = entry?;
        let name = entry.filename.to_string_lossy().replace('\\', "/");
        if entry.is_encrypted() {
            return Err(Error::Locked);
        }
        if entry.is_file() && is_picture(&name) {
            pages.push((name, entry.filename));
        }
    }
    pages.sort_by(|a, b| natural::compare(&a.0, &b.0));
    let (names, entries) = pages.into_iter().unzip();
    Ok((names, entries, solid))
}

/// A 7z's pages in reading order: their names, their entries, and whether
/// it needs a password.
fn seven_pages(path: &Path) -> Result<(Vec<String>, Vec<String>, bool), Error> {
    let archive = sevenz_rust2::Archive::open(path)?;
    let aes = sevenz_rust2::EncoderMethod::ID_AES256_SHA256;
    let locked =
        archive.blocks.iter().flat_map(|b| &b.coders).any(|c| c.encoder_method_id() == aes);
    let mut pages: Vec<(String, String)> = archive
        .files
        .iter()
        .filter(|f| f.has_stream && !f.is_directory)
        .map(|f| (f.name.replace('\\', "/"), f.name.clone()))
        .filter(|(n, _)| is_picture(n))
        .collect();
    pages.sort_by(|a, b| natural::compare(&a.0, &b.0));
    let (names, entries) = pages.into_iter().unzip();
    Ok((names, entries, locked))
}
/// Reads until the book is closed: that is an error, so all of the work ends.
struct Until<'a, R> {
    read: R,
    closed: &'a AtomicBool,
}
impl<R: Read> Read for Until<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.closed.load(Ordering::Relaxed) {
            return Err(io::Error::other("closed"));
        }
        self.read.read(buf)
    }
}
/// Walks a 7z's files in archive order. An error of `each` ends the walk.
fn seven_each(
    path: &Path,
    mut each: impl FnMut(&sevenz_rust2::ArchiveEntry, &mut dyn Read) -> io::Result<()>,
) -> Result<(), Error> {
    let file = SharedFile::open(path)?;
    let mut reader = sevenz_rust2::ArchiveReader::new(file, sevenz_rust2::Password::empty())?;
    reader.for_each_entries(|entry, read| {
        each(entry, read)?;
        Ok(true)
    })?;
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    /// A book whose pages are unpacked as they are sent.
    pub fn unpacking(
        spools: &Path,
        pages: usize,
    ) -> (std::sync::mpsc::Sender<(usize, Vec<u8>)>, Book) {
        let (send, sent) = std::sync::mpsc::channel();
        let spool = Spool::start(pages, spools, move |spool| {
            sent.iter().for_each(|(page, bytes): (usize, Vec<u8>)| spool.put(page, &bytes));
            Ok(())
        })
        .unwrap();
        let names = (0..pages).map(|p| format!("{p}.jpg")).collect();
        (
            send,
            Book {
                names,
                source: Source::Spool(SpoolHandle(spool)),
                closed: AtomicBool::new(false),
            },
        )
    }
    pub fn write_zip(path: &Path, files: &[(&[u8], &[u8])]) {
        // Written by hand (stored, no CRC checks skipped): the names' bytes
        // must be exactly those given, whatever their encoding.
        let (mut out, mut central) = (vec![], vec![]);
        for (name, data) in files {
            let at = out.len() as u32;
            let mut crc = !0u32;
            for b in *data {
                crc ^= *b as u32;
                for _ in 0..8 {
                    crc = crc >> 1 ^ if crc & 1 == 1 { 0xEDB88320 } else { 0 };
                }
            }
            let mut common = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
            common.extend((!crc).to_le_bytes());
            common.extend((data.len() as u32).to_le_bytes());
            common.extend((data.len() as u32).to_le_bytes());
            common.extend((name.len() as u16).to_le_bytes());
            common.extend([0, 0]);
            out.extend(b"PK\x03\x04");
            out.extend(&common);
            out.extend(*name);
            out.extend(*data);
            central.extend(b"PK\x01\x02\x14\0");
            central.extend(&common);
            central.extend([0; 10]);
            central.extend(at.to_le_bytes());
            central.extend(*name);
        }
        let (at, len, n) = (out.len() as u32, central.len() as u32, files.len() as u16);
        out.extend(central);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(n.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend(len.to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn zip_pages_are_sorted_and_read_from_many_threads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.cbz");
        let (sjis, _, _) = encoding_rs::SHIFT_JIS.encode("第1話/表紙.jpg");
        write_zip(
            &path,
            &[
                (b"z/10.jpg", b"ten"),
                (b"z/2.jpg", b"two"),
                (b"z/readme.txt", b"no"),
                (b"__MACOSX/z/._2.jpg", b"no"),
                (&sjis, b"cover"),
            ],
        );
        let book = Book::open(&path, dir.path()).unwrap();
        assert_eq!(book.names, ["z/2.jpg", "z/10.jpg", "第1話/表紙.jpg"]);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    assert_eq!(book.read(0).unwrap(), b"two");
                    assert_eq!(book.read(2).unwrap(), b"cover");
                });
            }
        });
        assert_eq!(cover(&path).unwrap(), b"two");
    }
    #[test]
    fn folders_and_extensions() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["2.png", "10.PNG", "x.txt"] {
            File::create(dir.path().join(n)).unwrap().write_all(n.as_bytes()).unwrap();
        }
        let book = Book::open(dir.path(), dir.path()).unwrap();
        assert_eq!(book.names, ["2.png", "10.PNG"]);
        assert_eq!(book.read(1).unwrap(), b"10.PNG");
        assert!(is_archive(Path::new("a.CBR")) && is_book(Path::new("a.part1.rar")));
        assert!(!is_book(Path::new("a.part02.rar")) && !is_archive(Path::new("a.txt")));
    }
    #[test]
    fn seven_zip_unpacks_in_the_background_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let (src, spools) = (dir.path().join("src"), dir.path().join("spools"));
        std::fs::create_dir_all(&src).unwrap();
        for i in 1..=12 {
            std::fs::write(src.join(format!("{i}.jpg")), format!("page {i}")).unwrap();
        }
        let path = dir.path().join("a.cb7");
        let mut w = sevenz_rust2::ArchiveWriter::create(&path).unwrap();
        w.push_source_path(&src, |_| true).unwrap();
        w.finish().unwrap();
        let book = Book::open(&path, &spools).unwrap();
        assert_eq!(book.len(), 12);
        assert_eq!(book.read(11).unwrap(), b"page 12");
        assert_eq!(book.read(0).unwrap(), b"page 1");
        assert_eq!(cover(&path).unwrap(), b"page 1");
        assert!(std::fs::read_dir(&spools).unwrap().next().is_some());
        // What runs beside it does not take it away.
        clear_spools(&spools);
        assert_eq!(book.read(5).unwrap(), b"page 6");
        drop(book);
        for _ in 0..100 {
            if std::fs::read_dir(&spools).unwrap().next().is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the unpacked pages stayed");
    }
    #[test]
    fn a_seven_zip_closed_is_not_unpacked_to_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        for i in 1..=12 {
            std::fs::write(src.join(format!("{i}.jpg")), format!("page {i}")).unwrap();
        }
        // Each file is a block of its own.
        let path = dir.path().join("a.7z");
        let mut w = sevenz_rust2::ArchiveWriter::create(&path).unwrap();
        w.push_source_path(&src, |_| true).unwrap();
        w.finish().unwrap();
        let (closed, mut begun) = (AtomicBool::new(false), 0);
        let done = seven_each(&path, |_, read| {
            begun += 1;
            closed.store(begun == 3, Ordering::Relaxed);
            io::copy(&mut Until { read, closed: &closed }, &mut io::sink()).map(drop)
        });
        assert!(done.is_err());
        assert_eq!(begun, 3);
        // Nor is a file without an end.
        let closed = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                closed.store(true, Ordering::Relaxed)
            });
            let mut endless = Until { read: io::repeat(0), closed: &closed };
            assert!(io::copy(&mut endless, &mut io::sink()).is_err());
        });
    }
    #[test]
    fn an_unpacking_that_panics_ends_the_wait_for_its_pages() {
        let dir = tempfile::tempdir().unwrap();
        let spool = Spool::start(2, dir.path(), |spool| {
            spool.put(0, b"one");
            panic!("a broken archive")
        })
        .unwrap();
        let (send, read) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send([spool.read(1), spool.read(0)]));
        let read = read.recv_timeout(std::time::Duration::from_secs(5)).expect("no longer waiting");
        assert_eq!(read, [Err(Error::Broken), Ok(b"one".to_vec())]);
    }
    #[test]
    fn a_picture_too_large_for_a_page_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        File::create(dir.path().join("1.bmp")).unwrap().set_len(MAX_PAGE + 1).unwrap();
        let book = Book::open(dir.path(), dir.path()).unwrap();
        assert_eq!(book.read(0).unwrap_err(), Error::TooLarge);
        assert_eq!(book.size(0), None);
    }
    #[test]
    fn a_zip_s_page_too_large_is_not_cut_short() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        write_zip(&path, &[(b"1.bmp", b"one"), (b"2.bmp", b"two")]);
        // What the index says of the first.
        let mut bytes = std::fs::read(&path).unwrap();
        let at = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[at + 24..at + 28].copy_from_slice(&(MAX_PAGE as u32 + 1).to_le_bytes());
        std::fs::write(&path, bytes).unwrap();
        let book = Book::open(&path, dir.path()).unwrap();
        assert_eq!(book.read(0).unwrap_err(), Error::TooLarge);
        assert_eq!(cover(&path).unwrap_err(), Error::TooLarge);
        assert_eq!(book.read(1).unwrap(), b"two");
    }
    #[test]
    #[ignore = "writes 512 MB"]
    fn a_seven_zip_s_page_too_large_is_not_cut_short() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.7z");
        let mut w = sevenz_rust2::ArchiveWriter::create(&path).unwrap();
        w.set_content_methods(vec![sevenz_rust2::EncoderMethod::COPY.into()]);
        let entry = sevenz_rust2::ArchiveEntry::new_file;
        w.push_archive_entry(entry("1.bmp"), Some(io::repeat(0).take(MAX_PAGE + 1))).unwrap();
        w.push_archive_entry(entry("2.bmp"), Some(&b"two"[..])).unwrap();
        w.finish().unwrap();
        let book = Book::open(&path, dir.path()).unwrap();
        assert_eq!(book.read(0).unwrap_err(), Error::TooLarge);
        assert_eq!(book.read(1).unwrap(), b"two");
    }
    #[test]
    fn what_earlier_versions_left_unpacked_goes_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let at = |p: &str| dir.path().join(p);
        for p in
            ["12-0/3", ".tmpAb12Cd", "13-0/4", "13-0/notes.txt", "work/3", "2024-夏/1", "a.txt"]
        {
            std::fs::create_dir_all(at(p).parent().unwrap()).unwrap();
            std::fs::write(at(p), "x").unwrap();
        }
        clear_spools(dir.path());
        assert!(!at("12-0").exists() && !at(".tmpAb12Cd").exists() && !at("13-0/4").exists());
        for p in ["13-0/notes.txt", "work/3", "2024-夏/1", "a.txt"] {
            assert!(at(p).exists(), "{p}")
        }
    }
    #[test]
    fn a_zip_with_a_password_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        write_zip(&path, &[(b"1.jpg", b"one"), (b"2.jpg", b"two")]);
        // The flag of each entry, here and in the index.
        let mut bytes = std::fs::read(&path).unwrap();
        for i in 0..bytes.len() - 4 {
            match &bytes[i..i + 4] {
                b"PK\x03\x04" => bytes[i + 6] |= 1,
                b"PK\x01\x02" => bytes[i + 8] |= 1,
                _ => {}
            }
        }
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(Book::open(&path, dir.path()).err(), Some(Error::Locked));
        assert!(cover(&path).is_err());
        assert_eq!(facts(&path).unwrap().pages, 2);
    }
    #[test]
    fn what_asks_for_a_password_is_told_from_what_is_broken() {
        use sevenz_rust2::Error as Seven;
        use unrar::error::{Code, UnrarError, When};
        let rar = |code, when| Error::from(UnrarError { code, when });
        assert_eq!(rar(Code::MissingPassword, When::Read), Error::Locked);
        assert_eq!(rar(Code::BadPassword, When::Process), Error::Locked);
        assert_eq!(rar(Code::UnknownFormat, When::Open), Error::Locked);
        assert!(matches!(rar(Code::UnknownFormat, When::Read), Error::Other(_)));
        assert!(matches!(rar(Code::BadArchive, When::Open), Error::Other(_)));
        let method = |m: &str| Error::from(Seven::UnsupportedCompressionMethod(m.into()));
        assert_eq!(method("AES256_SHA256"), Error::Locked);
        assert!(matches!(method("LZ4"), Error::Other(_)));
        assert_eq!(Error::from(Seven::PasswordRequired), Error::Locked);
        // Its name says nothing of why it does not open.
        let gone = Path::new("no such folder/password.zip");
        assert!(matches!(Book::open(gone, Path::new("")).err(), Some(Error::Other(_))));
    }
    #[test]
    fn broken_archives_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        for (name, bytes) in [
            ("a.zip", &b"PK\x03\x04junk"[..]),
            ("a.rar", b"Rar!junk"),
            ("a.7z", b"7z\xBC\xAF\x27\x1Cjunk"),
            ("e.zip", b""),
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            assert!(Book::open(&path, dir.path()).is_err(), "{name}");
            assert!(cover(&path).is_err(), "{name}");
        }
    }
}
