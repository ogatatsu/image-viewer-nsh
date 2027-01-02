//! Taking books to another folder, or giving them another name. Nothing there is ever written over, and
//! to another drive a book goes as a copy: what it was made from is only
//! deleted once the copy is whole and in its place.
use super::trash::{self, Plan};
use super::{archive, naming};
use std::ffi::OsStr;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_DISK_FULL, ERROR_FILE_EXISTS, ERROR_HANDLE_DISK_FULL,
    ERROR_INVALID_FUNCTION, ERROR_NOT_SAME_DEVICE, ERROR_NOT_SUPPORTED, ERROR_REQUEST_ABORTED,
    HANDLE, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::*;
use windows::core::HSTRING;

/// Why a book stayed where it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Something there has its name.
    Taken,
    /// A folder with more in it than its pictures.
    Mixed,
    /// It is a registered folder itself.
    Registered,
    /// Its drive, or the one it goes to, is not connected.
    Away,
    /// Its files are gone.
    Gone,
    /// Its files changed on the way.
    Changed,
    /// To be taken back, but not what was moved there any more.
    Replaced,
    /// A folder that may be a registered one: which are is not known.
    Unknown,
    Full,
    /// The drive it goes to did not take what was written.
    Unwritten,
    /// Its files could not get their names back: the copy is the book now.
    Stuck,
    /// Files there would pass for parts of it.
    Mingled,
    /// Some of its files went, and could not be brought back.
    Torn,
    /// To be renamed, but a later part of a split RAR.
    Later,
    /// Called off.
    Stopped,
    Other,
}
impl Failure {
    pub fn why(self) -> &'static str {
        match self {
            Self::Taken => "移動先に同じ名前のファイルかフォルダがあります。",
            Self::Mixed => "画像以外のファイルやフォルダも入っている画像フォルダです。",
            Self::Registered => "登録したフォルダそのものは移動できません。",
            Self::Away => "ドライブかフォルダに接続できません。",
            Self::Gone => "元の場所にファイルがありません。",
            Self::Changed => "移動の途中でファイルの中身が変わりました。",
            Self::Replaced => {
                "移動したあとに、ファイルが別のものに置き換わったか、中身が変わりました。"
            }
            Self::Unknown => {
                "設定を読み込めなかったため、登録したフォルダかどうかを確かめられません。アプリを開き直してから、もう一度お試しください。"
            }
            Self::Full => "移動先の空き容量が足りません。",
            Self::Unwritten => "移動先のドライブに正しく書き込めませんでした。",
            Self::Stuck => {
                "元のファイルの名前を戻せなかったため、移動先のコピーを残しました。元の場所にある、名前が「.viewer-part」で終わるファイルは、移動先の本を確かめるまで消さないでください。"
            }
            Self::Mingled => {
                "移動先に、この本のパートと見分けのつかない分割 RAR のファイルがあります。"
            }
            Self::Torn => {
                "一部のファイルだけが移動先へ移り、元に戻せませんでした。本のファイルが元の場所と移動先に分かれています。エクスプローラーでどちらかにまとめてください。"
            }
            Self::Later => "分割 RAR の途中のパートです。最初のパートを選んでください。",
            Self::Stopped => "移動を中止しました。",
            Self::Other => "ほかのアプリで開いているか、移動する権限がない可能性があります。",
        }
    }
    /// The same of a book that kept its name.
    pub fn why_named(self) -> &'static str {
        match self {
            Self::Taken => "同じ場所に、同じ名前のファイルかフォルダがあります。",
            Self::Mixed => "中にほかの本やフォルダも入っている画像フォルダです。",
            Self::Registered => "登録したフォルダそのものの名前は変更できません。",
            Self::Changed => {
                "確認している間にファイルの中身が変わりました。もう一度お試しください。"
            }
            Self::Replaced => {
                "名前を変更したあとに、ファイルが別のものに置き換わったか、中身が変わりました。"
            }
            Self::Mingled => {
                "その名前にすると、同じ場所にある別の分割 RAR のファイルと見分けがつかなくなります。"
            }
            Self::Torn => {
                "一部のファイルだけ名前が変わり、元に戻せませんでした。エクスプローラーで、本のファイルの名前をそろえてください。"
            }
            Self::Other => "ほかのアプリで開いているか、名前を変更する権限がない可能性があります。",
            other => other.why(),
        }
    }
}
type Done<T> = Result<T, Failure>;

/// What a move under way and those who watch it share.
#[derive(Debug, Default)]
pub struct Job {
    stop: AtomicBool,
    bytes: AtomicU64,
}
impl Job {
    /// Calls the rest off. A book whose copy is whole still goes.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed)
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    /// How much was copied.
    pub fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }
}

/// The end of the names of what is not in its place yet, or not any more.
/// The shelf passes over them.
pub const PART: &str = ".viewer-part";
/// Such a name for `path` that nothing has: what is there under one may be
/// all that is left of a book.
fn part(path: &Path) -> PathBuf {
    let named = |n: usize| {
        let mut name = path.as_os_str().to_owned();
        if n > 1 {
            name.push(format!(".{n}"))
        }
        name.push(PART);
        PathBuf::from(name)
    };
    (1..).map(named).find(|p| p.symlink_metadata().is_err()).expect("a free name")
}
/// Every book goes as a copy, with a rest after each file: for tests, which
/// have no second drive.
#[doc(hidden)]
pub static AS_COPY: OnceLock<Duration> = OnceLock::new();

