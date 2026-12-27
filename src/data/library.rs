//! Finds the books under the registered folders.
use super::archive;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    /// Seconds since 1970.
    pub modified: u64,
    pub size: u64,
}

/// Every archive under `root`, and every folder that holds pictures itself.
/// `None` when the folder cannot be read (a drive that is not connected).
pub fn scan(root: &Path) -> Option<Vec<Item>> {
    std::fs::read_dir(root).ok()?;
    let mut out = vec![];
    walk(root, 0, &mut out);
    Some(out)
}
fn walk(dir: &Path, depth: usize, out: &mut Vec<Item>) {
    // Deep enough for any shelf, and an end to folders linked in a circle.
    if depth > 16 {
        return;
    }
    let mut pictures = false;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, Ok(kind)) = (entry.path(), entry.file_type()) else { continue };
        if kind.is_dir() {
            // What was deleted from the drive is not on the shelf.
            if entry.file_name().eq_ignore_ascii_case("$RECYCLE.BIN") {
                continue;
            }
            walk(&path, depth + 1, out);
        } else if archive::is_archive(&path) {
            out.extend(item(&path));
        } else {
            pictures |= archive::is_picture(&entry.file_name().to_string_lossy());
        }
    }
    if pictures {
        out.extend(item(dir));
    }
}
fn item(path: &Path) -> Option<Item> {
    let meta = std::fs::metadata(path).ok()?;
    Some(Item {
        path: path.into(),
        name: name(path),
        modified: meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs()),
        size: if meta.is_dir() { 0 } else { meta.len() },
    })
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
        for p in ["a.zip", "s/第1巻.cbz", "s/v2/1.jpg", "s/v2/2.jpg", "s/notes.txt", "t/x.txt", "$Recycle.Bin/S-1-5/$R1.zip"] {
            at(p);
        }
        let mut names: Vec<_> = scan(dir.path()).unwrap().into_iter().map(|i| i.name).collect();
        names.sort();
        assert_eq!(names, ["a", "v2", "第1巻"]);
        assert!(scan(&dir.path().join("gone")).is_none());
    }
}
