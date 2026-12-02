//! Pure bookkeeping: which bytes are done, and which connection fetches what.
use serde::{Deserialize, Serialize};

/// Below this a segment is not worth a second connection.
pub const MIN_SPLIT: u64 = 256 * 1024;

/// Sorted, non-overlapping, half-open byte ranges.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Intervals(pub Vec<(u64, u64)>);

impl Intervals {
    pub fn insert(&mut self, mut start: u64, mut end: u64) {
        if start >= end {
            return;
        }
        // Everything in lo..hi touches or overlaps the new range and is merged into it.
        let lo = self.0.partition_point(|r| r.1 < start);
        let hi = self.0.partition_point(|r| r.0 <= end);
        if lo < hi {
            start = start.min(self.0[lo].0);
            end = end.max(self.0[hi - 1].1);
        }
        self.0.splice(lo..hi, [(start, end)]);
    }

    pub fn total(&self) -> u64 {
        self.0.iter().map(|r| r.1 - r.0).sum()
    }

    /// Ranges of `0..len` not covered yet.
    pub fn missing(&self, len: u64) -> Vec<(u64, u64)> {
        let mut out = Vec::new();
        let mut at = 0;
        for &(s, e) in &self.0 {
            if s > at {
                out.push((at, s.min(len)));
            }
            at = at.max(e);
        }
        if at < len {
            out.push((at, len));
        }
        out
    }

    /// False for anything a damaged or hostile journal could contain.
    pub fn is_valid(&self, len: u64) -> bool {
        self.0.iter().all(|r| r.0 < r.1 && r.1 <= len) && self.0.windows(2).all(|w| w[0].1 < w[1].0)
    }
}

#[derive(Clone, Debug)]
struct Seg {
    pos: u64,
    end: u64,
    busy: bool,
}

/// Dynamic segmentation: idle work first, otherwise steal half of the largest busy segment.
#[derive(Debug)]
pub struct Plan {
    segs: Vec<Seg>,
}

impl Plan {
    pub fn new(missing: &[(u64, u64)]) -> Self {
        Plan { segs: missing.iter().map(|&(pos, end)| Seg { pos, end, busy: false }).collect() }
    }

    pub fn claim(&mut self) -> Option<usize> {
        if let Some(i) = self.segs.iter().position(|s| !s.busy && s.pos < s.end) {
            self.segs[i].busy = true;
            return Some(i);
        }
        let i = (0..self.segs.len()).max_by_key(|&i| self.segs[i].end - self.segs[i].pos)?;
        let s = &mut self.segs[i];
        let left = s.end - s.pos;
        if left < 2 * MIN_SPLIT {
            return None;
        }
        let (mid, end) = (s.pos + left / 2, s.end);
        s.end = mid;
        self.segs.push(Seg { pos: mid, end, busy: true });
        Some(self.segs.len() - 1)
    }

    pub fn release(&mut self, id: usize) {
        self.segs[id].busy = false;
    }

    /// `(next byte, exclusive end)`; the end can shrink while a connection runs.
    pub fn range(&self, id: usize) -> (u64, u64) {
        (self.segs[id].pos, self.segs[id].end)
    }

    /// Accept up to `n` received bytes; returns `(file offset, accepted)`.
    pub fn take(&mut self, id: usize, n: u64) -> (u64, u64) {
        let s = &mut self.segs[id];
        let n = n.min(s.end - s.pos);
        let off = s.pos;
        s.pos += n;
        (off, n)
    }

    pub fn finished(&self) -> bool {
        self.segs.iter().all(|s| s.pos >= s.end)
    }

    /// `(next byte, end)` of every running segment, for the UI.
    pub fn active(&self) -> Vec<(u64, u64)> {
        self.segs.iter().filter(|s| s.busy && s.pos < s.end).map(|s| (s.pos, s.end)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervals_merge_and_complement() {
        let mut iv = Intervals::default();
        for (s, e) in [(10, 20), (30, 40), (20, 30), (0, 5), (50, 50), (35, 60)] {
            iv.insert(s, e);
        }
        assert_eq!(iv.0, vec![(0, 5), (10, 60)]);
        assert_eq!(iv.total(), 55);
        assert_eq!(iv.missing(70), vec![(5, 10), (60, 70)]);
        assert!(iv.is_valid(60) && !iv.is_valid(59));
        assert!(!Intervals(vec![(5, 9), (3, 4)]).is_valid(10));
    }

    #[test]
    fn plan_covers_every_byte_once_under_random_stealing() {
        let len = 64 << 20;
        let mut plan = Plan::new(&[(0, 1000), (5000, len)]);
        let mut done = Intervals::default();
        let mut owned = Vec::new();
        let (mut accepted, mut rng) = (0u64, 1u64);
        loop {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let r = rng >> 33;
            if owned.len() < 40 && (r % 3 == 0 || owned.is_empty()) {
                match plan.claim() {
                    Some(id) => owned.push(id),
                    None if owned.is_empty() => break,
                    None => {}
                }
            }
            if owned.is_empty() {
                continue;
            }
            let k = r as usize % owned.len();
            let (off, n) = plan.take(owned[k], r % 200_000);
            done.insert(off, off + n);
            accepted += n;
            let (pos, end) = plan.range(owned[k]);
            if pos == end || r % 17 == 0 {
                plan.release(owned.swap_remove(k));
            }
        }
        assert!(plan.finished());
        assert_eq!(done.0, vec![(0, 1000), (5000, len)]);
        assert_eq!(accepted, done.total(), "no byte may be fetched twice");
    }
}