/// A file or folder, and where it goes.
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    from: PathBuf,
    to: PathBuf,
    /// The name of its copy until that is whole.
    copy: PathBuf,
    /// Its own name once the copy is in its place.
    aside: PathBuf,
    /// What the copy is, once made.
    made: Option<Contents>,
}
impl Piece {
    fn new(from: PathBuf, to: PathBuf) -> Self {
        Self { copy: part(&to), aside: part(&from), from, to, made: None }
    }
    /// Whether the copy is in its place as it was made. Not if that cannot be
    /// told.
    fn is_placed(&self) -> bool {
        self.made.is_some() && contents(&self.to).ok() == self.made
    }
    /// Whether what was put aside is what the copy was made from. The times
    /// are not compared: drives keep them more or less exactly.
    fn is_copied(&self) -> bool {
        let plain =
            |c: &Contents| c.iter().map(|(name, len, _)| (name.clone(), *len)).collect::<Vec<_>>();
        self.made.is_some()
            && contents(&self.aside).ok().as_ref().map(plain) == self.made.as_ref().map(plain)
    }
}
/// The files of a folder, or a file by itself without its name: their lengths
/// and when they were changed.
type Contents = Vec<(std::ffi::OsString, u64, Option<std::time::SystemTime>)>;
fn contents(path: &Path) -> std::io::Result<Contents> {
    let about = |name, path: &Path| {
        let meta = std::fs::metadata(path)?;
        Ok((name, meta.len(), meta.modified().ok()))
    };
    if !std::fs::metadata(path)?.is_dir() {
        return Ok(vec![about(Default::default(), path)?]);
    }
    let files = std::fs::read_dir(path)?.map(|e| e.and_then(|e| about(e.file_name(), &e.path())));
    let mut files = files.collect::<std::io::Result<Contents>>()?;
    files.sort();
    Ok(files)
}
/// A book that can go: all that takes long is done.
#[derive(Debug)]
pub struct Ready {
    book: PathBuf,
    plan: Plan,
    registered: Vec<PathBuf>,
    pieces: Vec<Piece>,
    /// Copies of the pieces are there, each under its name for that.
    copied: bool,
}

/// Looks whether `book` can go into the folder `to`, and copies it there
/// when that is on another drive. Blocks.
pub fn prepare(book: &Path, to: &Path, registered: &[PathBuf], job: &Job) -> Done<Ready> {
    prepare_known(book, to, registered, None, job)
}
/// The same for a book that is only to go if it still is what it `was`.
pub fn prepare_known(
    book: &Path,
    to: &Path,
    registered: &[PathBuf],
    was: Option<&Plan>,
    job: &Job,
) -> Done<Ready> {
    if job.stopped() {
        return Err(Failure::Stopped);
    }
    if !to.is_dir() {
        return Err(Failure::Away);
    }
    let plan = look(book, registered)?;
    if plan.keeps_folder {
        return Err(Failure::Mixed);
    }
    if was.is_some_and(|was| *was != plan) {
        return Err(Failure::Replaced);
    }
    let whole = [book.to_owned()];
    let from: &[PathBuf] = if plan.is_folder { &whole } else { &plan.files };
    let pieces: Vec<Piece> =
        from.iter().filter_map(|f| Some(Piece::new(f.clone(), to.join(f.file_name()?)))).collect();
    if pieces.iter().any(|p| p.to.symlink_metadata().is_ok()) {
        return Err(Failure::Taken);
    }
    // Among them it would be another book, and take them along from there.
    if !plan.is_folder {
        match trash::parts_in(book, to) {
            Ok(others) if others.is_empty() => {}
            Ok(_) => return Err(Failure::Mingled),
            Err(trash::Held) => return Err(Failure::Other),
        }
    }
    let mut ready =
        Ready { book: book.into(), plan, registered: registered.into(), pieces, copied: false };
    if AS_COPY.get().is_some() || !same_drive(book.parent().unwrap_or(book), to) {
        ready.copy(job)?
    }
    Ok(ready)
}
/// The files of a book that may go, or why it may not.
fn look(book: &Path, registered: &[PathBuf]) -> Done<Plan> {
    match trash::is_there(book) {
        Ok(true) => {}
        Ok(false) => return Err(Failure::Gone),
        Err(trash::Failure::Away) => return Err(Failure::Away),
        Err(_) => return Err(Failure::Other),
    }
    if registered.iter().any(|r| trash::lower(r) == trash::lower(book)) {
        return Err(Failure::Registered);
    }
    let plan = trash::plan(book, registered);
    if plan.files.is_empty() || plan.unsure { Err(Failure::Other) } else { Ok(plan) }
}
/// Looks whether `book` can be called `name` where it is. The parts of a split
/// RAR keep the ends of their names. `was` as in [`prepare_known`]. Blocks.
pub fn prepare_name(
    book: &Path,
    name: &OsStr,
    registered: &[PathBuf],
    was: Option<&Plan>,
) -> Done<Ready> {
    let folder = book.parent().ok_or(Failure::Other)?;
    let plan = look(book, registered)?;
    if was.is_some_and(|was| *was != plan) {
        return Err(Failure::Replaced);
    }
    let named = |to: PathBuf, from: &Path| Piece::new(from.to_owned(), to);
    let pieces = if plan.is_folder {
        // What else is known by its place would lose it. Other files go along.
        let entries = std::fs::read_dir(book).map_err(|_| Failure::Other)?;
        for entry in entries {
            let entry = entry.map_err(|_| Failure::Other)?;
            let is_folder = entry.file_type().map_err(|_| Failure::Other)?.is_dir();
            if is_folder || archive::is_archive(&entry.path()) {
                return Err(Failure::Mixed);
            }
        }
        vec![named(folder.join(name), book)]
    } else {
        if trash::is_later(book).map_err(|_| Failure::Other)? {
            return Err(Failure::Later);
        }
        let whole = name.to_string_lossy();
        let title = naming::split(&whole, false).0;
        let of = |file: &PathBuf| {
            if file == book {
                return named(folder.join(name), file);
            }
            let own = file.file_name().unwrap_or_default().to_string_lossy();
            named(folder.join(format!("{title}{}", naming::split(&own, false).1)), file)
        };
        plan.files.iter().map(of).collect()
    };
    // Capitals made small, or the other way: what has the name is the book.
    let same = |p: &Piece| trash::lower(&p.from) == trash::lower(&p.to);
    if pieces.iter().any(|p| !same(p) && p.to.symlink_metadata().is_ok()) {
        return Err(Failure::Taken);
    }
    if !plan.is_folder && !pieces.iter().any(same) {
        match trash::parts_as(book, name, folder) {
            Ok(others) if others.is_empty() => {}
            Ok(_) => return Err(Failure::Mingled),
            Err(trash::Held) => return Err(Failure::Other),
        }
    }
    Ok(Ready { book: book.into(), plan, registered: registered.into(), pieces, copied: false })
}

