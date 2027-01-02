//! What the app remembers: settings, how books are read and the last scan.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeSet, HashMap};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Name,
    Updated,
    Read,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub folders: Vec<PathBuf>,
    /// How a new shelf is ordered.
    pub sort: Sort,
    /// Two pages side by side.
    pub double: bool,
    /// How a book not read before is read: from the right.
    pub rtl: bool,
    /// The shelf shows the details of the book in focus.
    pub details: bool,
    /// The commands' keys that are not the first ones.
    pub keys: crate::keys::Changes,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            folders: vec![],
            sort: Sort::Name,
            double: true,
            rtl: true,
            details: true,
            keys: Default::default(),
        }
    }
}
/// How a book is read, and when it last was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// Seconds since 1970.
    pub read: u64,
    pub rtl: bool,
    pub cover_alone: bool,
}
impl Default for Record {
    fn default() -> Self {
        Self { read: 0, rtl: true, cover_alone: true }
    }
}
pub type Reading = HashMap<PathBuf, Record>;
/// The books marked as favorites. One whose file is gone stays: the file may
/// come back, from the Recycle Bin or with its drive.
pub type Favorites = BTreeSet<PathBuf>;

/// Where everything is kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Paths {
    pub data: PathBuf,
    pub cache: PathBuf,
}
impl Paths {
    pub fn thumbs(&self) -> PathBuf {
        self.cache.join("thumbs")
    }
    pub fn spools(&self) -> PathBuf {
        self.cache.join("unpacked")
    }
    pub fn settings(&self) -> PathBuf {
        self.data.join("settings.json")
    }
    pub fn reading(&self) -> PathBuf {
        self.data.join("reading.json")
    }
    pub fn favorites(&self) -> PathBuf {
        self.data.join("favorites.json")
    }
    pub fn history(&self) -> PathBuf {
        self.data.join("history.jsonl")
    }
    pub fn shelf(&self) -> PathBuf {
        self.cache.join("shelf.json")
    }
}

/// Why a file that is there says nothing.
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// It must not be written over: it could not be read (another program
    /// holds it), or not be put aside.
    Held,
    /// Its contents made no sense. It is kept beside under this name, and
    /// may be written anew.
    Broken(PathBuf),
}
/// Reads a file [`save`] wrote, or the default when there is none.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> Result<T, Trouble> {
    let bytes = match read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        other => other.map_err(|e| {
            log::warn!("{}: {e}", path.display());
            Trouble::Held
        })?,
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(value),
        Err(e) => {
            log::warn!("{}: {e}", path.display());
            // Beside those of earlier times, not over them.
            let mut names =
                std::iter::once("broken".into()).chain((2..).map(|n| format!("broken{n}")));
            let aside = names.by_ref().map(|n| path.with_extension(n)).find(|p| !p.exists());
            let aside = aside.ok_or(Trouble::Held)?;
            std::fs::rename(path, &aside).map_err(|_| Trouble::Held)?;
            Err(Trouble::Broken(aside))
        }
    }
}
/// A virus scanner or a backup holds a file for a moment only.
fn read(path: &Path) -> io::Result<Vec<u8>> {
    for wait in [20, 80, 200, 500] {
        match std::fs::read(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                std::thread::sleep(std::time::Duration::from_millis(wait))
            }
            done => return done,
        }
    }
    std::fs::read(path)
}
/// Says whether the file has it. One that has it already is left alone:
/// writing takes a moment on the drive. Blocks.
pub fn save<T: Serialize>(path: &Path, value: &T) -> bool {
    let write = || -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(value)?;
        if std::fs::read(path).is_ok_and(|there| there == bytes) {
            return Ok(());
        }
        for wait in [20, 80, 200] {
            // One that holds the old file is done in a moment, a full drive
            // is not.
            match replace(path, &bytes, true) {
                Err(e) if e.kind() != io::ErrorKind::StorageFull => {
                    std::thread::sleep(std::time::Duration::from_millis(wait))
                }
                done => return done,
            }
        }
        replace(path, &bytes, true)
    };
    write().inspect_err(|e| log::warn!("{}: {e}", path.display())).is_ok()
}
/// Work that several threads do on the same files: one at a time, and none
/// after what was asked for later.
#[derive(Clone, Default)]
pub struct Turns(std::sync::Arc<std::sync::Mutex<u64>>);
impl Turns {
    /// Does the work numbered `turn`, unless a later one was already done.
    pub fn take(&self, turn: u64, work: impl FnOnce()) {
        let mut last = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if turn > *last {
            *last = turn;
            work()
        }
    }
}

/// Writes the whole file or leaves the old one.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, bytes, false)
}
/// The same; `flush` holds also through a power cut, which may otherwise
/// leave the new name with nothing in it. That takes a moment.
fn replace(path: &Path, bytes: &[u8], flush: bool) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("part");
    let mut file = std::fs::File::create(&part)?;
    file.write_all(bytes)?;
    if flush {
        file.sync_all()?
    }
    drop(file);
    std::fs::rename(&part, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_older_save_does_not_follow_a_newer_one() {
        let (turns, mut done) = (Turns::default(), vec![]);
        for turn in [1, 3, 2, 4] {
            turns.take(turn, || done.push(turn))
        }
        assert_eq!(done, [1, 3, 4]);
    }
    #[test]
    fn settings_survive_and_broken_files_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/settings.json");
        let settings = Settings { folders: vec!["D:\\漫画".into()], ..Default::default() };
        save(&path, &settings);
        assert_eq!(load::<Settings>(&path).unwrap(), settings);
        // Each under a name of its own.
        for (text, name) in [("{", "broken"), ("", "broken2")] {
            std::fs::write(&path, text).unwrap();
            let aside = path.with_extension(name);
            assert_eq!(load::<Settings>(&path), Err(Trouble::Broken(aside.clone())));
            assert_eq!(std::fs::read_to_string(aside).unwrap(), text);
        }
        // It is gone from its place now, which is no error.
        assert_eq!(load::<Settings>(&path).unwrap(), Settings::default());
    }
    #[test]
    fn what_has_not_changed_is_not_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = Settings::default();
        assert!(save(&path, &settings));
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        let written = || std::fs::metadata(&path).unwrap().modified().unwrap() != old;
        assert!(save(&path, &settings) && !written());
        settings.rtl = !settings.rtl;
        assert!(save(&path, &settings) && written());
        assert_eq!(load::<Settings>(&path).unwrap(), settings);
        // One that is gone is there again.
        std::fs::remove_file(&path).unwrap();
        assert!(save(&path, &settings) && path.exists());
    }
    #[test]
    fn a_file_held_by_another_program_is_waited_for_or_an_error() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let settings = Settings { folders: vec!["D:\\漫画".into()], ..Default::default() };
        save(&path, &settings);
        let hold = || std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let held = hold();
        assert!(load::<Settings>(&path).is_err());
        drop(held);
        let held = hold();
        let freed = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            drop(held)
        });
        assert_eq!(load::<Settings>(&path).unwrap(), settings);
        freed.join().unwrap();
    }
}
