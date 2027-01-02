//! Taking books off the disk: into the Recycle Bin or not at all, and back.
use super::archive::{self, volume};
use super::moving::{self, Error};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

/// What goes when a book is deleted.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub book: PathBuf,
    /// The archive with its parts, or the pictures of a folder.
    pub files: Vec<PathBuf>,
    pub is_folder: bool,
    /// The book is a folder that stays, for what else is in it.
    pub keeps_folder: bool,
    /// Which files are the book's could not be told: none of them may go, or
    /// it would be torn apart.
    pub unsure: bool,
    /// What the files were, to tell others put in their place since.
    seen: HashMap<PathBuf, Stamp>,
}
/// Its length and when it was changed and made.
type Stamp = (u64, Option<SystemTime>, Option<SystemTime>);
fn stamp(file: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(file).ok()?;
    Some((meta.len(), meta.modified().ok(), meta.created().ok()))
}
impl Plan {
    fn new(book: &Path, files: Vec<PathBuf>, is_folder: bool, keeps_folder: bool) -> Self {
        let seen = files.iter().filter_map(|f| Some((f.clone(), stamp(f)?))).collect();
        Self { book: book.into(), files, is_folder, keeps_folder, unsure: false, seen }
    }
    /// The same with none but those of `files`, for a book that is no folder.
    pub fn of(mut self, files: &[PathBuf]) -> Self {
        if !self.is_folder {
            self.files.retain(|f| files.contains(f));
            self.seen.retain(|f, _| files.contains(f))
        }
        self
    }
    /// Whether a file is not the one that was asked about.
    fn is_changed(&self) -> bool {
        self.files.iter().any(|f| stamp(f).is_some_and(|now| self.seen.get(f) != Some(&now)))
    }
    /// How many pictures go, of a folder.
    pub fn pictures(&self) -> Option<usize> {
        self.is_folder.then_some(self.files.len())
    }
    /// What to hand to the bin now. A folder goes whole unless something came
    /// into it since the plan was made, which nobody was asked about.
    fn targets(&self) -> Vec<PathBuf> {
        let known = |entry: std::io::Result<std::fs::DirEntry>| {
            entry.is_ok_and(|e| {
                let file = e.file_type().is_ok_and(|t| t.is_file());
                file && (is_litter(&e.file_name().to_string_lossy())
                    || self.files.contains(&e.path()))
            })
        };
        let whole = self.is_folder
            && !self.keeps_folder
            && std::fs::read_dir(&self.book).is_ok_and(|mut entries| entries.all(known));
        if whole { vec![self.book.clone()] } else { self.files.clone() }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Failure {
    /// Its drive has no Recycle Bin, so it would have been gone for good.
    NoBin,
    /// Its drive is not connected.
    Away,
    /// Its files were replaced after the question.
    Changed,
    /// Some of its files are in the bin, and could not be brought back.
    Torn,
    Other,
}
impl Failure {
    pub fn why(self) -> &'static str {
        match self {
            Self::NoBin => {
                "ごみ箱を使えないドライブにあるため、完全に消えてしまわないよう削除を中止しました。"
            }
            Self::Away => {
                "ドライブがつながっていません。つなぎ直してから、もう一度お試しください。"
            }
            Self::Changed => {
                "確認している間にファイルの中身が変わったため、削除を中止しました。もう一度お試しください。"
            }
            Self::Torn => {
                "一部のファイルだけがごみ箱へ移り、元に戻せませんでした。Windowsのごみ箱から元に戻してください。"
            }
            Self::Other => "ほかのアプリで開いているか、削除する権限がない可能性があります。",
        }
    }
}

/// The files of a deleted book: where each was, and where it is in the bin.
/// None if that is not known.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Binned(Vec<(PathBuf, PathBuf)>);
impl Binned {
    pub fn can_restore(&self) -> bool {
        !self.0.is_empty()
    }
}
/// Why a book stayed in the bin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kept {
    /// It is not there any more.
    Gone,
    /// Something has its name where it was.
    Taken,
    /// Its drive is not connected.
    Away,
    /// Some of its files came back, and the others did not.
    Torn,
    Other,
}
impl Kept {
    pub fn why(self) -> &'static str {
        match self {
            Self::Gone => {
                "ごみ箱にファイルが見つかりません。すでに元に戻したか、ごみ箱を空にした可能性があります。"
            }
            Self::Taken => {
                "元の場所に同じ名前のファイルかフォルダがあります。削除した本はごみ箱に残っています。"
            }
            Self::Away => {
                "ドライブがつながっていません。つなぎ直してから、Windowsのごみ箱で元に戻してください。"
            }
            Self::Torn => {
                "一部のファイルだけが元の場所に戻りました。残りはWindowsのごみ箱から元に戻してください。"
            }
            Self::Other => {
                "ほかのアプリで開いているか、元の場所に書き込む権限がない可能性があります。削除した本はごみ箱に残っています。"
            }
        }
    }
}

