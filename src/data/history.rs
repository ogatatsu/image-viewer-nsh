//! What was done to the books' files: a line of JSON for each book, added at
//! the end of a file that is never shortened by itself.
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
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
/// Adds them at the end. Blocks.
pub fn add(path: &Path, entries: &[Entry]) -> io::Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file =
        insist(|| std::fs::OpenOptions::new().read(true).append(true).create(true).open(path))?;
    let mut lines = vec![];
    // A line a power cut left unfinished costs itself alone.
    if file.seek(SeekFrom::End(0))? > 0 {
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
    file.write_all(&lines)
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
pub fn clear(path: &Path) -> io::Result<()> {
    match insist(|| std::fs::remove_file(path)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
