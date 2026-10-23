//! Bounded, sequence-numbered log used for API cursors (`?since=seq`).
//! Losses are visible: `dropped` counts entries evicted before being read
//! is not tracked per client, but `first_seq()` lets clients detect gaps.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

#[derive(Clone, Debug)]
pub struct SeqRing<T> {
    items: VecDeque<(u64, T)>,
    cap: usize,
    next: u64,
    pub evicted: u64,
}

impl<T: Clone> SeqRing<T> {
    /// The whole capacity is allocated here, once: pushes never reallocate, so
    /// steady-state memory is fixed at boot (growth by doubling needed old + new
    /// buffers at once and was the largest single heap spike on the ESP32-S2).
    pub fn new(cap: usize) -> Self {
        let cap = cap.max(1);
        SeqRing { items: VecDeque::with_capacity(cap), cap, next: 1, evicted: 0 }
    }

    /// Configured capacity (entries).
    pub fn capacity(&self) -> usize {
        self.cap
    }

    /// Bytes reserved for entries (excluding any heap owned by `T`).
    pub fn reserved_bytes(&self) -> usize {
        self.items.capacity() * core::mem::size_of::<(u64, T)>()
    }

    /// Borrowing iterator, oldest first (no clone).
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &(u64, T)> {
        self.items.iter()
    }

    /// Borrowing iterator over entries with seq >= `since` (no clone).
    pub fn iter_since(&self, since: u64) -> impl Iterator<Item = &(u64, T)> {
        let start = self.items.partition_point(|(s, _)| *s < since);
        self.items.iter().skip(start)
    }

    /// Append and return the assigned sequence number (starting at 1).
    pub fn push(&mut self, v: T) -> u64 {
        let s = self.next;
        self.next += 1;
        if self.items.len() == self.cap {
            self.items.pop_front();
            self.evicted += 1;
        }
        self.items.push_back((s, v));
        s
    }

    /// Sequence number the next push will get (use as cursor).
    pub fn next_seq(&self) -> u64 {
        self.next
    }

    pub fn first_seq(&self) -> u64 {
        self.items.front().map(|(s, _)| *s).unwrap_or(self.next)
    }

    /// Entries with seq >= `since`, at most `limit`.
    pub fn since(&self, since: u64, limit: usize) -> Vec<(u64, T)> {
        let start = self.items.partition_point(|(s, _)| *s < since);
        self.items.iter().skip(start).take(limit).cloned().collect()
    }

    pub fn last(&self) -> Option<&(u64, T)> {
        self.items.back()
    }

    pub fn get_mut(&mut self, seq: u64) -> Option<&mut T> {
        let i = self.items.binary_search_by_key(&seq, |(s, _)| *s).ok()?;
        Some(&mut self.items[i].1)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut (u64, T)> {
        self.items.iter_mut()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preallocated_and_borrowing() {
        let mut r = SeqRing::new(5);
        let cap0 = r.reserved_bytes();
        assert!(cap0 >= 5 * core::mem::size_of::<(u64, u32)>());
        for i in 0..20u32 {
            r.push(i);
        }
        assert_eq!(r.reserved_bytes(), cap0, "pushes never reallocate");
        let borrowed: Vec<u32> = r.iter_since(18).map(|(_, v)| *v).collect();
        let cloned: Vec<u32> = r.since(18, usize::MAX).into_iter().map(|(_, v)| v).collect();
        assert_eq!(borrowed, cloned);
        assert_eq!(r.iter().next_back().map(|(_, v)| *v), Some(19));
    }

    #[test]
    fn cursor_semantics() {
        let mut r = SeqRing::new(3);
        for i in 0..5 {
            r.push(i);
        }
        assert_eq!(r.first_seq(), 3);
        assert_eq!(r.next_seq(), 6);
        assert_eq!(r.evicted, 2);
        let v: Vec<_> = r.since(0, 10).into_iter().map(|(_, x)| x).collect();
        assert_eq!(v, [2, 3, 4]);
        assert_eq!(r.since(5, 10).len(), 1);
        assert!(r.since(6, 10).is_empty());
        *r.get_mut(4).unwrap() = 99;
        assert_eq!(r.since(4, 1)[0].1, 99);
    }
}
