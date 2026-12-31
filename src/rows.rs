//! What a `List` shows, for lists that change while they are on the screen.

use matrix_sdk_ui::eyeball_im::Vector;
use uxide::prelude::*;

/// The items, and how many there are in a signal of its own that changes after them. When one
/// signal does both on iOS, the table loads its rows again in the middle of the update, and a row
/// that had still to change keeps its old content (see UXIDE-NOTES.md).
pub struct Rows<T: 'static> {
    items: Signal<Vector<T>>,
    count: Signal<usize>,
}

impl<T> Clone for Rows<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Rows<T> {}

impl<T: Clone + 'static> Rows<T> {
    pub fn new() -> Self {
        Self {
            items: signal(Vector::new()),
            count: signal(0),
        }
    }

    pub fn update(self, change: impl FnOnce(&mut Vector<T>)) {
        self.items.update(change);
        self.count.set(self.items.with_untracked(Vector::len));
    }

    /// For the `count` of the list.
    pub fn count(self) -> usize {
        self.count.get()
    }

    pub fn with<R>(self, read: impl FnOnce(&Vector<T>) -> R) -> R {
        self.items.with(read)
    }

    pub fn get(self, index: usize) -> Option<T> {
        self.with(|items| items.get(index).cloned())
    }
}
