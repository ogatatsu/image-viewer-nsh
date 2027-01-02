//! What was done to the books' files: a line of JSON for each book, added at
//! the end of a file that is never shortened by itself.
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    Move,
    /// A move taken back.
    Undo,
    Delete,
    /// A deletion taken back.
    Restore,
    Rename,
    /// A name given back.
    Unname,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Seconds since 1970.
    pub at: u64,
    pub act: Act,
    /// Where the book was.
    pub from: PathBuf,
    /// Where it went, or was to go; nothing for one deleted or restored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<PathBuf>,
    /// Why it was not done, if so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// Another program may hold the file for a moment.
fn insist<T>(work: impl Fn() -> io::Result<T>) -> io::Result<T> {
    for wait in [20, 80, 200] {
        match work() {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(wait))
            }
            done => return done,
        }
    }
    work()
}
/// What is to go into the history. It stays here until it is there: also while
/// it is being written, which may fail.
#[derive(Clone, Default)]
pub struct Log(Arc<(Mutex<()>, Mutex<Waiting>)>);
#[derive(Default)]
struct Waiting {
    entries: Vec<Entry>,
    /// They could not be written when that was last tried.
    failed: bool,
}
impl Log {
    /// One at a time writes the file, or takes it away.
    fn turn(&self) -> MutexGuard<'_, ()> {
        self.0.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Never held for long, unlike the turn.
    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.0.1.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn push(&self, entries: Vec<Entry>) {
        self.waiting().entries.extend(entries)
    }
    pub fn is_empty(&self) -> bool {
        self.waiting().entries.is_empty()
    }
    /// Whether some of it could not be written.
    pub fn is_unsaved(&self) -> bool {
        let waiting = self.waiting();
        waiting.failed && !waiting.entries.is_empty()
    }
    /// Writes all that waits, once a write under way is done. Blocks.
    pub fn write(&self, path: &Path) {
        let _turn = self.turn();
        let entries = self.waiting().entries.clone();
        let done = add(path, &entries);
        let mut waiting = self.waiting();
        waiting.failed = done.is_err();
        match done {
            Ok(()) => drop(waiting.entries.drain(..entries.len())),
            Err(e) => log::warn!("history: {e}"),
        }
    }
    /// Clears the history, and what was still to go into it. Blocks.
    pub fn clear(&self, path: &Path) -> io::Result<()> {
        let _turn = self.turn();
        let many = self.waiting().entries.len();
        clear(path)?;
        self.waiting().entries.drain(..many);
        Ok(())
    }
}
/// Adds them at the end, all or none. Blocks.
fn add(path: &Path, entries: &[Entry]) -> io::Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file =
        insist(|| File::options().read(true).write(true).create(true).truncate(false).open(path))?;
    let mut lines = vec![];
    // A line a power cut left unfinished costs itself alone.
    let end = file.seek(SeekFrom::End(0))?;
    if end > 0 {
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            lines.push(b'\n')
        }
    }
    for entry in entries {
        serde_json::to_writer(&mut lines, entry)?;
        lines.push(b'\n')
    }
    append(&mut file, end, |file| file.write_all(&lines))
}
/// Writes after `end`. What a full drive cut short is taken away again: all
/// of it is written anew the next time.
fn append(
    file: &mut File,
    end: u64,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    file.seek(SeekFrom::Start(end))?;
    write(file).inspect_err(|_| {
        if let Err(e) = file.set_len(end) {
            log::warn!("history: {e}")
        }
    })
}
/// All of them, the latest first. A line that makes no sense is passed over.
/// Blocks.
pub fn read(path: &Path) -> io::Result<Vec<Entry>> {
    let bytes = match insist(|| std::fs::read(path)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        other => other?,
    };
    Ok(bytes.split(|b| *b == b'\n').rev().filter_map(|l| serde_json::from_slice(l).ok()).collect())
}
fn clear(path: &Path) -> io::Result<()> {
    match insist(|| std::fs::remove_file(path)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_being_written_waits_until_it_is() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let entry =
            |at| Entry { at, act: Act::Delete, from: "本.zip".into(), to: None, why: None };
        let log = Log::default();
        log.push(vec![entry(1)]);
        std::fs::write(&path, "").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        std::thread::scope(|s| {
            s.spawn(|| log.write(&path));
            std::thread::sleep(Duration::from_millis(50));
            assert!(!log.is_empty());
            // Another, as the app ends: it knows of what the first had.
            log.push(vec![entry(2)]);
            log.write(&path);
            assert!(log.is_unsaved());
        });
        drop(held);
        // Each goes in once, however many ask.
        std::thread::scope(|s| (0..4).for_each(|_| drop(s.spawn(|| log.write(&path)))));
        assert!(log.is_empty() && !log.is_unsaved());
        assert_eq!(read(&path).unwrap(), [entry(2), entry(1)]);
        log.push(vec![entry(3)]);
        log.clear(&path).unwrap();
        log.write(&path);
        assert_eq!(read(&path).unwrap(), []);
    }
    #[test]
    fn a_write_cut_short_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let entry =
            |at| Entry { at, act: Act::Delete, from: "本.zip".into(), to: None, why: None };
        add(&path, &[entry(1)]).unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut file = File::options().read(true).write(true).open(&path).unwrap();
        let cut = append(&mut file, before.len() as u64, |file| {
            file.write_all(&before)?;
            Err(io::ErrorKind::StorageFull.into())
        });
        assert!(cut.is_err());
        drop(file);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        add(&path, &[entry(2)]).unwrap();
        assert_eq!(read(&path).unwrap(), [entry(2), entry(1)]);
    }
    #[test]
    fn entries_add_up_and_a_torn_line_costs_only_itself() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/history.jsonl");
        assert_eq!(read(&path).unwrap(), []);
        let entry = |at, why: Option<&str>| Entry {
            at,
            act: Act::Move,
            from: "D:\\漫画\\本 1.zip".into(),
            to: Some("E:\\本 1.zip".into()),
            why: why.map(Into::into),
        };
        let deleted = Entry { act: Act::Delete, to: None, ..entry(3, None) };
        add(&path, &[entry(1, None), entry(2, Some("理由"))]).unwrap();
        let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"{\"at\":9,\"act\"").unwrap();
        drop(file);
        add(&path, std::slice::from_ref(&deleted)).unwrap();
        assert_eq!(read(&path).unwrap(), [deleted, entry(2, Some("理由")), entry(1, None)]);
        clear(&path).unwrap();
        clear(&path).unwrap();
        assert_eq!(read(&path).unwrap(), []);
    }
}
