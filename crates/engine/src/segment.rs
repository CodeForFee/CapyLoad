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
    /// How far the open response reaches; it may go on past `end` when the next segment is free.
    granted: u64,
}

/// Dynamic segmentation: idle work first, otherwise steal half of the largest busy segment.
#[derive(Debug)]
pub struct Plan {
    segs: Vec<Seg>,
}

impl Plan {
    pub fn new(missing: &[(u64, u64)]) -> Self {
        Plan { segs: missing.iter().map(|&(pos, end)| Seg { pos, end, busy: false, granted: 0 }).collect() }
    }

    /// Idle work first; with `steal`, otherwise half of the largest busy segment.
    pub fn claim(&mut self, steal: bool) -> Option<usize> {
        if let Some(i) = self.segs.iter().position(|s| !s.busy && s.pos < s.end) {
            self.segs[i].busy = true;
            self.segs[i].granted = 0;
            // One long request instead of several short ones.
            self.absorb(i, u64::MAX);
            return Some(i);
        }
        if !steal {
            return None;
        }
        let i = (0..self.segs.len()).max_by_key(|&i| self.segs[i].end - self.segs[i].pos)?;
        let s = &mut self.segs[i];
        let left = s.end - s.pos;
        if left < 2 * MIN_SPLIT {
            return None;
        }
        let (mid, end) = (s.pos + left / 2, s.end);
        s.end = mid;
        self.segs.push(Seg { pos: mid, end, busy: true, granted: 0 });
        Some(self.segs.len() - 1)
    }

    /// Append free segments that start exactly where `id` ends, up to `limit`.
    fn absorb(&mut self, id: usize, limit: u64) {
        loop {
            let end = self.segs[id].end;
            let next = self.segs.iter().position(|s| !s.busy && s.pos == end && s.pos < s.end);
            let Some(j) = next.filter(|_| end < limit) else { return };
            let to = self.segs[j].end.min(limit);
            self.segs[j].pos = to;
            self.segs[id].end = to;
        }
    }

    /// A response for this segment is open and reaches up to `end`.
    pub fn grant(&mut self, id: usize, end: u64) {
        self.segs[id].granted = end;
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
        let s = &self.segs[id];
        if n >= s.end - s.pos && s.granted > s.end {
            // Nobody else is on the next piece (a split that could not connect, say): keep streaming.
            let limit = s.granted;
            self.absorb(id, limit);
        }
        let s = &mut self.segs[id];
        let m = n.min(s.end - s.pos);
        if m < n {
            // Dropped bytes put the stream ahead of `pos`: this response must never continue.
            s.granted = s.end;
        }
        let off = s.pos;
        s.pos += m;
        (off, m)
    }

    pub fn finished(&self) -> bool {
        self.segs.iter().all(|s| s.pos >= s.end)
    }

    /// The next byte of every segment a connection is working on, for the UI.
    pub fn heads(&self) -> Vec<u64> {
        self.segs.iter().filter(|s| s.busy && s.pos < s.end).map(|s| s.pos).collect()
    }

    /// `(next byte, end)` of every unfinished segment, for the UI.
    pub fn pending(&self) -> Vec<(u64, u64)> {
        self.segs.iter().filter(|s| s.pos < s.end).map(|s| (s.pos, s.end)).collect()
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
    fn heads_are_only_where_someone_writes() {
        let mut p = Plan::new(&[(0, 10), (20, 30), (40, 50)]);
        assert!(p.heads().is_empty(), "nobody writes yet");
        let a = p.claim(false).unwrap();
        p.grant(a, 10);
        p.take(a, 4);
        assert_eq!(p.heads(), [4]);
        p.release(a);
        assert!(p.heads().is_empty());
    }

    #[test]
    fn failed_split_costs_nothing() {
        let len = 8 * MIN_SPLIT;
        let mut p = Plan::new(&[(0, len)]);
        let a = p.claim(true).unwrap();
        p.grant(a, len);
        let b = p.claim(true).unwrap();
        assert_eq!(p.range(a), (0, len / 2));
        // The second connection never opened; the first one streams straight through.
        p.release(b);
        assert_eq!(p.take(a, len / 2 + 5), (0, len / 2 + 5));
        assert_eq!(p.take(a, len), (len / 2 + 5, len / 2 - 5));
        assert!(p.finished());
        // Free neighbours are asked for in one request.
        let mut p = Plan::new(&[(0, 10), (10, 20), (30, 40)]);
        let a = p.claim(true).unwrap();
        assert_eq!(p.range(a), (0, 20));
        // Never past what the response covers.
        p.grant(a, 20);
        p.take(a, 20);
        assert_eq!(p.range(a), (20, 20));
    }

    /// Each response is a stream with its own position; every accepted byte must land at that position.
    #[test]
    fn streams_never_lose_their_place() {
        let len = 32 << 20;
        let mut plan = Plan::new(&[(0, len)]);
        let mut done = Intervals::default();
        let mut live: Vec<(usize, u64, u64)> = Vec::new(); // segment, stream position, stream end
        let (mut accepted, mut rng) = (0u64, 7u64);
        while !plan.finished() {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let r = rng >> 33;
            if (live.is_empty() || (r % 4 == 0 && live.len() < 20))
                && let Some(id) = plan.claim(true)
            {
                if r % 3 == 0 {
                    plan.release(id); // refused
                } else {
                    let (pos, end) = plan.range(id);
                    plan.grant(id, end);
                    live.push((id, pos, end));
                }
            }
            if live.is_empty() {
                continue;
            }
            let k = r as usize % live.len();
            let (id, at, end) = live[k];
            let n = (r % 90_000).min(end - at);
            let (off, m) = plan.take(id, n);
            if m > 0 {
                assert_eq!(off, at, "bytes written to the wrong place");
            }
            done.insert(off, off + m);
            accepted += m;
            live[k].1 += n;
            let (pos, stop) = plan.range(id);
            if pos >= stop || live[k].1 == end || r % 29 == 0 {
                plan.release(id);
                live.swap_remove(k);
            }
        }
        assert_eq!(done.0, vec![(0, len)]);
        assert_eq!(accepted, len);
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
                match plan.claim(true) {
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
