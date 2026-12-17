//! Undo and Redo by snapshots: before a change the caller pushes what it was, Undo swaps what is
//! now for the last one pushed (and keeps what is now for Redo). Any value that clones will do
//! (a graph, a record), so a panel has a stack of its own, apart from the map's.

/// How many steps are kept, the oldest dropped past it.
const CAP: usize = 100;

pub(in crate::mapedit) struct UndoStack<T> {
    undo: Vec<T>,
    redo: Vec<T>,
    cap: usize,
}

impl<T> Default for UndoStack<T> {
    fn default() -> Self {
        UndoStack { undo: vec![], redo: vec![], cap: CAP }
    }
}

impl<T> UndoStack<T> {
    /// What it was before a change: one step back. What was undone can't be redone after it.
    pub fn push(&mut self, before: T) {
        self.undo.push(before);
        if self.undo.len() > self.cap {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// One step back: `now` becomes what it was (and is kept for Redo); false when there's none.
    pub fn undo(&mut self, now: &mut T) -> bool {
        let Some(before) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(now, before));
        true
    }

    /// One step forward again, after an Undo; false when there's none.
    pub fn redo(&mut self, now: &mut T) -> bool {
        let Some(after) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(now, after));
        true
    }

    /// How many steps back and forward there are.
    pub fn depths(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_swap_the_snapshots() {
        let mut s = UndoStack::default();
        let mut now = 1;
        assert!(!s.undo(&mut now) && !s.redo(&mut now), "nothing to undo or redo");
        for v in [2, 3] {
            s.push(now);
            now = v;
        }
        assert!(s.undo(&mut now));
        assert_eq!((now, s.depths()), (2, (1, 1)));
        assert!(s.undo(&mut now));
        assert_eq!(now, 1);
        assert!(!s.undo(&mut now));
        assert!(s.redo(&mut now) && s.redo(&mut now));
        assert_eq!((now, s.depths()), (3, (2, 0)));
        // a change after an Undo drops what could be redone
        s.undo(&mut now);
        s.push(now);
        now = 9;
        assert_eq!(s.depths(), (2, 0));
        assert!(!s.redo(&mut now));
    }

    #[test]
    fn the_oldest_step_goes_past_the_cap() {
        let mut s = UndoStack { cap: 3, ..Default::default() };
        let mut now = 0;
        for v in 1..=5 {
            s.push(now);
            now = v;
        }
        assert_eq!(s.depths(), (3, 0));
        while s.undo(&mut now) {}
        assert_eq!(now, 2, "steps 0 and 1 dropped");
    }
}