impl Ready {
    /// Where its files, or its folder, go.
    pub fn places(&self) -> Vec<PathBuf> {
        self.pieces.iter().map(|p| p.to.clone()).collect()
    }
    /// Puts the book in its new place and says where that is. No reader has
    /// it open by now. Blocks.
    pub fn finish(mut self, job: &Job) -> Done<PathBuf> {
        if !self.copied {
            match insist(|| self.rename()) {
                // The drives only looked the same.
                Err(Error::OtherDrive) if self.pieces[0].to.parent() != self.book.parent() => {
                    self.copy(job)?
                }
                other => other?,
            }
        }
        if self.copied {
            self.replace()?
        }
        Ok(self.pieces[0].to.clone())
    }
    /// Whether the book is still the one that was looked at.
    fn check(&self) -> Done<()> {
        let now = trash::plan(&self.book, &self.registered);
        match now == self.plan {
            true => Ok(()),
            false if now.unsure => Err(Failure::Other),
            false => Err(Failure::Changed),
        }
    }
    fn rename(&self) -> Result<(), Error> {
        self.check()?;
        all_or_none(&self.pieces, |p| rename(&p.from, &p.to), |p| rename(&p.to, &p.from))
    }
    fn copy(&mut self, job: &Job) -> Done<()> {
        let copy = if self.plan.is_folder { copy_folder } else { copy };
        for piece in &mut self.pieces {
            let done = copy(&piece.from, &piece.copy, job).and_then(|()| {
                piece.made = Some(contents(&piece.copy).map_err(|_| {
                    clear(&piece.copy);
                    Failure::Unwritten
                })?);
                if job.stopped() { Err(Failure::Stopped) } else { Ok(()) }
            });
            if let Err(e) = done {
                self.clear_parts();
                return Err(e);
            }
        }
        self.copied = true;
        Ok(())
    }
    /// Deletes the copies that were made, and nothing else.
    fn clear_parts(&self) {
        self.pieces.iter().filter(|p| p.made.is_some()).for_each(|p| clear(&p.copy))
    }
    /// The copies take the place of the book. Cut short at any point, there
    /// is one whole book at least.
    fn replace(&self) -> Done<()> {
        let placed = self.check().map_err(Error::from).and_then(|()| {
            all_or_none(&self.pieces, |p| rename(&p.copy, &p.to), |p| rename(&p.to, &p.copy))
        });
        if let Err(e) = placed {
            self.clear_parts();
            // Those that kept their place are copies too: the book is whole.
            self.pieces.iter().filter(|p| p.is_placed()).for_each(|p| clear(&p.to));
            return Err(e.reason());
        }
        // Out of the way under another name first: that cannot be done to
        // one in use, which then stays whole.
        let aside = insist(|| {
            self.check()?;
            all_or_none(&self.pieces, |p| rename(&p.from, &p.aside), |p| rename(&p.aside, &p.from))
        })
        // What is still aside is put back below.
        .map_err(Error::reason)
        .and_then(|()| {
            // Something may have come into the folder at the last moment, or
            // the copy be gone, with its drive or by itself.
            let whole = self.pieces.iter().all(|p| p.is_copied() && p.is_placed());
            if whole { Ok(()) } else { Err(Failure::Changed) }
        });
        if let Err(e) = aside {
            return Err(self.take_back(e));
        }
        self.pieces.iter().for_each(|p| clear(&p.aside));
        Ok(())
    }
    /// The book stays where it was, for `why`. The copies only go once all of
    /// it has its own names again: until then they are the one whole book.
    fn take_back(&self, why: Failure) -> Failure {
        let there = |p: &Path| p.symlink_metadata().is_ok();
        let back = |p: &Piece| {
            // Not seen under either name it may be on a drive that is away.
            if there(&p.from) && !there(&p.aside) { Ok(()) } else { rename(&p.aside, &p.from) }
        };
        // Each is tried, whatever became of the others.
        let stuck = self.pieces.iter().filter(|p| insist(|| back(p)).is_err()).count();
        if stuck > 0 {
            log::warn!("{stuck} of {} not put back", self.book.display());
            return Failure::Stuck;
        }
        // What others put there, or changed, is not a copy to delete.
        self.pieces.iter().filter(|p| p.is_placed()).for_each(|p| clear(&p.to));
        why
    }
}

