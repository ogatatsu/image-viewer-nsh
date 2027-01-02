//! The books on the shelves: the registered folders and what is in them,
//! their thumbnails, and the favorites.
use super::{Place, State, same};
use crate::data::library::{self, Item};
use crate::data::store;
use crate::data::thumbs;
use nsh_core::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub(super) struct Scan {
    pub(super) number: u64,
    pub(super) items: Vec<Item>,
    pub(super) missing: Vec<PathBuf>,
}
/// Whether `path` is in the folder, or is it, whatever their case.
pub(super) fn within(path: &Path, folder: &Path) -> bool {
    let mut parts = path.components();
    folder
        .components()
        .all(|f| parts.next().is_some_and(|p| p == f || same(p.as_ref(), f.as_ref())))
}
/// The first of the books found in several folders, one of which is in
/// another.
fn once(seen: &mut HashSet<String>, item: &Item) -> bool {
    seen.insert(item.path.to_string_lossy().to_lowercase())
}

impl State {
    /// Shows the thumbnails as they are made.
    pub(super) async fn show_covers(self, made: async_channel::Receiver<(PathBuf, bool)>) {
        while let Ok(first) = made.recv().await {
            self.covers.update(|c| {
                c.insert(first.0, first.1);
                while let Ok((file, made)) = made.try_recv() {
                    c.insert(file, made);
                }
            });
            // One redraw for the thumbnails of a moment.
            timer(Duration::from_millis(16)).await;
        }
    }
    /// Shows what the latest scan found.
    pub(super) async fn show_scans(self, scans: async_channel::Receiver<Scan>) {
        while let Ok(scan) = scans.recv().await {
            if self.kept.with(|k| k.scan.load(Ordering::Relaxed)) != scan.number {
                continue;
            }
            self.keep(scan.number, scan.items.clone());
            batch(|| {
                self.forget_covers(&scan.items);
                self.scanning.set(false);
                self.missing.set(scan.missing);
                self.items.set(Rc::new(scan.items));
            });
            // What could not be read may be by now, though the books are
            // the same ones.
            if self.covers.with_untracked(|c| c.values().any(|made| !made)) {
                self.fill_covers()
            }
        }
    }
    /// The thumbnail of a book that was gone was removed (see [`Self::keep`]):
    /// whether one is there is known only for the books listed before too.
    pub(super) fn forget_covers(self, items: &[Item]) {
        let files =
            |items: &[Item]| -> HashSet<_> { items.iter().map(|i| self.cover_file(i)).collect() };
        let (old, new) = (self.items.with_untracked(|i| files(i)), files(items));
        let stays = |file: &PathBuf| old.contains(file) && new.contains(file);
        if self.covers.with_untracked(|c| !c.keys().all(stays)) {
            self.covers.update(|c| c.retain(|f, _| stays(f)))
        }
    }
    /// Asks for the thumbnails of all books; those there are stay.
    pub(super) fn fill_covers(self) {
        let rest = self.items.with_untracked(|i| i.iter().map(|i| self.request(i)).collect());
        self.kept.with(|k| k.thumbs.fill(rest))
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
    pub(super) fn keep(self, number: u64, items: Vec<Item>) {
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
        let answer =
            file_dialog().title("漫画のフォルダを登録").button_label("登録").open_folders();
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
        let wanted = self
            .covers
            .with_untracked(|c| wanted.into_iter().filter(|r| !c.contains_key(&r.file)).collect());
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
    /// A book of the shelf by its path as it was opened, with all that is known
    /// of it: taken back, it is on the shelf again as it was.
    pub(super) fn shelved(self, path: &Path) -> Option<Item> {
        untracked(|| {
            let path = self.on_shelf(path)?;
            self.items.with(|items| items.iter().find(|i| i.path == path).cloned())
        })
    }
    /// The same, or of one that is not there its name alone.
    pub(super) fn book_at(self, path: &Path) -> Item {
        self.shelved(path).unwrap_or_else(|| Item {
            path: path.into(),
            name: library::name(path),
            modified: 0,
            size: 0,
            cover: 0,
        })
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
}
