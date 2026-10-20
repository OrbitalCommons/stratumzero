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
    pub fn new(cap: usize) -> Self {
        SeqRing { items: VecDeque::with_capacity(cap.min(64)), cap: cap.max(1), next: 1, evicted: 0 }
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
