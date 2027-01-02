//! Books on their way to the Recycle Bin, and back.
use super::notice::{Back, NAMED, Notice, listed};
use super::tabs::Tab;
use super::{State, now, same};
use crate::ask;
use crate::data::history::{Act, Entry};
use crate::data::library::{self, Item};
use crate::data::trash::{self, Binned, Failure, Kept as InBin, Plan};
use nsh_core::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

/// Books that were deleted, and what goes back with them.
pub(super) struct Deletion {
    books: Vec<Gone>,
    /// Their tabs, each with its place and at the page it showed.
    open: Open,
    /// The tab shown before, and the one after.
    was: Option<u64>,
    is: Option<u64>,
}
pub(super) struct Gone {
    book: Item,
    bin: Binned,
    /// It was on the shelf, not of a folder that is not registered.
    on_shelf: bool,
}
/// Books opened, with their tabs' places and the pages they showed.
type Open = Vec<(usize, Tab)>;
/// What deleting them is asked by.
fn question(books: &[Item], plans: &[Plan]) -> String {
    match books {
        // One picture opened by itself is its whole folder too.
        [one] if let Some(n) = plans[0].pictures() => {
            format!("「{}」の画像{n}枚を削除しますか？", one.name)
        }
        [one] => format!("「{}」を削除しますか？", one.name),
        many => format!("{}冊を削除しますか？", many.len()),
    }
}
/// Tells of the books that were not deleted, and why.
async fn tell_undeleted(failed: &[(&Item, Failure)]) {
    let names = listed(failed.iter().map(|(b, _)| b.name.as_str()), NAMED);
    let why: Vec<_> =
        [Failure::Torn, Failure::NoBin, Failure::Away, Failure::Changed, Failure::Other]
            .into_iter()
            .filter(|kind| failed.iter().any(|(_, f)| f == kind))
            .map(Failure::why)
            .collect();
    let why = why.join("\n");
    ask::tell(format!("{}冊を削除できませんでした", failed.len()), format!("{names}\n\n{why}"))
        .await
}
/// Tells of the books that did not come back, and why.
async fn tell_unrestored(failed: &[(&Item, InBin)]) {
    let about: Vec<_> = [InBin::Torn, InBin::Gone, InBin::Taken, InBin::Away, InBin::Other]
        .into_iter()
        .filter_map(|kind| {
            let names = failed.iter().filter(|(_, f)| *f == kind).map(|(b, _)| b.name.as_str());
            let names: Vec<_> = names.collect();
            let some = !names.is_empty();
            some.then(|| format!("{}\n{}", kind.why(), listed(names.into_iter(), NAMED)))
        })
        .collect();
    ask::tell(format!("{}冊をごみ箱から戻せませんでした", failed.len()), about.join("\n\n")).await
}
/// What deleting them does.
fn about(books: &[Item], plans: &[Plan]) -> String {
    let mut parts = vec![];
    if books.len() > 1 {
        parts.push(listed(books.iter().map(|b| b.name.as_str()), NAMED))
    }
    parts.push("ファイルをWindowsのごみ箱へ移します。ごみ箱から元に戻せます。".into());
    for plan in plans.iter().filter(|p| !p.is_folder && p.files.len() > 1) {
        let name = library::name(&plan.book);
        parts.push(format!(
            "「{name}」は分割RARのため、{}個のファイルをまとめて移します。",
            plan.files.len()
        ))
    }
    // The pictures that go with their folder, or out of it.
    let count = |keeps: bool| {
        plans
            .iter()
            .filter(|p| p.keeps_folder == keeps)
            .filter_map(|p| p.pictures())
            .reduce(|a, b| a + b)
    };
    if let Some(n) = count(false) {
        parts.push(format!("画像フォルダは、中の画像{n}枚ごとフォルダ全体を移します。"))
    }
    if let Some(n) = count(true) {
        parts.push(format!("ほかのファイルも入っている画像フォルダは、フォルダを残して中の画像{n}枚だけを移します。"))
    }
    parts.join("\n\n")
}

