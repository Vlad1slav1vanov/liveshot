use super::{Editor, Mark, annotation::Shape};
use std::sync::atomic::{AtomicU64, Ordering};

fn next_preview_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy)]
enum Change {
    Initial,
    Append { from: u64 },
    Undo { from: u64 },
}

pub(super) struct History {
    pub(super) marks: Vec<Mark>,
    revision: u64,
    change: Change,
}

impl History {
    pub(super) fn new() -> Self {
        Self {
            marks: Vec::new(),
            revision: next_preview_revision(),
            change: Change::Initial,
        }
    }
}

impl Editor {
    pub fn finish(&mut self) {
        if let Some(mut mark) = self.draft.take()
            && !matches!(&mark.shape, Shape::Text(_,s) if s.is_empty())
        {
            if let Shape::Pen(stroke) = &mut mark.shape {
                stroke.finish();
            }
            self.history.marks.push(mark);
            self.history.change = Change::Append {
                from: self.history.revision,
            };
            self.history.revision = next_preview_revision();
        }
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.draft.is_some() || !self.history.marks.is_empty()
    }

    pub fn undo(&mut self) {
        if self.draft.take().is_some() {
            return;
        }
        if self.history.marks.pop().is_none() {
            return;
        }

        // If a mark was committed and undone between frames, the old image
        // is still exact. Reuse its revision without manufacturing a new one.
        let previous = self.history.revision;
        self.history.revision = match self.history.change {
            Change::Append { from } => from,
            _ => next_preview_revision(),
        };
        self.history.change = Change::Undo { from: previous };
    }

    pub(crate) fn appended_mark(&self, revision: u64) -> Option<&Mark> {
        match self.history.change {
            Change::Append { from } if from == revision => self.history.marks.last(),
            _ => None,
        }
    }

    pub(crate) fn undoes(&self, revision: u64) -> bool {
        matches!(self.history.change, Change::Undo { from } if from == revision)
    }

    pub fn cancel_draft(&mut self) {
        self.draft = None;
    }

    pub fn has_committed_marks(&self) -> bool {
        !self.history.marks.is_empty()
    }

    pub fn committed_revision(&self) -> u64 {
        self.history.revision
    }
}