/// Where files go in place of the Recycle Bin, in tests.
#[doc(hidden)]
pub static STAND_IN: OnceLock<PathBuf> = OnceLock::new();

pub(super) fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}
/// What the system leaves in folders by itself.
fn is_litter(name: &str) -> bool {
    matches!(name.to_lowercase().as_str(), "thumbs.db" | "desktop.ini" | ".ds_store")
        || name.starts_with("._")
}

/// What to delete for `book`. A folder goes as a whole only when it holds
/// nothing but the book's pictures and is not one of the `registered`: other
/// books, or the whole library, may be under it.
pub fn plan(book: &Path, registered: &[PathBuf]) -> Plan {
    if !book.is_dir() {
        let (files, unsure) = match volumes(book) {
            Ok(files) => (files, false),
            Err(Held) => (vec![book.to_owned()], true),
        };
        return Plan { unsure, ..Plan::new(book, files, false, false) };
    }
    let mut only_pictures = !registered.iter().any(|r| lower(r) == lower(book));
    let mut files = vec![];
    match std::fs::read_dir(book) {
        Err(_) => only_pictures = false,
        Ok(entries) => {
            for entry in entries {
                let Ok(entry) = entry else {
                    only_pictures = false;
                    continue;
                };
                let name = entry.file_name().to_string_lossy().into_owned();
                let file = entry.file_type().is_ok_and(|t| t.is_file());
                if file && archive::is_picture(&name) {
                    files.push(entry.path())
                } else if !(file && is_litter(&name)) {
                    only_pictures = false
                }
            }
        }
    }
    Plan::new(book, files, true, !only_pictures)
}
/// Another program holds a file that may be a part of the book, or its folder
/// cannot be read.
#[derive(Debug, PartialEq)]
pub(super) struct Held;
/// Where a RAR says it is in a split one: `None` for what is no RAR, or gone.
fn place(file: &Path) -> Result<Option<unrar::VolumeInfo>, Held> {
    use std::os::windows::fs::OpenOptionsExt;
    // A virus scanner is done in a moment.
    for wait in [0, 100, 300] {
        std::thread::sleep(Duration::from_millis(wait));
        // As the reader of RARs opens it: that does not say why it could not.
        let share = windows::Win32::Storage::FileSystem::FILE_SHARE_READ.0;
        match std::fs::OpenOptions::new().read(true).share_mode(share).open(file) {
            Ok(_open) => return Ok(volume(file)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => log::info!("{}: {e}", file.display()),
        }
    }
    Err(Held)
}
/// Whether a file is a later part of a split RAR, which is no book by itself.
pub(super) fn is_later(file: &Path) -> Result<bool, Held> {
    Ok(place(file)? == Some(unrar::VolumeInfo::Subsequent))
}
/// The files of an archive: a split RAR has more than the one it shows as.
pub(super) fn volumes(book: &Path) -> Result<Vec<PathBuf>, Held> {
    let mut files = vec![book.to_owned()];
    files.extend(parts_in(book, book.parent().ok_or(Held)?)?);
    Ok(files)
}
/// The files in `folder` that are, or would be there, later parts of the
/// split RAR `book`.
pub(super) fn parts_in(book: &Path, folder: &Path) -> Result<Vec<PathBuf>, Held> {
    match book.file_name() {
        Some(name) => parts_as(book, name, folder),
        None => Ok(vec![]),
    }
}
/// The same, were its name `called`.
pub(super) fn parts_as(book: &Path, called: &OsStr, folder: &Path) -> Result<Vec<PathBuf>, Held> {
    let mut files = vec![];
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let first = called.to_string_lossy().to_lowercase();
    let Some(stem) = first.strip_suffix(".rar") else { return Ok(files) };
    if place(book)?.is_none_or(|v| v == unrar::VolumeInfo::None) {
        return Ok(files);
    }
    let entries = std::fs::read_dir(folder).map_err(|_| Held)?;
    let entries = entries.collect::<Result<Vec<_>, _>>().map_err(|_| Held)?;
    let others: Vec<(String, PathBuf)> = entries
        .into_iter()
        .filter_map(|e| Some((name(&e.path())?, e.path())))
        .filter(|(n, _)| *n != first)
        .collect();
    let belongs: Box<dyn Fn(&str) -> bool> = match archive::part(&first) {
        Some((base, own)) => {
            // A later part opened by itself is all that was asked about.
            if own.parse() != Ok(1) {
                return Ok(files);
            }
            // part1, part2 … part10 are one set, part01, part02 … part10
            // another: their first numbers' lengths tell them apart. A part
            // that may be either's stays.
            let of =
                |n: &str, width: usize| n.len() == width || n.len() > width && !n.starts_with('0');
            let number = move |n: &str| {
                archive::part(n).filter(|(b, _)| *b == base).map(|(_, n)| n.to_owned())
            };
            let rivals: Vec<usize> = others
                .iter()
                .filter_map(|(n, _)| number(n))
                .filter(|n| !of(n, own.len()))
                .map(|n| n.len())
                .collect();
            Box::new(move |n| {
                number(n).is_some_and(|n| of(&n, own.len()) && !rivals.iter().any(|r| of(&n, *r)))
            })
        }
        // The older names: book.rar, book.r00, book.r01 … book.r99, book.s00 …
        None => Box::new(|n| {
            let end = n.strip_prefix(stem).and_then(|r| r.strip_prefix('.')).map(str::as_bytes);
            matches!(end, Some([b'r'..=b'z', a, b]) if a.is_ascii_digit() && b.is_ascii_digit())
        }),
    };
    for (name, path) in &others {
        if belongs(name) && path.is_file() && place(path)? == Some(unrar::VolumeInfo::Subsequent) {
            files.push(path.clone())
        }
    }
    Ok(files)
}

/// Moves the files of each plan to the Recycle Bin; what became of each, in
/// their order. Blocks.
pub fn recycle(plans: Vec<Plan>) -> Vec<Result<Binned, Failure>> {
    let count = plans.len();
    // The shell wants an apartment of its own, so a thread of its own.
    let work = std::thread::spawn(move || {
        let _apartment = shell::Apartment::enter();
        plans.iter().map(one).collect()
    });
    work.join().unwrap_or_else(|_| vec![Err(Failure::Other); count])
}
/// Puts the files of each book back where they were, all of a book or none;
/// what became of each, in their order. Nothing is written over. Blocks.
pub fn restore(books: &[Binned]) -> Vec<Result<(), Kept>> {
    books.iter().map(put_back).collect()
}
fn put_back(Binned(files): &Binned) -> Result<(), Kept> {
    if files.is_empty() {
        return Err(Kept::Gone);
    }
    let step = || {
        for (_, bin) in files {
            match is_there(bin) {
                Ok(true) => {}
                Ok(false) => return Err(Error::For(moving::Failure::Gone)),
                Err(Failure::Away) => return Err(Error::For(moving::Failure::Away)),
                Err(_) => return Err(Error::Refused),
            }
        }
        for folder in files.iter().filter_map(|(was, _)| was.parent()) {
            std::fs::create_dir_all(folder).map_err(|_| Error::Refused)?
        }
        moving::all_or_none(
            files,
            |(was, bin)| moving::rename(bin, was),
            |(was, bin)| moving::rename(was, bin),
        )
    };
    moving::insist(step).map_err(|e| match e.into() {
        moving::Failure::Gone => Kept::Gone,
        moving::Failure::Taken => Kept::Taken,
        moving::Failure::Away => Kept::Away,
        moving::Failure::Torn => Kept::Torn,
        _ => Kept::Other,
    })?;
    for note in files.iter().filter_map(|(_, bin)| note_of(bin)) {
        if let Err(e) = std::fs::remove_file(&note) {
            log::info!("{}: {e}", note.display())
        }
    }
    Ok(())
}
/// The file in which the system keeps where one in its bin, `$R…`, was:
/// `$I…` beside it. Left alone, the bin would list what is not there.
fn note_of(bin: &Path) -> Option<PathBuf> {
    let name = bin.file_name()?.to_str()?.strip_prefix("$R")?;
    let of_system = bin.components().any(|c| c.as_os_str().eq_ignore_ascii_case("$Recycle.Bin"));
    of_system.then(|| bin.with_file_name(format!("$I{name}")))
}
/// Whether a file is there. One whose whole drive is missing is not gone.
pub(super) fn is_there(file: &Path) -> Result<bool, Failure> {
    let there = file.try_exists();
    if matches!(there, Ok(true)) {
        return Ok(true);
    }
    let root = file.ancestors().last().unwrap_or(file);
    match there {
        _ if !root.exists() => Err(Failure::Away),
        Ok(_) => Ok(false),
        Err(_) => Err(Failure::Other),
    }
}
/// All the files of a book, or none.
fn one(plan: &Plan) -> Result<Binned, Failure> {
    let there = |f: &&PathBuf| f.symlink_metadata().is_ok();
    let had: Vec<_> = plan.files.iter().filter(there).collect();
    let mut last = Ok(());
    let (mut tried, mut gone) = (vec![], vec![]);
    // A page of it may still be being read.
    for wait in [0, 300, 1000] {
        std::thread::sleep(Duration::from_millis(wait));
        if plan.is_changed() {
            last = Err(Failure::Changed);
            break;
        }
        let mut left = plan.targets();
        let mut unknown = None;
        left.retain(|f| {
            is_there(f).unwrap_or_else(|e| {
                unknown = Some(e);
                false
            })
        });
        if let Some(e) = unknown {
            last = Err(e);
            if e == Failure::Other { continue } else { break }
        }
        if left.is_empty() {
            last = Ok(());
            break;
        }
        if plan.unsure {
            return Err(Failure::Other);
        }
        last = match STAND_IN.get() {
            Some(bin) => left.iter().try_for_each(|f| {
                let to = bin.join(f.file_name().unwrap_or_default());
                std::fs::rename(f, &to).map_err(|_| Failure::Other)?;
                gone.push((f.clone(), to));
                Ok(())
            }),
            None => shell::recycle(&left, &mut gone),
        };
        tried.extend(left);
        if last != Err(Failure::Other) {
            break;
        }
    }
    if let Err(e) = last {
        // Those that went before the one that could not come back.
        let back = gone.is_empty() || put_back(&Binned(gone)).is_ok();
        // Of a drive that is away nothing is known.
        let whole = back && !had.iter().any(|f| is_there(f) == Ok(false));
        if !whole {
            log::warn!("in part in the bin: {}", plan.book.display())
        }
        return Err(if whole { e } else { Failure::Torn });
    }
    // Half a book is not to come back as if it were all of it.
    if let Some(lost) = tried.iter().find(|f| !gone.iter().any(|(was, _)| was == *f)) {
        log::warn!("not known where in the bin: {}", lost.display());
        gone.clear()
    }
    Ok(Binned(gone))
}

mod shell {
    use super::Failure;
    use std::cell::{Cell, RefCell};
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use std::rc::Rc;
    use windows::Win32::Foundation::E_ABORT;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, Result, implement};

    pub struct Apartment(bool);
    impl Apartment {
        pub fn enter() -> Self {
            // SAFETY: undone on the same thread, as this is dropped.
            Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: paired with the call that succeeded in `enter`.
                unsafe { CoUninitialize() }
            }
        }
    }

    fn path_of(item: &IShellItem) -> Result<PathBuf> {
        // SAFETY: the string is the caller's to free, once copied.
        unsafe {
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = std::ffi::OsString::from_wide(name.as_wide()).into();
            CoTaskMemFree(Some(name.0.cast()));
            Ok(path)
        }
    }

    /// Stops the deletion of anything the shell would not put in the bin.
    /// It says so only here: asked not to confirm, it would delete a file on
    /// a network drive for good without a word. And notes where in the bin
    /// the file went. One for each file.
    #[implement(IFileOperationProgressSink)]
    struct OnlyToBin {
        refused: Rc<Cell<bool>>,
        failed: Rc<Cell<bool>>,
        file: PathBuf,
        gone: Rc<RefCell<Vec<(PathBuf, PathBuf)>>>,
    }
    impl IFileOperationProgressSink_Impl for OnlyToBin_Impl {
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
                self.refused.set(true);
                return Err(E_ABORT.into());
            }
            Ok(())
        }
        fn PostDeleteItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            done: HRESULT,
            bin: Ref<IShellItem>,
        ) -> Result<()> {
            if done.is_err() {
                self.failed.set(true)
            } else if let Some(Ok(bin)) = bin.as_ref().map(path_of) {
                self.gone.borrow_mut().push((self.file.clone(), bin))
            }
            Ok(())
        }
        fn StartOperations(&self) -> Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> Result<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> Result<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> Result<()> {
            Ok(())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> Result<()> {
            Ok(())
        }
    }

    /// Adds to `gone` where each file was and is, whatever became of others.
    pub fn recycle(
        files: &[PathBuf],
        gone: &mut Vec<(PathBuf, PathBuf)>,
    ) -> std::result::Result<(), Failure> {
        let (refused, failed) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
        let went = Rc::new(RefCell::new(vec![]));
        let sink = |file: &PathBuf| -> IFileOperationProgressSink {
            OnlyToBin {
                refused: refused.clone(),
                failed: failed.clone(),
                file: file.clone(),
                gone: went.clone(),
            }
            .into()
        };
        let run = || -> Result<bool> {
            // SAFETY: COM objects made and used on this thread alone, in the
            // apartment `recycle` above entered.
            unsafe {
                let operation: IFileOperation =
                    CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
                operation.SetOperationFlags(
                    FOF_ALLOWUNDO
                        | FOF_NOCONFIRMATION
                        // Asks after all about a file too large for the bin.
                        | FOF_WANTNUKEWARNING
                        | FOF_NOERRORUI
                        | FOF_SILENT
                        | FOFX_RECYCLEONDELETE,
                )?;
                for file in files {
                    let name = HSTRING::from(file.as_path());
                    let item: IShellItem = SHCreateItemFromParsingName(&name, None)?;
                    operation.DeleteItem(&item, &sink(file))?;
                }
                operation.PerformOperations()?;
                Ok(!operation.GetAnyOperationsAborted()?.as_bool())
            }
        };
        let done = run();
        gone.append(&mut went.borrow_mut());
        if refused.get() {
            return Err(Failure::NoBin);
        }
        match done {
            Ok(true) if !failed.get() => Ok(()),
            other => {
                log::warn!("not recycled: {files:?}: {other:?}");
                Err(Failure::Other)
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    fn names(plan: &Plan) -> Vec<String> {
        let mut names: Vec<_> = plan
            .files
            .iter()
            .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
    #[test]
    fn a_folder_goes_whole_only_when_it_is_all_the_book() {
        let dir = tempfile::tempdir().unwrap();
        let at = |p: &str| {
            let p = dir.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        };
        for p in [
            "cover.jpg",
            "a/1.jpg",
            "a/Thumbs.db",
            "b/1.jpg",
            "b/2.png",
            "b/other.zip",
            "c/1.jpg",
            "c/sub/1.jpg",
            "d/1.jpg",
            "d/notes.txt",
        ] {
            at(p)
        }
        let root = [dir.path().to_owned()];
        let of = |p: &str| plan(&dir.path().join(p), &root);
        assert_eq!(of("a").targets(), [dir.path().join("a")]);
        assert!(!of("a").keeps_folder);
        assert_eq!((of("a").pictures(), of("b").pictures()), (Some(1), Some(2)));
        assert_eq!(names(&of("b")), ["1.jpg", "2.png"]);
        assert_eq!(names(&of("c")), ["1.jpg"]);
        assert_eq!(names(&of("d")), ["1.jpg"]);
        assert!(of("d").keeps_folder);
        // The library's own folder never goes, whatever it holds.
        assert_eq!(names(&plan(dir.path(), &root)), ["cover.jpg"]);
        assert_eq!(names(&plan(&dir.path().join("a"), &[dir.path().join("A")])), ["1.jpg"]);
        // What comes in while the question is open was not asked about.
        let asked = of("a");
        at("a/new.psd");
        assert_eq!(asked.targets(), [dir.path().join("a/1.jpg")]);
    }
    /// A RAR of nothing but its main header, which says the part it is.
    pub fn rar(part: Option<u8>) -> Vec<u8> {
        let mut head = vec![1, 0];
        match part {
            None => head.push(0),
            Some(0) => head.push(1),
            Some(n) => head.extend([3, n]),
        }
        head.insert(0, head.len() as u8);
        let mut crc = !0u32;
        for b in &head {
            crc ^= *b as u32;
            for _ in 0..8 {
                crc = crc >> 1 ^ if crc & 1 == 1 { 0xEDB88320 } else { 0 };
            }
        }
        [&b"Rar!\x1a\x07\x01\0"[..], &(!crc).to_le_bytes(), &head].concat()
    }
    #[test]
    fn a_book_on_a_drive_that_is_away_is_not_deleted() {
        let Some(away) =
            ('D'..='Z').map(|d| PathBuf::from(format!("{d}:\\"))).find(|d| !d.exists())
        else {
            return;
        };
        let gone = tempfile::tempdir().unwrap().path().join("gone.zip");
        let plans = vec![plan(&away.join("a/b.zip"), &[]), plan(&gone, &[])];
        assert_eq!(recycle(plans), [Err(Failure::Away), Ok(Binned::default())]);
    }
    #[test]
    fn what_was_put_in_a_file_s_place_is_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let at = |p: &str| dir.path().join(p);
        std::fs::create_dir(at("a")).unwrap();
        for p in ["a/1.jpg", "a/2.jpg", "b.zip", "c.zip"] {
            std::fs::write(at(p), "old").unwrap();
        }
        let plans = ["a", "b.zip", "c.zip"].map(|p| plan(&at(p), &[]));
        std::fs::write(at("a/2.jpg"), "new picture").unwrap();
        std::fs::write(at("b.zip"), "new book").unwrap();
        std::fs::remove_file(at("c.zip")).unwrap();
        assert_eq!(
            recycle(plans.into()),
            [Err(Failure::Changed), Err(Failure::Changed), Ok(Binned::default())]
        );
        assert!(at("a/1.jpg").exists() && at("a/2.jpg").exists() && at("b.zip").exists());
    }
    /// Through this computer's own bin, which is left as it was.
    #[test]
    #[ignore = "uses the real Recycle Bin"]
    fn books_come_back_from_the_bin() {
        let dir = tempfile::tempdir().unwrap();
        let at = |p: &str| dir.path().join(p);
        std::fs::create_dir(at("絵")).unwrap();
        for p in ["絵/1.jpg", "絵/2.jpg", "本.zip", "別.zip"] {
            std::fs::write(at(p), p).unwrap();
        }
        for (name, part) in [("x.part1.rar", 0), ("x.part2.rar", 1)] {
            std::fs::write(at(name), rar(Some(part))).unwrap();
        }
        let books = ["絵", "本.zip", "x.part1.rar", "別.zip"];
        let done = recycle(books.iter().map(|p| plan(&at(p), &[])).collect());
        let binned: Vec<_> = done.into_iter().map(|d| d.unwrap()).collect();
        assert_eq!(
            binned.iter().map(|b| b.0.len()).collect::<Vec<_>>(),
            [1, 1, 2, 1],
            "{binned:?}"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        let notes: Vec<_> =
            binned.iter().flat_map(|b| &b.0).map(|(_, b)| note_of(b).unwrap()).collect();
        assert!(notes.iter().all(|n| n.exists()), "{notes:?}");
        // Another has the name of one meanwhile.
        std::fs::write(at("別.zip"), "new").unwrap();
        assert_eq!(restore(&binned), [Ok(()), Ok(()), Ok(()), Err(Kept::Taken)]);
        assert_eq!(std::fs::read_to_string(at("別.zip")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(at("絵/2.jpg")).unwrap(), "絵/2.jpg");
        assert_eq!(std::fs::read_to_string(at("本.zip")).unwrap(), "本.zip");
        assert!(at("x.part1.rar").exists() && at("x.part2.rar").exists());
        std::fs::remove_file(at("別.zip")).unwrap();
        assert_eq!(restore(&binned[3..]), [Ok(())]);
        assert_eq!(restore(&binned[3..]), [Err(Kept::Gone)]);
        assert!(!notes.iter().any(|n| n.exists()));
    }
    #[test]
    fn a_book_comes_back_whole_or_not_at_all() {
        let (dir, bin) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let files: Vec<_> = ["a/1.rar", "a/2.rar"]
            .iter()
            .map(|p| dir.path().join(p))
            .zip(["1", "2"].map(|p| bin.path().join(p)))
            .collect();
        files.iter().for_each(|(_, bin)| std::fs::write(bin, "old").unwrap());
        let book = [Binned(files.clone())];
        // Its folder is gone too, and is made again.
        std::fs::create_dir(dir.path().join("a")).unwrap();
        std::fs::write(&files[1].0, "new").unwrap();
        assert_eq!(restore(&book), [Err(Kept::Taken)]);
        assert!(!files[0].0.exists() && files[0].1.exists());
        std::fs::remove_dir_all(dir.path().join("a")).unwrap();
        assert_eq!(restore(&book), [Ok(())]);
        assert!(files.iter().all(|(was, bin)| was.exists() && !bin.exists()));
        assert_eq!(restore(&book), [Err(Kept::Gone)]);
        assert_eq!(restore(&[Binned::default()]), [Err(Kept::Gone)]);
    }
    #[test]
    fn two_split_archives_of_one_name_stay_apart() {
        let dir = tempfile::tempdir().unwrap();
        for (name, part) in [
            ("x.part1.rar", 0),
            ("x.part2.rar", 1),
            ("x.part01.rar", 0),
            ("x.part02.rar", 1),
            // Of either.
            ("x.part10.rar", 9),
        ] {
            std::fs::write(dir.path().join(name), rar(Some(part))).unwrap();
        }
        let of = |n: &str| names(&plan(&dir.path().join(n), &[]));
        assert_eq!(of("x.part1.rar"), ["x.part1.rar", "x.part2.rar"]);
        assert_eq!(of("x.part01.rar"), ["x.part01.rar", "x.part02.rar"]);
        assert_eq!(of("x.part2.rar"), ["x.part2.rar"]);
    }
    #[test]
    fn a_split_archive_with_a_part_in_use_stays_whole() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        for (name, part) in [("x.part1.rar", 0), ("x.part2.rar", 1), ("x.part3.rar", 2)] {
            std::fs::write(at(name), rar(Some(part))).unwrap();
        }
        for name in ["x.part1.rar", "x.part2.rar"] {
            let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(at(name)).unwrap();
            let asked = plan(&at("x.part1.rar"), &[]);
            assert!(asked.unsure);
            drop(held);
            assert_eq!(recycle(vec![asked]), [Err(Failure::Other)]);
        }
        let sure = plan(&at("x.part1.rar"), &[]);
        assert!(!sure.unsure && sure.files.len() == 3);
        // Junk under such a name is no part of anything, and may go.
        std::fs::write(at("y.rar"), "junk").unwrap();
        assert!(!plan(&at("y.rar"), &[]).unsure);
        assert!(!plan(&at("gone.rar"), &[]).unsure);
    }
    #[test]
    fn a_split_archive_goes_with_its_parts() {
        let dir = tempfile::tempdir().unwrap();
        for (name, part) in [
            ("x.part1.rar", Some(0)),
            ("x.part2.rar", Some(1)),
            ("x.part10.rar", Some(9)),
            ("x.rar", Some(0)),
            ("x.r00", Some(1)),
            ("x.r01", Some(2)),
            ("xy.r00", Some(1)),
            ("x.s00", Some(101)),
            ("x.q00", Some(1)),
            ("x 2.part1.rar", Some(0)),
            ("x.zip", None),
            // Books of their own, whatever their names.
            ("y.part1.rar", None),
            ("y.part2.rar", None),
            ("y.rar", None),
            ("y.r00", Some(1)),
            ("x.part3.rar", None),
        ] {
            std::fs::write(dir.path().join(name), rar(part)).unwrap();
        }
        let of = |n: &str| names(&plan(&dir.path().join(n), &[]));
        assert_eq!(of("x.part1.rar"), ["x.part1.rar", "x.part10.rar", "x.part2.rar"]);
        assert_eq!(of("x.rar"), ["x.r00", "x.r01", "x.rar", "x.s00"]);
        assert_eq!(of("x.zip"), ["x.zip"]);
        assert_eq!(of("y.part1.rar"), ["y.part1.rar"]);
        assert_eq!(of("y.rar"), ["y.rar"]);
        assert_eq!(plan(&dir.path().join("x.zip"), &[]).pictures(), None);
    }
}
