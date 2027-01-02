//! Finds the books under the registered folders.
use super::{archive, natural};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    /// Seconds since 1970.
    pub modified: u64,
    pub size: u64,
    /// Of a folder: tells its first picture from another put in its place,
    /// which the folder's own time does not.
    #[serde(default)]
    pub cover: u64,
}

/// The order of books by their names.
pub fn by_name(a: &Item, b: &Item) -> std::cmp::Ordering {
    natural::compare(&a.name, &b.name).then_with(|| a.path.cmp(&b.path))
}

/// What a scan found.
#[derive(Debug, Default)]
pub struct Found {
    pub items: Vec<Item>,
    /// Folders and files that are there but could not be read, or not to
    /// their end: what is known of the books in them still holds.
    pub unread: Vec<PathBuf>,
}

/// Every scan rests first, and is counted: for tests, which have no slow drive.
#[doc(hidden)]
pub static SLOWLY: OnceLock<(Duration, AtomicUsize)> = OnceLock::new();

/// Every archive under `root`, and every folder that holds pictures itself.
/// `None` when the folder cannot be read (a drive that is not connected).
/// One that panics halfway says so too, as of a folder that is there but could
/// not be read: who waits for it is told, and the books known stay.
pub fn scan(root: &Path) -> Option<Found> {
    guarded(root, || walk(root))
}
fn guarded(root: &Path, work: impl FnOnce() -> Option<Found>) -> Option<Found> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| {
        log::warn!("the scan of {} panicked", root.display());
        Some(Found { items: vec![], unread: vec![root.to_owned()] })
    })
}
fn walk(root: &Path) -> Option<Found> {
    if let Some((rest, begun)) = SLOWLY.get() {
        begun.fetch_add(1, Ordering::Relaxed);
        std::thread::sleep(*rest)
    }
    std::fs::read_dir(root).ok()?;
    let mut out = Found::default();
    // Not by recursion: how deep the folders go is not for the stack to bear.
    // Links are no folders here, so there is no circle to go around in.
    let mut left = vec![root.to_owned()];
    while let Some(dir) = left.pop() {
        look(&dir, &mut left, &mut out)
    }
    // The drive may have gone meanwhile.
    if !out.unread.is_empty() {
        log::warn!("not read: {:?}", out.unread);
        std::fs::read_dir(root).ok()?;
    }
    Some(out)
}
/// The books in `dir` itself; the folders in it are `left` to look at.
fn look(dir: &Path, left: &mut Vec<PathBuf>, out: &mut Found) {
    let mut first: Option<(String, std::fs::DirEntry)> = None;
    let Ok(entries) = std::fs::read_dir(dir) else {
        out.unread.push(dir.into());
        return;
    };
    let mut whole = true;
    for entry in entries {
        let Ok(entry) = entry else {
            whole = false;
            continue;
        };
        let (path, Ok(kind)) = (entry.path(), entry.file_type()) else { continue };
        if kind.is_dir() {
            // What was deleted from the drive is not on the shelf.
            if entry.file_name().eq_ignore_ascii_case("$RECYCLE.BIN") {
                continue;
            }
            // A copy still being made, or what is left of one.
            if entry.file_name().to_string_lossy().ends_with(super::moving::PART) {
                continue;
            }
            left.push(path)
        } else if archive::is_archive(&path) {
            if !archive::is_book(&path) {
                continue;
            }
            // The folder says it all, without opening each file: of a link
            // only what the link itself is.
            let meta = if kind.is_symlink() { std::fs::metadata(&path) } else { entry.metadata() };
            match meta {
                Ok(meta) => out.items.push(item(&path, &meta, 0)),
                Err(_) => out.unread.push(path),
            }
        } else {
            let name = entry.file_name().to_string_lossy().into_owned();
            let before = |f: &(String, _)| natural::compare(&name, &f.0).is_lt();
            if archive::is_picture(&name) && first.as_ref().is_none_or(before) {
                first = Some((name, entry))
            }
        }
    }
    if !whole {
        // Its first picture may be among those not seen.
        out.unread.push(dir.into())
    } else if let Some((name, entry)) = first {
        match std::fs::metadata(dir) {
            Ok(meta) => out.items.push(item(dir, &meta, stamp(&name, &entry))),
            Err(_) => out.unread.push(dir.into()),
        }
    }
}
/// How much the books take together; `None` once it has `ended` before all are
/// counted. Reads what the scan did not tell. Blocks.
pub fn bytes(books: &[Item], ended: &AtomicBool) -> Option<u64> {
    let mut sum = 0;
    for book in books {
        if ended.load(Ordering::Relaxed) {
            return None;
        }
        // The scan saw one file of it: a split RAR has more, and so has a
        // folder, whatever it is called.
        let whole = archive::is_archive(&book.path)
            && !book.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rar"))
            && book.cover == 0
            && book.size > 0;
        sum += if whole { book.size } else { archive::bytes(&book.path) }
    }
    Some(sum)
}
/// The books in the folder `book` is in, itself with them, in the order of
/// their names. Blocks.
pub fn beside(book: &Path) -> Vec<PathBuf> {
    let mut out = vec![book.to_path_buf()];
    let own = book.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let entries = book.parent().and_then(|p| std::fs::read_dir(p).ok());
    for entry in entries.into_iter().flatten().flatten() {
        let (path, Ok(kind)) = (entry.path(), entry.file_type()) else { continue };
        let file = entry.file_name().to_string_lossy().into_owned();
        // As it was opened, whatever its case is there.
        if Some(file.to_lowercase()) == own {
            continue;
        }
        let is_book = if kind.is_dir() {
            !file.eq_ignore_ascii_case("$RECYCLE.BIN")
                && !file.ends_with(super::moving::PART)
                && has_pictures(&path)
        } else {
            archive::is_book(&path)
        };
        if is_book {
            out.push(path)
        }
    }
    out.sort_by(|a, b| natural::compare(&name(a), &name(b)).then_with(|| a.cmp(b)));
    out
}
fn has_pictures(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            archive::is_picture(&e.file_name().to_string_lossy())
                && e.file_type().is_ok_and(|kind| !kind.is_dir())
        })
    })
}
fn stamp(name: &str, entry: &std::fs::DirEntry) -> u64 {
    let Ok(meta) = entry.metadata() else { return 0 };
    let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    let nanos = modified.map_or(0, |d| d.as_nanos());
    super::thumbs::hash(&format!("{name}|{}|{nanos}", meta.len())) as u64
}
fn item(path: &Path, meta: &std::fs::Metadata, cover: u64) -> Item {
    Item {
        path: path.into(),
        name: name(path),
        modified: meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs()),
        size: if meta.is_dir() { 0 } else { meta.len() },
        cover,
    }
}
/// A book's title: its file name without the archive's extension.
pub fn name(path: &Path) -> String {
    let part = if archive::is_archive(path) { path.file_stem() } else { path.file_name() };
    match part {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.to_string_lossy().into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_archives_and_picture_folders() {
        let dir = tempfile::tempdir().unwrap();
        let at = |p: &str| {
            let p = dir.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        };
        for p in [
            "a.zip",
            "s/第1巻.cbz",
            "s/v2/1.jpg",
            "s/v2/2.jpg",
            "s/notes.txt",
            "t/x.txt",
            "$Recycle.Bin/S-1-5/$R1.zip",
        ] {
            at(p);
        }
        let mut names: Vec<_> =
            scan(dir.path()).unwrap().items.into_iter().map(|i| i.name).collect();
        names.sort();
        assert_eq!(names, ["a", "v2", "第1巻"]);
        assert!(scan(dir.path()).unwrap().unread.is_empty());
        assert!(scan(&dir.path().join("gone")).is_none());
    }
    #[test]
    fn the_sum_reads_only_what_the_scan_did_not_tell_and_ends() {
        let dir = tempfile::tempdir().unwrap();
        let book = |name: &str, size, cover| Item {
            path: dir.path().join(name),
            name: name.into(),
            modified: 0,
            size,
            cover,
        };
        std::fs::write(dir.path().join("c.rar"), [0; 30]).unwrap();
        // A folder of pictures, called as an archive is.
        std::fs::create_dir(dir.path().join("d.zip")).unwrap();
        std::fs::write(dir.path().join("d.zip/1.jpg"), [0; 400]).unwrap();
        // The first two are not there to be read.
        let books =
            [book("a.zip", 1, 0), book("b.cbr", 2, 0), book("c.rar", 9, 0), book("d.zip", 9, 7)];
        assert_eq!(bytes(&books, &AtomicBool::new(false)), Some(433));
        assert_eq!(bytes(&books, &AtomicBool::new(true)), None);
    }
    #[test]
    fn a_scan_that_panics_leaves_the_books_known() {
        let root = Path::new("D:\\漫画");
        let found = guarded(root, || panic!("a broken archive")).unwrap();
        assert_eq!((found.items, found.unread), (vec![], vec![root.to_owned()]));
    }
    #[test]
    fn books_are_found_at_any_depth_but_not_through_links() {
        let dir = tempfile::tempdir().unwrap();
        let deep = (0..100).fold(dir.path().to_owned(), |d, n| d.join(format!("{n}")));
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("本.zip"), "x").unwrap();
        // A junction, which takes no rights to make, back to the start.
        let link = dir.path().join("0").join("輪");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, dir.path()])
            .output()
            .unwrap();
        assert!(made.status.success() && link.join("0").is_dir());
        let found = scan(dir.path()).unwrap();
        assert_eq!(found.items.iter().map(|i| &*i.name).collect::<Vec<_>>(), ["本"]);
        assert_eq!(found.unread, Vec::<PathBuf>::new());
    }
    #[test]
    fn a_scan_knows_a_file_as_the_file_itself_does() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        std::fs::write(&path, "12345").unwrap();
        let time = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
        let found = scan(dir.path()).unwrap().items;
        assert_eq!(found, [item(&path, &std::fs::metadata(&path).unwrap(), 0)]);
        assert_eq!((found[0].size, found[0].modified), (5, 1_000_000_000));
    }
    #[test]
    fn the_books_beside_one_are_those_of_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let at = |p: &str| dir.path().join(p);
        for p in
            ["10.zip", "2.cbz", "3/1.jpg", "4/x.zip", "5.txt", "cover.jpg", "$Recycle.Bin/1.jpg"]
        {
            std::fs::create_dir_all(at(p).parent().unwrap()).unwrap();
            std::fs::write(at(p), "x").unwrap();
        }
        let all = ["2.cbz", "3", "10.zip"].map(at);
        assert_eq!(beside(&at("2.cbz")), all);
        // A folder of pictures is a book among them.
        assert_eq!(beside(&at("3")), all);
        // Opened whatever its name is, or gone since: it has its place.
        assert_eq!(beside(&at("5.txt")), ["2.cbz", "3", "5.txt", "10.zip"].map(at));
        assert_eq!(beside(&at("no/1.zip")), [at("no/1.zip")]);
    }
    #[test]
    fn a_book_named_like_a_later_part_is_listed() {
        let rar = crate::data::trash::tests::rar;
        let dir = tempfile::tempdir().unwrap();
        for (name, part) in [
            ("x.part1.rar", Some(0)),
            ("x.part2.rar", Some(1)),
            ("y.part1.rar", None),
            ("y.part2.rar", None),
        ] {
            std::fs::write(dir.path().join(name), rar(part)).unwrap();
        }
        std::fs::write(dir.path().join("z.part2.rar"), "cut off").unwrap();
        let mut names: Vec<_> =
            scan(dir.path()).unwrap().items.into_iter().map(|i| i.name).collect();
        names.sort();
        assert_eq!(names, ["x.part1", "y.part1", "y.part2"]);
    }
    #[test]
    fn a_folder_with_another_first_picture_has_another_cover() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["10.jpg", "2.jpg"] {
            std::fs::write(dir.path().join(n), "x").unwrap();
        }
        let cover = || scan(dir.path()).unwrap().items[0].cover;
        let first = cover();
        assert_eq!(cover(), first);
        std::fs::write(dir.path().join("10.jpg"), "another").unwrap();
        assert_eq!(cover(), first);
        std::fs::write(dir.path().join("2.jpg"), "another").unwrap();
        assert_ne!(cover(), first);
    }
    #[test]
    fn a_folder_that_cannot_be_read_is_told_apart_from_an_empty_one() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        for p in ["b.zip", "sub/a.zip"] {
            std::fs::write(dir.path().join(p), "x").unwrap();
        }
        let hold = |p: &Path| {
            let mut options = std::fs::OpenOptions::new();
            options
                .read(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(p)
                .unwrap()
        };
        let held = hold(&sub);
        let found = scan(dir.path()).unwrap();
        assert_eq!((found.items.len(), found.unread), (1, vec![sub]));
        drop(held);
        let found = scan(dir.path()).unwrap();
        assert_eq!((found.items.len(), found.unread), (2, vec![]));
    }
}