/// How much a move of these copies: nothing of a book that stays on its
/// drive. Blocks.
pub fn weigh(books: &[(PathBuf, PathBuf)]) -> u64 {
    let far = |(book, to): &&(PathBuf, PathBuf)| {
        AS_COPY.get().is_some() || !same_drive(book.parent().unwrap_or(book), to)
    };
    books.iter().filter(far).map(|(book, _)| super::archive::bytes(book)).sum()
}

/// What the system says of a step, before it is put as a [`Failure`].
#[derive(Debug)]
pub(super) enum Error {
    OtherDrive,
    /// In use, or not allowed: the one may pass.
    Refused,
    For(Failure),
    /// Stopped halfway for this, and what was done could not be undone.
    Torn(Failure),
}
impl Error {
    /// Why the step was not done, whatever became of those before it.
    fn reason(self) -> Failure {
        match self {
            Self::Torn(why) => why,
            other => other.into(),
        }
    }
}
impl From<Failure> for Error {
    fn from(f: Failure) -> Self {
        Self::For(f)
    }
}
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        match e {
            Error::For(f) => f,
            Error::Torn(_) => Self::Torn,
            _ => Self::Other,
        }
    }
}
impl From<windows::core::Error> for Error {
    fn from(e: windows::core::Error) -> Self {
        let is = |known: WIN32_ERROR| e.code() == known.to_hresult();
        if is(ERROR_NOT_SAME_DEVICE) {
            Self::OtherDrive
        } else if is(ERROR_ALREADY_EXISTS) || is(ERROR_FILE_EXISTS) {
            Self::For(Failure::Taken)
        } else if is(ERROR_DISK_FULL) || is(ERROR_HANDLE_DISK_FULL) {
            Self::For(Failure::Full)
        } else if is(ERROR_REQUEST_ABORTED) {
            Self::For(Failure::Stopped)
        } else {
            Self::Refused
        }
    }
}
/// Tries again for a while: a page may still be being read, or a cover made.
pub(super) fn insist(step: impl Fn() -> Result<(), Error>) -> Result<(), Error> {
    let mut last = Ok(());
    for wait in [0, 100, 300, 1000, 2000] {
        std::thread::sleep(Duration::from_millis(wait));
        last = step();
        if !matches!(last, Err(Error::Refused)) {
            break;
        }
    }
    last
}
/// Does a step for each piece, or for none: those done are undone, or it is
/// [`Error::Torn`].
pub(super) fn all_or_none<T: std::fmt::Debug>(
    pieces: &[T],
    step: impl Fn(&T) -> Result<(), Error>,
    back: impl Fn(&T) -> Result<(), Error>,
) -> Result<(), Error> {
    for (i, piece) in pieces.iter().enumerate() {
        if let Err(e) = step(piece) {
            let mut torn = false;
            for done in pieces[..i].iter().rev() {
                if let Err(e) = insist(|| back(done)) {
                    log::warn!("not put back: {done:?}: {e:?}");
                    torn = true
                }
            }
            return Err(if torn { Error::Torn(e.reason()) } else { e });
        }
    }
    Ok(())
}

