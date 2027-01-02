//! What is remembered: read as the app starts, written as it changes.
use super::State;
use crate::data::history::Entry;
use crate::data::store::{self, Paths, Record, Settings, Trouble};
use crate::keys::{self, Action, Changes};
use nsh_core::prelude::*;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(super) fn dirs() -> (Paths, Option<tempfile::TempDir>) {
    if let Some(dir) = std::env::var_os("IMAGE_VIEWER_DATA").map(PathBuf::from) {
        return (Paths { cache: dir.join("cache"), data: dir }, None);
    }
    if let (Some(data), Some(cache)) = (data_dir(), nsh_core::cache_dir()) {
        return (Paths { data, cache }, None);
    }
    let temp = tempfile::tempdir().expect("a directory for the run");
    let data = temp.path().to_owned();
    (Paths { cache: data.join("cache"), data }, Some(temp))
}
/// What the files that could not be made out are.
#[derive(Default)]
pub(super) struct Troubles {
    pub(super) unread: Vec<PathBuf>,
    pub(super) broken: Vec<(PathBuf, PathBuf)>,
}
impl Troubles {
    /// What the file says, or the default with its trouble noted.
    pub(super) fn load<T: serde::de::DeserializeOwned + Default>(&mut self, file: PathBuf) -> T {
        store::load(&file).unwrap_or_else(|trouble| {
            match trouble {
                Trouble::Held => self.unread.push(file),
                Trouble::Broken(aside) => self.broken.push((file, aside)),
            }
            T::default()
        })
    }
}

impl State {
    /// Saves a moment after it is asked for, once for all that ask meanwhile.
    pub(super) async fn save_as_asked(self, asked: async_channel::Receiver<()>) {
        while asked.recv().await.is_ok() {
            timer(Duration::from_millis(500)).await;
            while asked.try_recv().is_ok() {}
            if let Ok(done) = blocking(self.writing()).await {
                self.wrote(done)
            }
            self.log(vec![]).await
        }
    }
    /// Saves settings, record and favorites in a moment.
    pub fn save(self) {
        self.kept.with(|k| {
            let _ = k.save.try_send(());
        })
    }
    /// Saves them now, as the app is about to end, and says whether nothing is
    /// left unsaved. Blocks.
    pub fn save_now(self) -> bool {
        self.wrote(self.writing()());
        let (path, log) = self.kept.with(|k| (k.paths.history(), k.log.clone()));
        log.write(&path);
        self.note_unsaved();
        !self.unsaved.get_untracked()
    }
    /// Takes in what came of a save: `None` if a later one was done before.
    pub(super) fn wrote(self, done: Option<bool>) {
        if let Some(done) = done {
            self.kept.with(|k| k.unsaved = !done);
            self.note_unsaved()
        }
    }
    fn note_unsaved(self) {
        let unsaved = self.kept.with(|k| k.unsaved || k.log.is_unsaved());
        batch(|| {
            self.unsaved.set(unsaved);
            self.tell_unsaved.set(unsaved)
        })
    }
    /// The work of a save, with what there is to save now.
    pub(super) fn writing(self) -> impl FnOnce() -> Option<bool> + Send + 'static {
        let (paths, unread) = self.kept.with(|k| (k.paths.clone(), k.unread.clone()));
        let settings = self.settings.get_untracked();
        let reading = self.reading.with_untracked(|r| r.clone());
        let favorites = self.favorites.with_untracked(|f| f.clone());
        let (turn, saving) = self.kept.with(|k| {
            k.saves += 1;
            (k.saves, k.saving.clone())
        });
        // One at a time: a save under way ends before the last one is made.
        move || {
            let mut done = None;
            saving.take(turn, || {
                let free = |path: &PathBuf| !unread.contains(path);
                let all = [
                    Some(paths.favorites())
                        .filter(free)
                        .is_none_or(|p| store::save(&p, &favorites)),
                    Some(paths.settings()).filter(free).is_none_or(|p| store::save(&p, &settings)),
                    Some(paths.reading()).filter(free).is_none_or(|p| store::save(&p, &reading)),
                ];
                done = Some(!all.contains(&false))
            });
            done
        }
    }
    pub fn set(self, change: impl FnOnce(&mut Settings)) {
        self.settings.update(change);
        self.save()
    }
    pub fn change_keys(self, change: impl FnOnce(&mut Changes)) {
        self.set(|s| change(&mut s.keys))
    }
    /// The keys of a command, as a tip names them.
    pub fn key_names(self, action: Action) -> SharedString {
        let keys = self.keys.with(|k| keys::of(k, action));
        keys.into_iter().map(keys::label).collect::<Vec<_>>().join(" / ").into()
    }
    /// The first of them, as a menu names it.
    pub fn key_name(self, action: Action) -> SharedString {
        let keys = self.keys.with(|k| keys::of(k, action));
        keys.first().map(|k| keys::label(*k).into()).unwrap_or_default()
    }
    pub fn record(self, path: &Path) -> Record {
        self.reading.with_untracked(|r| r.get(path).cloned()).unwrap_or_else(|| Record {
            rtl: self.settings.with_untracked(|s| s.rtl),
            ..Default::default()
        })
    }
    pub fn set_record(self, path: &Path, record: Record) {
        if self.reading.with_untracked(|r| r.get(path) != Some(&record)) {
            self.reading.update(|r| {
                r.insert(path.into(), record);
            });
            self.save()
        }
    }
    /// Whether the settings are there but could not be read.
    pub(super) fn no_settings(self) -> bool {
        self.kept.with(|k| k.unread.contains(&k.paths.settings()))
    }
    /// What was lost to broken files, in words, and where these are kept.
    pub fn broken(self) -> Vec<(&'static str, PathBuf)> {
        self.kept.with(|k| {
            let name = |file: &PathBuf| match file {
                f if *f == k.paths.settings() => "登録したフォルダと設定",
                f if *f == k.paths.favorites() => "お気に入り",
                _ => "本ごとの読み方と、最後に読んだ日時",
            };
            k.broken.iter().map(|(file, aside)| (name(file), aside.clone())).collect()
        })
    }

    // What was done to the files.

    /// Adds them to the history, after those that could not be before.
    pub(super) async fn log(self, entries: Vec<Entry>) {
        let (path, log) = self.kept.with(|k| (k.paths.history(), k.log.clone()));
        log.push(entries);
        if log.is_empty() {
            return;
        }
        let _ = blocking(move || log.write(&path)).await;
        self.note_unsaved();
        self.logged.update(|n| *n += 1)
    }
    /// Clears the history, with what is still to go into it. Says whether it
    /// did: another program may hold the file.
    pub async fn clear_log(self) -> bool {
        let (path, log) = self.kept.with(|k| (k.paths.history(), k.log.clone()));
        let done = match blocking(move || log.clear(&path)).await {
            Ok(Ok(())) => true,
            other => {
                log::warn!("history: {other:?}");
                false
            }
        };
        self.note_unsaved();
        self.logged.update(|n| *n += 1);
        done
    }
    pub fn history_file(self) -> PathBuf {
        self.kept.with(|k| k.paths.history())
    }
}
