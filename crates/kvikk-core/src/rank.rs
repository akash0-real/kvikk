//! Lexicographic byte-slice fractional indexing for O(1) board drag-and-drop ordering.
//! Ranks are stored as SQLite BLOBs and sorted with `ORDER BY rank ASC, id ASC`.

pub const REBALANCE_THRESHOLD_BYTES: usize = 64;

/// Computes a byte vector strictly between `prev` and `next` in lexicographic order.
/// When `prev` is `None`, generates a key before `next`.
/// When `next` is `None`, generates a key after `prev`.
pub fn between(prev: Option<&[u8]>, next: Option<&[u8]>) -> Vec<u8> {
    let a = prev.unwrap_or(&[]);
    let b = next.unwrap_or(&[]);

    if prev.is_none() && next.is_none() {
        return vec![0x80];
    }

    let mut out = Vec::with_capacity(a.len().max(b.len()) + 1);
    let mut i = 0;

    loop {
        let lo = a.get(i).copied().unwrap_or(0x00);
        let hi = if next.is_some() {
            b.get(i).copied().unwrap_or(0xFF)
        } else {
            0xFF
        };

        if lo == hi {
            out.push(lo);
            i += 1;
            continue;
        }

        if hi > lo + 1 {
            out.push(lo + (hi - lo) / 2);
            return out;
        }

        // Adjacent bytes (hi == lo + 1): extend under `lo` and find a midpoint against 0xFF.
        out.push(lo);
        i += 1;
        while let Some(&tail) = a.get(i) {
            if tail < 0xFF {
                out.push(tail + (0xFF - tail).div_ceil(2));
                return out;
            }
            out.push(0xFF);
            i += 1;
        }
        out.push(0x80);
        return out;
    }
}

/// Generates `count` evenly spaced 2-byte ranks for column rebalancing.
pub fn even_ranks(count: usize) -> Vec<Vec<u8>> {
    if count == 0 {
        return Vec::new();
    }
    let step = (u16::MAX as usize) / (count + 1);
    (1..=count)
        .map(|idx| {
            let val = (idx * step).min(u16::MAX as usize) as u16;
            val.to_be_bytes().to_vec()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midpoint_ordering_holds_across_insertions() {
        let first = between(None, None);
        let second = between(Some(&first), None);
        let middle = between(Some(&first), Some(&second));
        let before_first = between(None, Some(&first));

        assert!(before_first < first);
        assert!(first < middle);
        assert!(middle < second);
    }

    #[test]
    fn adjacent_bytes_still_produce_strict_midpoint() {
        let a = vec![0x80];
        let b = vec![0x81];
        let mid = between(Some(&a), Some(&b));
        assert!(a < mid && mid < b);

        let mid2 = between(Some(&a), Some(&mid));
        assert!(a < mid2 && mid2 < mid);
    }

    #[test]
    fn even_ranks_are_strictly_ascending() {
        let ranks = even_ranks(25);
        assert_eq!(ranks.len(), 25);
        for pair in ranks.windows(2) {
            assert!(pair[0] < pair[1]);
        }
    }
}
