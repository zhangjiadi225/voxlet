//! Budgeted sparse contributor store for linear-sampled 2D form lineage.
use serde::{Deserialize, Serialize};

const ENTRY_BYTES: usize = std::mem::size_of::<([u16; 2], [u16; 2])>();
const INITIAL_CAPACITY: usize = 16;

fn valid_rect(origin: [u16; 2], size: [u32; 2]) -> bool {
    size[0] > 0
        && size[1] > 0
        && u32::from(origin[0])
            .checked_add(size[0])
            .is_some_and(|end| end <= u32::from(u16::MAX))
        && u32::from(origin[1])
            .checked_add(size[1])
            .is_some_and(|end| end <= u32::from(u16::MAX))
}

/// Budgeted sparse `(dst_local, src_local)` contributor table for linear raster coverage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Coverage {
    pairs: Vec<([u16; 2], [u16; 2])>,
    #[serde(skip)]
    limit: usize,
    #[serde(skip)]
    sorted_prefix: usize,
}

impl Coverage {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            pairs: Vec::new(),
            limit,
            sorted_prefix: 0,
        }
    }

    pub(super) fn record(
        &mut self,
        dst_canvas: [u16; 2],
        src_local: [u16; 2],
    ) -> Result<(), String> {
        let pair = (dst_canvas, src_local);
        if self.pairs.last() == Some(&pair) {
            return Ok(());
        }
        // Once compacted, skip duplicates already in the canonical sorted prefix
        // without refilling the unsorted tail or re-sorting at budget.
        if self.sorted_prefix > 0
            && self.pairs[..self.sorted_prefix]
                .binary_search(&pair)
                .is_ok()
        {
            return Ok(());
        }
        let max_pairs = self.limit / ENTRY_BYTES;
        if self.pairs.len() >= max_pairs {
            if max_pairs == 0 {
                return Err("form coverage trace exceeds byte budget".into());
            }
            if self.sorted_prefix < self.pairs.len() {
                self.pairs.sort_unstable();
                self.pairs.dedup();
                self.sorted_prefix = self.pairs.len();
                if self.pairs.binary_search(&pair).is_ok() {
                    return Ok(());
                }
            }
            if self.pairs.len() >= max_pairs {
                return Err("form coverage trace exceeds byte budget".into());
            }
        }
        if self.pairs.len() == self.pairs.capacity() {
            let cap = self.pairs.capacity();
            let target = if cap == 0 {
                INITIAL_CAPACITY.min(max_pairs)
            } else {
                cap.saturating_mul(2).min(max_pairs)
            };
            let additional = target.saturating_sub(self.pairs.len());
            self.pairs.reserve_exact(additional);
        }
        self.pairs.push(pair);
        Ok(())
    }

    pub(super) fn finish(&mut self, origin: [u16; 2], size: [u32; 2]) -> Result<(), String> {
        if !valid_rect(origin, size) {
            return Err("invalid tile bounds for coverage trace".into());
        }
        self.pairs.retain_mut(|(dst, _)| {
            let Some(x) = dst[0].checked_sub(origin[0]) else {
                return false;
            };
            let Some(y) = dst[1].checked_sub(origin[1]) else {
                return false;
            };
            if u32::from(x) < size[0] && u32::from(y) < size[1] {
                *dst = [x, y];
                true
            } else {
                false
            }
        });
        self.pairs.sort_unstable();
        self.pairs.dedup();
        self.pairs.shrink_to_fit();
        self.limit = 0;
        self.sorted_prefix = 0;
        if self.pairs.is_empty() {
            return Err("form coverage trace has no contributors".into());
        }
        Ok(())
    }

    pub(super) fn sources(&self, dst_local: [u16; 2]) -> impl Iterator<Item = [u16; 2]> + '_ {
        let start = self.pairs.partition_point(|&(dst, _)| dst < dst_local);
        let end = start + self.pairs[start..].partition_point(|&(dst, _)| dst == dst_local);
        self.pairs[start..end].iter().map(|&(_, src)| src)
    }

    pub(super) fn valid(&self, old_size: [u32; 2], new_size: [u32; 2]) -> bool {
        if self.pairs.is_empty() {
            return false;
        }
        let mut prev: Option<([u16; 2], [u16; 2])> = None;
        for &(dst, src) in &self.pairs {
            if u32::from(dst[0]) >= new_size[0]
                || u32::from(dst[1]) >= new_size[1]
                || u32::from(src[0]) >= old_size[0]
                || u32::from(src[1]) >= old_size[1]
                || prev.is_some_and(|p| p >= (dst, src))
            {
                return false;
            }
            prev = Some((dst, src));
        }
        true
    }

    pub(super) fn byte_cost(&self) -> usize {
        self.pairs.capacity().saturating_mul(ENTRY_BYTES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finish_trims_localizes_dedups_queries_and_roundtrips() {
        let mut a = Coverage::new(1024);
        for (dst, src) in [
            ([1, 2], [0, 0]),
            ([4, 3], [2, 1]),
            ([4, 3], [2, 1]),
            ([3, 2], [1, 0]),
            ([4, 3], [0, 1]),
            ([3, 2], [1, 0]),
            ([6, 3], [0, 0]),
            ([4, 5], [0, 0]),
        ] {
            a.record(dst, src).unwrap();
        }
        a.finish([2, 2], [4, 3]).unwrap();

        let mut b = Coverage::new(256);
        for (dst, src) in [([3, 2], [1, 0]), ([4, 3], [0, 1]), ([4, 3], [2, 1])] {
            b.record(dst, src).unwrap();
        }
        b.finish([2, 2], [4, 3]).unwrap();

        assert_eq!(a, b);
        assert!(a.valid([3, 2], [4, 3]));
        assert_eq!(a.sources([1, 0]).collect::<Vec<_>>(), vec![[1, 0]]);
        assert_eq!(a.sources([2, 1]).collect::<Vec<_>>(), vec![[0, 1], [2, 1]]);
        assert_eq!(
            a.sources([0, 0]).collect::<Vec<_>>(),
            Vec::<[u16; 2]>::new()
        );
        assert_eq!(
            a.sources([9, 9]).collect::<Vec<_>>(),
            Vec::<[u16; 2]>::new()
        );
        assert_eq!(a.byte_cost(), a.pairs.capacity() * ENTRY_BYTES);

        let decoded: Coverage = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
        assert_eq!(decoded, a);

        let mut value = serde_json::to_value(&a).unwrap();
        assert!(value.get("limit").is_none());
        assert!(value.get("sorted_prefix").is_none());
        value["limit"] = json!(64);
        assert!(serde_json::from_value::<Coverage>(value).is_err());

        let mut with_prefix = serde_json::to_value(&a).unwrap();
        with_prefix["sorted_prefix"] = json!(1);
        assert!(serde_json::from_value::<Coverage>(with_prefix).is_err());
    }

    #[test]
    fn budget_bounds_capacity_and_rejects_overflow() {
        for limit in [0, ENTRY_BYTES - 1] {
            let mut empty = Coverage::new(limit);
            assert!(empty.record([0, 0], [0, 0]).is_err());
            assert_eq!(empty.byte_cost(), 0);
        }

        let limit = 3 * ENTRY_BYTES + 3;
        let mut cov = Coverage::new(limit);
        for (dst, src) in [
            ([2, 0], [1, 0]),
            ([0, 0], [0, 0]),
            ([0, 0], [0, 0]),
            ([1, 0], [0, 1]),
            ([2, 0], [1, 0]),
        ] {
            cov.record(dst, src).unwrap();
            assert!(cov.byte_cost() <= limit);
        }
        assert!(cov.record([3, 0], [1, 1]).is_err());
        assert!(cov.byte_cost() <= limit);
    }

    #[test]
    fn repeated_duplicates_at_budget_do_not_refill_or_resort_prefix() {
        let max_pairs = 64;
        let limit = max_pairs * ENTRY_BYTES;
        let mut cov = Coverage::new(limit);

        // Fill to max_pairs with 32 unique pairs recorded twice without consecutive duplicates.
        for _ in 0..2 {
            for i in 0..32u16 {
                cov.record([i, 0], [i, 0]).unwrap();
            }
        }
        assert_eq!(cov.pairs.len(), max_pairs);
        assert_eq!(cov.sorted_prefix, 0);

        // First duplicate at budget compacts the store; subsequent duplicates hit the sorted
        // prefix without refilling pairs.
        for round in 0..200u16 {
            for i in 0..32u16 {
                let x = (i + round) % 32;
                cov.record([x, 0], [x, 0]).unwrap();
            }
        }
        assert_eq!(cov.pairs.len(), 32);
        assert_eq!(cov.sorted_prefix, 32);
        assert!(cov.byte_cost() <= limit);

        // Fill remaining budget with 32 more unique pairs, compact at budget, then repeat
        // non-consecutive duplicates across the full sorted store.
        for i in 32..64u16 {
            cov.record([i, 0], [i, 0]).unwrap();
        }
        assert_eq!(cov.pairs.len(), max_pairs);
        assert_eq!(cov.sorted_prefix, 32);

        for round in 0..200u16 {
            for i in 0..64u16 {
                let x = (i + round) % 64;
                cov.record([x, 0], [x, 0]).unwrap();
            }
        }
        assert_eq!(cov.pairs.len(), max_pairs);
        assert_eq!(cov.sorted_prefix, max_pairs);
        assert!(cov.record([64, 0], [64, 0]).is_err());
        assert!(cov.byte_cost() <= limit);

        // Finish trims, localizes, resets scratch fields, and matches a clean reference.
        cov.finish([4, 0], [56, 1]).unwrap();
        assert_eq!(cov.limit, 0);
        assert_eq!(cov.sorted_prefix, 0);
        assert!(cov.valid([64, 1], [56, 1]));

        let mut expected = Coverage::new(limit);
        for i in (4..60u16).rev() {
            expected.record([i, 0], [i, 0]).unwrap();
        }
        expected.finish([4, 0], [56, 1]).unwrap();
        assert_eq!(cov, expected);
    }

    #[test]
    fn valid_and_finish_reject_malformed_or_empty_states() {
        let mut empty = Coverage::new(64);
        assert!(empty.finish([0, 0], [2, 2]).is_err());

        let mut trimmed = Coverage::new(64);
        trimmed.record([0, 0], [0, 0]).unwrap();
        assert!(trimmed.finish([1, 1], [2, 2]).is_err());

        let mut bad_bounds = Coverage::new(64);
        bad_bounds.record([0, 0], [0, 0]).unwrap();
        assert!(bad_bounds.finish([0, 0], [0, 2]).is_err());
        assert!(bad_bounds.finish([u16::MAX, 0], [1, 1]).is_err());

        for pairs in [
            vec![],
            vec![([1, 0], [0, 0]), ([0, 0], [0, 0])],
            vec![([0, 0], [1, 0]), ([0, 0], [1, 0])],
            vec![([2, 0], [0, 0])],
            vec![([0, 0], [0, 2])],
        ] {
            let bad = Coverage {
                pairs,
                limit: 0,
                sorted_prefix: 0,
            };
            assert!(!bad.valid([2, 2], [2, 2]));
        }
    }
}
