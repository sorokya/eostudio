//! Drop-rate normalisation (DESIGN.md §5, "Drop rates").
//!
//! The original server rolls a single 64000-sided value and walks an NPC's
//! drops in list order, so a list whose rates add up to more than 64000 is
//! effectively truncated.

/// Returns each drop's effective rate after truncating the list at 64000 in
/// list order.
///
/// The original server rolls `random(64000)` (0..63999), then walks the drop
/// list accumulating `sum += rate` and picks the first drop with `sum >= roll`
/// (`eo-verity server/src/game/Npcvalues.cpp:256-285`, `NpcValues::GetDrop`).
/// The drop that crosses 64000 contributes only the remainder
/// (`64000 - preceding_sum`), and any drop whose preceding sum is already at
/// least 64000 can never be picked, so its effective rate is 0.
///
/// The original's `sum >= roll` test also lets the first drop win on roll 0
/// even when its rate is 0; that off-by-one edge is ignored here.
///
/// # Examples
///
/// ```
/// use eostudio_core::drops::effective_drop_rates;
///
/// assert_eq!(effective_drop_rates(&[50_000, 20_000]), vec![50_000, 14_000]);
/// assert_eq!(effective_drop_rates(&[64_000, 5_000]), vec![64_000, 0]);
/// ```
pub fn effective_drop_rates(rates: &[u32]) -> Vec<u32> {
    let mut preceding = 0u64;
    rates
        .iter()
        .map(|&rate| {
            let remaining = 64_000u64.saturating_sub(preceding);
            let effective = u64::from(rate).min(remaining);
            preceding = preceding.saturating_add(u64::from(rate));
            effective as u32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::effective_drop_rates;

    #[test]
    fn sum_under_64000_is_unchanged() {
        let rates = [100, 20_000, 33_333];
        assert_eq!(effective_drop_rates(&rates), rates);
    }

    #[test]
    fn sum_exactly_64000_is_unchanged() {
        assert_eq!(
            effective_drop_rates(&[40_000, 24_000]),
            vec![40_000, 24_000]
        );
        assert_eq!(effective_drop_rates(&[64_000]), vec![64_000]);
    }

    #[test]
    fn crossing_entry_keeps_only_the_remainder() {
        let rates = [40_000, 30_000, 10_000];
        assert_eq!(effective_drop_rates(&rates), vec![40_000, 24_000, 0]);
        assert_eq!(effective_drop_rates(&[54_400, 20_000]), vec![54_400, 9_600]);
    }

    #[test]
    fn entries_after_the_threshold_become_zero() {
        assert_eq!(
            effective_drop_rates(&[64_000, 5_000, 1]),
            vec![64_000, 0, 0]
        );
        assert_eq!(effective_drop_rates(&[70_000, 5_000]), vec![64_000, 0]);
    }

    #[test]
    fn empty_list_is_empty() {
        assert!(effective_drop_rates(&[]).is_empty());
    }
}
