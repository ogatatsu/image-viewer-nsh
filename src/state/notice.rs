//! What the last move or deletion came to, and taking it back.
use super::State;
use super::delete::Deletion;
use super::moves::{Move, Trip};
use nsh_core::prelude::*;
use std::rc::Rc;

/// What the last move or deletion came to.
#[derive(Clone)]
pub struct Notice {
    pub id: u64,
    pub text: String,
    pub(super) back: Back,
}
/// What "undo" does.
#[derive(Clone)]
pub(super) enum Back {
    Nothing,
    /// The books moved, each on its way back.
    Move(Rc<Vec<Trip>>),
    Restore(Rc<Deletion>),
}
impl Notice {
    pub fn can_undo(&self) -> bool {
        !matches!(self.back, Back::Nothing)
    }
}
/// How many books a question names.
pub(super) const NAMED: usize = 5;
/// Some names, one on a line, and how many more there are than `most`.
pub fn listed<'a>(names: impl ExactSizeIterator<Item = &'a str>, most: usize) -> String {
    let rest = names.len().saturating_sub(most);
    let mut lines: Vec<_> = names.take(most).map(|n| format!("・{n}")).collect();
    if rest > 0 {
        lines.push(format!("ほか{rest}冊"))
    }
    lines.join("\n")
}

impl State {
    /// Takes the books of the last move or deletion back to where they were.
    pub fn undo(self) {
        let Some(notice) = self.notice.get_untracked() else { return };
        match notice.back {
            Back::Nothing => {}
            Back::Move(books) => {
                self.send_off(Move { books: books.to_vec(), from: None, undo: true })
            }
            Back::Restore(gone) => {
                if self.busy.get_untracked() {
                    return;
                }
                batch(|| {
                    self.busy.set(true);
                    self.notice.set(None)
                });
                self.kept.with(|k| {
                    let _ = k.restores.try_send(gone);
                })
            }
        }
    }
}