/// A path as the system takes it however long it is.
fn wide(path: &Path) -> HSTRING {
    let text = path.as_os_str();
    let plain = text.to_string_lossy();
    if text.len() < 240 || plain.starts_with(r"\\?\") {
        return HSTRING::from(text);
    }
    let mut long = std::ffi::OsString::new();
    match plain.strip_prefix(r"\\") {
        Some(share) => {
            long.push(r"\\?\UNC\");
            long.push(share)
        }
        None => {
            long.push(r"\\?\");
            long.push(text)
        }
    }
    HSTRING::from(long.as_os_str())
}
/// Unlike the standard library's, never over what is there.
pub(super) fn rename(from: &Path, to: &Path) -> Result<(), Error> {
    // SAFETY: both are strings that outlive the call.
    unsafe { MoveFileExW(&wide(from), &wide(to), MOVE_FILE_FLAGS(0)) }.map_err(|e| {
        log::info!("{} to {}: {e}", from.display(), to.display());
        e.into()
    })
}
/// The number of the drive a folder is on, through any links to it.
fn drive(folder: &Path) -> Option<u32> {
    use std::os::windows::io::AsRawHandle;
    let folder = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(folder)
        .ok()?;
    let mut about = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open, and `about` a structure of this frame.
    unsafe { GetFileInformationByHandle(HANDLE(folder.as_raw_handle()), &mut about) }.ok()?;
    Some(about.dwVolumeSerialNumber)
}
fn same_drive(a: &Path, b: &Path) -> bool {
    drive(a).is_some_and(|a| Some(a) == drive(b))
}

unsafe extern "system" fn progress(
    _: i64,
    copied: i64,
    _: i64,
    _: i64,
    _: u32,
    _: LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _: HANDLE,
    _: HANDLE,
    data: *const core::ffi::c_void,
) -> COPYPROGRESSROUTINE_PROGRESS {
    // SAFETY: `copy` passes this, and waits for the last call.
    let (job, before) = unsafe { &*data.cast::<(&Job, u64)>() };
    job.bytes.store(before + copied as u64, Ordering::Relaxed);
    if job.stopped() { PROGRESS_CANCEL } else { PROGRESS_CONTINUE }
}
/// Copies a file with its times, to a name nothing has. If it fails or is
/// called off, nothing of it is left.
fn copy(from: &Path, to: &Path, job: &Job) -> Done<()> {
    if job.stopped() {
        return Err(Failure::Stopped);
    }
    let watch = (job, job.bytes());
    // SAFETY: the strings and `watch` outlive the call, the only one that
    // uses them.
    let done = unsafe {
        CopyFileExW(
            &wide(from),
            &wide(to),
            Some(progress),
            Some((&raw const watch).cast()),
            None,
            COPY_FILE_FAIL_IF_EXISTS,
        )
    };
    done.map_err(|e| {
        log::info!("copying {}: {e}", from.display());
        Failure::from(Error::from(e))
    })?;
    // On the disk before what it was made from goes. One that is read-only
    // cannot be asked for that.
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(to)
        && let Err(e) = synced(file.sync_all())
    {
        log::warn!("writing {}: {e}", to.display());
        drop(file);
        clear(to);
        return Err(Failure::Unwritten);
    }
    if let Some(rest) = AS_COPY.get() {
        std::thread::sleep(*rest)
    }
    let len = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    if len(from) == len(to) {
        return Ok(());
    }
    clear(to);
    Err(Failure::Changed)
}
/// Whether a file is on its disk, as far as the drive can tell: some shares do
/// not know the question, which says nothing of the file.
fn synced(answer: std::io::Result<()>) -> std::io::Result<()> {
    let unknown = [ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED].map(|e| Some(e.0 as i32));
    answer.or_else(|e| if unknown.contains(&e.raw_os_error()) { Ok(()) } else { Err(e) })
}
/// The same for a folder that holds files alone, as the plan of its book says.
fn copy_folder(from: &Path, to: &Path, job: &Job) -> Done<()> {
    let other = |e: std::io::Error| {
        log::info!("copying {}: {e}", from.display());
        Failure::Other
    };
    std::fs::create_dir(to).map_err(other)?;
    let files = || -> Done<()> {
        for entry in std::fs::read_dir(from).map_err(other)? {
            let entry = entry.map_err(other)?;
            copy(&entry.path(), &to.join(entry.file_name()), job)?
        }
        Ok(())
    };
    files().inspect_err(|_| clear(to))?;
    // The shelf's order by date goes by the folder's own.
    if let Ok(time) = std::fs::metadata(from).and_then(|m| m.modified()) {
        let folder = std::fs::OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(to);
        let _ = folder.and_then(|f| f.set_times(std::fs::FileTimes::new().set_modified(time)));
    }
    Ok(())
}
/// Deletes a copy, or what a copy was made of.
fn clear(path: &Path) {
    let Ok(meta) = path.symlink_metadata() else { return };
    let remove =
        || if meta.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
    let mut done = remove();
    if done.is_err() {
        // One that is read-only.
        let files = if meta.is_dir() {
            std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect()
        } else {
            vec![path.to_owned()]
        };
        for file in files {
            if let Ok(meta) = std::fs::metadata(&file)
                && meta.file_attributes() & FILE_ATTRIBUTE_READONLY.0 != 0
            {
                let mut open = meta.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                open.set_readonly(false);
                let _ = std::fs::set_permissions(&file, open);
            }
        }
        done = remove()
    }
    if let Err(e) = done {
        log::warn!("left behind: {}: {e}", path.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Places {
        _dir: tempfile::TempDir,
        from: PathBuf,
        to: PathBuf,
    }
    fn places() -> Places {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("元"), dir.path().join("先"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        Places { from, to, _dir: dir }
    }
    fn folder(at: &Path, files: &[&str]) {
        std::fs::create_dir_all(at).unwrap();
        files.iter().for_each(|f| std::fs::write(at.join(f), f).unwrap())
    }
    /// Moves it by its new name, or as to another drive.
    fn go(book: &Path, to: &Path, copy: bool) -> Done<PathBuf> {
        let job = Job::default();
        let mut ready = prepare(book, to, &[to.to_owned()], &job)?;
        assert!(!ready.copied);
        if copy {
            ready.copy(&job)?
        }
        ready.finish(&job)
    }
    fn listed(at: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(at).unwrap().map(|e| e.unwrap().file_name());
        let mut names: Vec<_> = entries.map(|n| n.to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn files_and_folders_go_with_their_times() {
        for copy in [false, true] {
            let p = places();
            let old = std::time::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
            let book = p.from.join("本 1.zip");
            std::fs::write(&book, "zip").unwrap();
            std::fs::File::options()
                .write(true)
                .open(&book)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(old))
                .unwrap();
            let pictures = p.from.join("画像");
            folder(&pictures, &["1.jpg", "2.png", "Thumbs.db"]);
            let time = std::fs::metadata(&pictures).unwrap().modified().unwrap();
            // One that is read-only goes too.
            let lock = |file: PathBuf, on| {
                let mut p = std::fs::metadata(&file).unwrap().permissions();
                p.set_readonly(on);
                std::fs::set_permissions(file, p).unwrap()
            };
            lock(pictures.join("1.jpg"), true);
            assert_eq!(go(&book, &p.to, copy), Ok(p.to.join("本 1.zip")));
            assert_eq!(go(&pictures, &p.to, copy), Ok(p.to.join("画像")));
            assert_eq!(listed(&p.from), Vec::<String>::new(), "{copy}");
            assert_eq!(listed(&p.to), ["本 1.zip", "画像"]);
            assert_eq!(listed(&p.to.join("画像")), ["1.jpg", "2.png", "Thumbs.db"]);
            assert_eq!(std::fs::read_to_string(p.to.join("本 1.zip")).unwrap(), "zip");
            let modified = |f: &str| std::fs::metadata(p.to.join(f)).unwrap().modified().unwrap();
            assert_eq!(modified("本 1.zip"), old);
            assert_eq!(modified("画像"), time);
            lock(p.to.join("画像/1.jpg"), false);
        }
    }
    #[test]
    fn nothing_is_written_over() {
        for copy in [false, true] {
            let p = places();
            let book = p.from.join("本.zip");
            std::fs::write(&book, "new").unwrap();
            std::fs::write(p.to.join("本.ZIP"), "old").unwrap();
            assert_eq!(go(&book, &p.to, copy), Err(Failure::Taken));
            // One that comes there only after the look.
            std::fs::remove_file(p.to.join("本.ZIP")).unwrap();
            let job = Job::default();
            let mut ready = prepare(&book, &p.to, &[], &job).unwrap();
            if copy {
                ready.copy(&job).unwrap()
            }
            std::fs::write(p.to.join("本.zip"), "old").unwrap();
            assert_eq!(ready.finish(&job), Err(Failure::Taken));
            assert_eq!(std::fs::read_to_string(&book).unwrap(), "new");
            assert_eq!(std::fs::read_to_string(p.to.join("本.zip")).unwrap(), "old");
            assert_eq!(listed(&p.to), ["本.zip"]);
        }
    }
    #[test]
    fn a_folder_with_more_than_pictures_stays() {
        let p = places();
        folder(&p.from.join("a"), &["1.jpg", "メモ.txt"]);
        folder(&p.from.join("b"), &["1.jpg"]);
        folder(&p.from.join("b/別の本"), &["1.jpg"]);
        for name in ["a", "b"] {
            assert_eq!(go(&p.from.join(name), &p.to, false), Err(Failure::Mixed));
        }
        // Nor does one that is registered.
        folder(&p.from.join("c"), &["1.jpg"]);
        let c = p.from.join("c");
        let refused = prepare(&c, &p.to, std::slice::from_ref(&c), &Job::default());
        assert_eq!(refused.err(), Some(Failure::Registered));
        assert_eq!(
            prepare(&p.from.join("d"), &p.to, &[], &Job::default()).err(),
            Some(Failure::Gone)
        );
        assert_eq!(
            prepare(&c, &p.to.join("無い"), &[], &Job::default()).err(),
            Some(Failure::Away)
        );
        assert_eq!(listed(&p.to), Vec::<String>::new());
    }
    #[test]
    fn what_changes_on_the_way_stays() {
        for copy in [false, true] {
            let p = places();
            let book = p.from.join("画像");
            folder(&book, &["1.jpg", "2.jpg"]);
            let job = Job::default();
            let mut ready = prepare(&book, &p.to, &[], &job).unwrap();
            if copy {
                ready.copy(&job).unwrap()
            }
            std::fs::write(book.join("3.jpg"), "3").unwrap();
            assert_eq!(ready.finish(&job), Err(Failure::Changed));
            assert_eq!(listed(&book), ["1.jpg", "2.jpg", "3.jpg"]);
            assert_eq!(listed(&p.to), Vec::<String>::new());
        }
    }
    #[test]
    fn called_off_it_leaves_no_copy() {
        let p = places();
        let book = p.from.join("本.zip");
        std::fs::write(&book, "zip").unwrap();
        let job = Job::default();
        let mut ready = prepare(&book, &p.to, &[], &job).unwrap();
        job.stop();
        assert_eq!(ready.copy(&job), Err(Failure::Stopped));
        assert_eq!(prepare(&book, &p.to, &[], &job).err(), Some(Failure::Stopped));
        assert_eq!((listed(&p.from), listed(&p.to)), (vec!["本.zip".to_owned()], vec![]));
    }
    #[test]
    fn one_in_use_stays_whole() {
        for copy in [false, true] {
            let p = places();
            let book = p.from.join("本.zip");
            std::fs::write(&book, "zip").unwrap();
            // Others may read it, but not take it away.
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ.0)
                .open(&book)
                .unwrap();
            assert_eq!(go(&book, &p.to, copy), Err(Failure::Other));
            drop(held);
            assert_eq!(listed(&p.from), ["本.zip"]);
            assert_eq!(listed(&p.to), Vec::<String>::new());
            assert!(go(&book, &p.to, copy).is_ok());
        }
    }
    /// As it is once the copy is in its place and the book out of the way.
    fn swapped(p: &Places, book: &Path) -> Ready {
        let job = Job::default();
        let mut ready = prepare(book, &p.to, &[], &job).unwrap();
        ready.copy(&job).unwrap();
        let piece = &ready.pieces[0];
        assert!(
            rename(&piece.copy, &piece.to).is_ok() && rename(&piece.from, &piece.aside).is_ok()
        );
        assert!(piece.is_placed() && piece.is_copied());
        ready
    }
    #[test]
    fn what_an_earlier_move_left_stays() {
        for folders in [false, true] {
            let p = places();
            let book = p.from.join("本");
            let left = [p.from.join("本.viewer-part"), p.to.join("本.viewer-part")];
            if folders {
                folder(&book, &["1.jpg"]);
                left.iter().for_each(|l| folder(l, &["旧.jpg"]))
            } else {
                std::fs::write(&book, "new").unwrap();
                left.iter().for_each(|l| std::fs::write(l, "old").unwrap())
            }
            assert!(go(&book, &p.to, true).is_ok());
            assert_eq!(listed(&p.from), ["本.viewer-part"]);
            assert_eq!(listed(&p.to), ["本", "本.viewer-part"]);
            // Nor does it go with a move that is called off.
            let job = Job::default();
            let mut ready = prepare(&p.to.join("本"), &p.from, &[], &job).unwrap();
            job.stop();
            assert_eq!(ready.copy(&job), Err(Failure::Stopped));
            assert_eq!(listed(&p.from), ["本.viewer-part"]);
            for l in left {
                assert!(if folders {
                    l.join("旧.jpg").exists()
                } else {
                    std::fs::read(l).unwrap() == b"old"
                })
            }
        }
    }
    #[test]
    fn a_book_whose_copy_is_gone_or_another_is_not_deleted() {
        for folders in [false, true] {
            let p = places();
            let book = p.from.join("本");
            if folders {
                folder(&book, &["1.jpg"])
            } else {
                std::fs::write(&book, "zip").unwrap()
            }
            let ready = swapped(&p, &book);
            let to = ready.pieces[0].to.clone();
            let file = if folders { to.join("1.jpg") } else { to.clone() };
            // Others put something else there: it is not theirs to lose.
            std::fs::write(&file, "another").unwrap();
            assert!(!ready.pieces[0].is_placed());
            assert_eq!(ready.take_back(Failure::Changed), Failure::Changed);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "another");
            assert_eq!(listed(&p.from), ["本"]);
            clear(&to);
            assert!(!ready.pieces[0].is_placed());
        }
    }
    #[test]
    fn a_book_goes_back_only_if_it_is_the_one_that_came() {
        for copy in [false, true] {
            let p = places();
            let book = p.from.join("本.zip");
            std::fs::write(&book, "zip").unwrap();
            let there = go(&book, &p.to, copy).unwrap();
            let was = trash::plan(&there, &[]);
            let back = || prepare_known(&there, &p.from, &[], Some(&was), &Job::default());
            assert!(back().is_ok());
            std::fs::remove_file(&there).unwrap();
            std::fs::write(&there, "another").unwrap();
            assert_eq!(back().err(), Some(Failure::Replaced));
        }
    }
    #[test]
    fn a_copy_stays_until_the_book_has_its_name_again() {
        let p = places();
        let book = p.from.join("本.zip");
        std::fs::write(&book, "zip").unwrap();
        let ready = swapped(&p, &book);
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(&ready.pieces[0].aside)
            .unwrap();
        assert_eq!(ready.take_back(Failure::Changed), Failure::Stuck);
        assert_eq!(listed(&p.to), ["本.zip"]);
        drop(held);
        assert_eq!(ready.take_back(Failure::Changed), Failure::Changed);
        assert_eq!((listed(&p.from), listed(&p.to)), (vec!["本.zip".to_owned()], vec![]));
    }
    #[test]
    fn a_write_the_drive_refuses_is_a_failure() {
        let answer =
            |code: WIN32_ERROR| synced(Err(std::io::Error::from_raw_os_error(code.0 as i32)));
        assert!(answer(ERROR_DISK_FULL).is_err());
        assert!(answer(windows::Win32::Foundation::ERROR_IO_DEVICE).is_err());
        assert!(answer(ERROR_INVALID_FUNCTION).is_ok() && synced(Ok(())).is_ok());
    }
    #[test]
    fn the_pieces_of_a_split_book_go_together_or_not_at_all() {
        let p = places();
        let pieces: Vec<Piece> = ["a", "b"]
            .map(|n| {
                std::fs::write(p.from.join(n), n).unwrap();
                Piece::new(p.from.join(n), p.to.join(n))
            })
            .into();
        std::fs::write(p.to.join("b"), "old").unwrap();
        let go = || all_or_none(&pieces, |p| rename(&p.from, &p.to), |p| rename(&p.to, &p.from));
        assert!(matches!(go(), Err(Error::For(Failure::Taken))));
        assert_eq!(
            (listed(&p.from), listed(&p.to)),
            (vec!["a".into(), "b".into()], vec!["b".to_owned()])
        );
        std::fs::remove_file(p.to.join("b")).unwrap();
        assert!(go().is_ok());
        assert_eq!(listed(&p.from), Vec::<String>::new());
    }
    #[test]
    fn a_split_book_that_could_not_be_put_back_is_told_apart() {
        let p = places();
        let pieces = ["a", "b"].map(|n| {
            std::fs::write(p.from.join(n), n).unwrap();
            Piece::new(p.from.join(n), p.to.join(n))
        });
        let step = |piece: &Piece| {
            // As the second is refused, another takes the name of the first.
            if piece.from.ends_with("b") {
                std::fs::write(p.from.join("a"), "another").unwrap();
                return Err(Error::For(Failure::Full));
            }
            rename(&piece.from, &piece.to)
        };
        let e = all_or_none(&pieces, step, |p| rename(&p.to, &p.from)).unwrap_err();
        assert!(matches!(e, Error::Torn(Failure::Full)), "{e:?}");
        assert_eq!(Failure::from(e), Failure::Torn);
        // Neither is lost.
        assert_eq!(std::fs::read(p.from.join("a")).unwrap(), b"another");
        assert_eq!(std::fs::read(p.to.join("a")).unwrap(), b"a");
    }
    #[test]
    fn a_split_book_does_not_go_among_parts_like_its_own() {
        use trash::tests::rar;
        for copy in [false, true] {
            let p = places();
            for (name, part) in [("x.part1.rar", 0), ("x.part2.rar", 1), ("y.rar", 0), ("y.r00", 1)]
            {
                std::fs::write(p.from.join(name), rar(Some(part))).unwrap();
            }
            for (name, part) in [("x.part3.rar", 2), ("y.r05", 6)] {
                std::fs::write(p.to.join(name), rar(Some(part))).unwrap();
            }
            for name in ["x.part1.rar", "y.rar"] {
                assert_eq!(go(&p.from.join(name), &p.to, copy), Err(Failure::Mingled));
            }
            assert_eq!(listed(&p.from).len(), 4);
            // What only has such a name is no part.
            std::fs::write(p.to.join("x.part3.rar"), rar(None)).unwrap();
            assert!(go(&p.from.join("x.part1.rar"), &p.to, copy).is_ok());
        }
    }
    #[test]
    fn a_part_that_came_later_is_not_taken_back_with_the_book() {
        use trash::tests::rar;
        let p = places();
        for (name, part) in [("x.part1.rar", 0), ("x.part2.rar", 1)] {
            std::fs::write(p.from.join(name), rar(Some(part))).unwrap();
        }
        let job = Job::default();
        let ready = prepare(&p.from.join("x.part1.rar"), &p.to, &[], &job).unwrap();
        let places = ready.places();
        std::fs::write(p.to.join("x.part3.rar"), rar(Some(2))).unwrap();
        let there = ready.finish(&job).unwrap();
        let was = trash::plan(&there, &[]).of(&places);
        assert_eq!(was.files.len(), 2);
        let back = || prepare_known(&there, &p.from, &[], Some(&was), &job);
        assert_eq!(back().err(), Some(Failure::Replaced));
        std::fs::remove_file(p.to.join("x.part3.rar")).unwrap();
        assert!(back().is_ok());
    }
    fn call(book: &Path, name: &str) -> Done<PathBuf> {
        prepare_name(book, OsStr::new(name), &[], None)?.finish(&Job::default())
    }
    #[test]
    fn a_book_gets_another_name_but_not_that_of_another() {
        let p = places();
        std::fs::create_dir(p.from.join("絵")).unwrap();
        for f in ["本.zip", "別.zip", "絵/1.jpg", "絵/メモ.txt"] {
            std::fs::write(p.from.join(f), f).unwrap();
        }
        assert_eq!(call(&p.from.join("本.zip"), "別.ZIP"), Err(Failure::Taken));
        assert_eq!(call(&p.from.join("ない.zip"), "b.zip"), Err(Failure::Gone));
        assert_eq!(call(&p.from.join("本.zip"), "abc.zip"), Ok(p.from.join("abc.zip")));
        // Only its capitals.
        assert_eq!(call(&p.from.join("abc.zip"), "ABC.zip"), Ok(p.from.join("ABC.zip")));
        assert!(listed(&p.from).contains(&"ABC.zip".to_owned()));
        assert_eq!(std::fs::read(p.from.join("別.zip")).unwrap(), "別.zip".as_bytes());
        // A folder goes with what else is in it, but not with other books.
        assert_eq!(call(&p.from.join("絵"), "画"), Ok(p.from.join("画")));
        assert!(p.from.join("画/メモ.txt").exists() && !p.from.join("絵").exists());
        std::fs::write(p.from.join("画/中.zip"), "zip").unwrap();
        assert_eq!(call(&p.from.join("画"), "絵"), Err(Failure::Mixed));
        let own = [p.from.join("画")];
        assert_eq!(
            prepare_name(&own[0], OsStr::new("絵"), &own, None).err(),
            Some(Failure::Registered)
        );
    }
    #[test]
    fn the_parts_of_a_split_book_are_named_together() {
        use trash::tests::rar;
        let p = places();
        for (name, part) in
            [("x.part1.rar", 0), ("x.part2.rar", 1), ("y.rar", 0), ("y.r00", 1), ("z.part3.rar", 2)]
        {
            std::fs::write(p.from.join(name), rar(Some(part))).unwrap();
        }
        let first = p.from.join("x.part1.rar");
        assert_eq!(call(&first, "z.part1.rar"), Err(Failure::Mingled));
        assert_eq!(call(&p.from.join("x.part2.rar"), "a.part2.rar"), Err(Failure::Later));
        assert_eq!(call(&p.from.join("y.r00"), "a.r00"), Err(Failure::Later));
        assert_eq!(call(&first, "本.part1.rar"), Ok(p.from.join("本.part1.rar")));
        assert_eq!(call(&p.from.join("y.rar"), "Y.rar"), Ok(p.from.join("Y.rar")));
        // One of them in use: all keep their names.
        let locked = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(p.from.join("Y.r00"))
            .unwrap();
        assert_eq!(call(&p.from.join("Y.rar"), "b.rar"), Err(Failure::Other));
        drop(locked);
        let mut names = listed(&p.from);
        names.sort();
        assert_eq!(names, ["Y.r00", "Y.rar", "z.part3.rar", "本.part1.rar", "本.part2.rar"]);
    }
    #[test]
    fn paths_of_any_length_go() {
        let p = places();
        let deep = p.to.join("長".repeat(120)).join("い".repeat(120));
        std::fs::create_dir_all(&deep).unwrap();
        for copy in [false, true] {
            let book = p.from.join(format!("本{copy}.zip"));
            std::fs::write(&book, "zip").unwrap();
            assert!(go(&book, &deep, copy).is_ok_and(|to| to.exists()));
        }
    }
}