impl State {
    /// Asks, and moves the books' files to the Recycle Bin. `from` is the
    /// shelf they were chosen on, if they were.
    pub fn delete(self, books: Vec<Item>, from: Option<u64>) {
        if books.is_empty() || self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.kept.with(|k| {
            let _ = k.deletes.try_send((books, from));
        })
    }
    /// The same for an open one, by its path.
    pub fn delete_at(self, path: &Path) {
        self.delete(vec![self.book_at(path)], None)
    }
    pub(super) async fn delete_as_asked(
        self,
        asked: async_channel::Receiver<(Vec<Item>, Option<u64>)>,
    ) {
        while let Ok((books, from)) = asked.recv().await {
            self.ask_and_delete(books, from).await;
            self.busy.set(false)
        }
    }
    pub(super) async fn restore_as_asked(self, asked: async_channel::Receiver<Rc<Deletion>>) {
        while let Ok(gone) = asked.recv().await {
            self.restore(&gone).await;
            self.busy.set(false)
        }
    }
    async fn ask_and_delete(self, books: Vec<Item>, from: Option<u64>) {
        let Some(plans) = self.plans(&books).await else { return };
        // A folder whose pictures are gone, or that never had any.
        let (books, plans): (Vec<_>, Vec<_>) =
            books.into_iter().zip(plans).filter(|(_, p)| !p.files.is_empty()).unzip();
        if books.is_empty() {
            self.rescan();
            ask::tell(
                "削除できる画像がありません",
                "フォルダに画像がないか、フォルダを読み取れません。ファイルは何も移していません。",
            )
            .await;
            return;
        }
        let (title, about) = (question(&books, &plans), about(&books, &plans));
        if !ask::confirm(title, about, "キャンセル", "ごみ箱へ移す").await {
            return;
        }
        let was = self.active.get_untracked();
        let open = self.close_for_deletion(&books);
        let is = self.active.get_untracked();
        let done = self.recycle(&books, plans).await;
        let failed: Vec<_> =
            books.iter().zip(&done).filter_map(|(b, d)| Some((b, *d.as_ref().err()?))).collect();
        let deleted: Vec<_> = books
            .iter()
            .zip(&done)
            .filter_map(|(b, d)| {
                let on_shelf = self.items.with_untracked(|i| i.iter().any(|i| i.path == b.path));
                Some(Gone { book: b.clone(), bin: d.as_ref().ok()?.clone(), on_shelf })
            })
            .collect();
        let stays = |path: &Path| failed.iter().any(|(b, _)| same(&b.path, path));
        batch(|| {
            self.let_deleted_go(&deleted, if failed.is_empty() { from } else { None });
            // What is still there opens again, where it was among the others.
            self.reopen(&open, stays, was)
        });
        let closed: Open = open.into_iter().filter(|(_, t)| !stays(&t.path)).collect();
        self.rescan();
        // The window stays to tell of what did not go.
        if !failed.is_empty() {
            self.closing.set(false)
        }
        self.deleting.set(0);
        if !failed.is_empty() {
            tell_undeleted(&failed).await
        }
        let text = match &deleted[..] {
            _ if self.closing.get_untracked() => return,
            [] => return,
            [one] => format!("「{}」をごみ箱へ移しました", one.book.name),
            many => format!("{}冊をごみ箱へ移しました", many.len()),
        };
        let back = if deleted.iter().any(|d| d.bin.can_restore()) {
            Back::Restore(Rc::new(Deletion { books: deleted, open: closed, was, is }))
        } else {
            Back::Nothing
        };
        self.notice.set(Some(Notice { id: self.next_id(), text, back }))
    }
    /// Which files go with each of the books.
    async fn plans(self, books: &[Item]) -> Option<Vec<Plan>> {
        let registered = self.settings.with_untracked(|s| s.folders.clone());
        let paths: Vec<_> = books.iter().map(|b| b.path.clone()).collect();
        let no_settings = self.no_settings();
        let look = move || {
            let plan = |p: &PathBuf| {
                // Any of them may be registered then: their folders stay.
                let own = no_settings.then(|| p.clone());
                trash::plan(p, &registered.iter().cloned().chain(own).collect::<Vec<_>>())
            };
            paths.iter().map(plan).collect::<Vec<_>>()
        };
        blocking(look).await.ok()
    }
    /// Closes the books' tabs: an open book has its file open. What they were.
    fn close_for_deletion(self, books: &[Item]) -> Open {
        let open: Open = self.tabs.with_untracked(|t| {
            let of = |t: &Tab| books.iter().any(|b| same(&b.path, &t.path));
            t.iter().cloned().enumerate().filter(|(_, t)| of(t)).collect()
        });
        let open: Open = open.into_iter().map(|(place, tab)| (place, self.at_page(tab))).collect();
        batch(|| {
            self.notice.set(None);
            self.deleting.set(books.len());
            open.iter().for_each(|(_, t)| self.take_away(t.id))
        });
        open
    }
    /// Moves their files to the Recycle Bin, and notes that in the history.
    async fn recycle(self, books: &[Item], plans: Vec<Plan>) -> Vec<Result<Binned, Failure>> {
        let done = blocking(move || trash::recycle(plans)).await;
        let done = done.unwrap_or_else(|_| vec![Err(Failure::Other); books.len()]);
        let entries = books.iter().zip(&done).map(|(b, d)| Entry {
            at: now(),
            act: Act::Delete,
            from: b.path.clone(),
            to: None,
            why: d.as_ref().err().map(|f| f.why().into()),
        });
        self.log(entries.collect()).await;
        done
    }
    /// Takes the books that were deleted off the shelves and out of the tabs.
    /// On the shelf `done` choosing is over.
    fn let_deleted_go(self, deleted: &[Gone], done: Option<u64>) {
        let gone: HashSet<_> = deleted.iter().map(|d| d.book.path.clone()).collect();
        self.items.update(|i| {
            *i = Rc::new(i.iter().filter(|i| !gone.contains(&i.path)).cloned().collect())
        });
        for shelf in self.every_shelf() {
            shelf.forget(&gone, done == Some(shelf.id))
        }
        gone.iter().for_each(|path| self.forget_closed(path));
        // Opened again while it was on its way.
        for tab in self.tabs.get_untracked() {
            if gone.iter().any(|path| same(path, &tab.path)) {
                self.take_away(tab.id)
            }
        }
    }
    /// Takes the books of the last deletion out of the Recycle Bin, with
    /// their tabs. What is remembered of them was never forgotten.
    async fn restore(self, Deletion { books, open, was, is }: &Deletion) {
        batch(|| {
            self.restoring.set(true);
            self.deleting.set(books.len())
        });
        let bins: Vec<_> = books.iter().map(|b| b.bin.clone()).collect();
        let done = blocking(move || trash::restore(&bins)).await;
        let done = done.unwrap_or_else(|_| vec![Err(InBin::Other); books.len()]);
        let entries = books.iter().zip(&done).map(|(b, d)| Entry {
            at: now(),
            act: Act::Restore,
            from: b.book.path.clone(),
            to: None,
            why: d.err().map(|f| f.why().into()),
        });
        self.log(entries.collect()).await;
        let back: Vec<_> =
            books.iter().zip(&done).filter(|(_, d)| d.is_ok()).map(|(b, _)| b).collect();
        let failed: Vec<_> =
            books.iter().zip(&done).filter_map(|(b, d)| Some((&b.book, d.err()?))).collect();
        // A scan under way may not have seen them.
        self.rescan();
        batch(|| {
            // Their thumbnails may have been removed: they are looked for again.
            let covers: Vec<_> = back.iter().map(|b| self.cover_file(&b.book)).collect();
            self.covers.update(|c| {
                covers.iter().for_each(|f| {
                    c.remove(f);
                })
            });
            self.items.update(|items| {
                let new = back.iter().filter(|b| b.on_shelf).map(|b| &b.book);
                let new: Vec<_> = new.filter(|b| !items.iter().any(|i| i.path == b.path)).collect();
                *items = Rc::new(items.iter().chain(new).cloned().collect())
            });
            // Shown again if nothing else was chosen since.
            let stayed = self.active.get_untracked() == *is;
            let is_back = |path: &Path| back.iter().any(|b| same(&b.book.path, path));
            self.reopen(open, is_back, was.filter(|_| stayed))
        });
        // As in deleting.
        if !failed.is_empty() {
            self.closing.set(false)
        }
        batch(|| {
            self.deleting.set(0);
            self.restoring.set(false)
        });
        if !failed.is_empty() {
            tell_unrestored(&failed).await
        }
        let text = match &back[..] {
            [] => return,
            [one] => format!("「{}」を元の場所へ戻しました", one.book.name),
            many => format!("{}冊を元の場所へ戻しました", many.len()),
        };
        self.notice.set(Some(Notice { id: self.next_id(), text, back: Back::Nothing }))
    }
    /// Lets the deletion under way, or the way back of one, end, as the app is to: whether it still is
    /// then, as nothing is left to tell.
    pub async fn delete_to_close(self) -> bool {
        self.closing.set(true);
        while self.deleting.get_untracked() > 0 {
            timer(Duration::from_millis(20)).await
        }
        self.closing.get_untracked()
    }
}
