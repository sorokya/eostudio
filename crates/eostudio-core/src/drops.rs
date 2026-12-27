//! Drop-rate normalisation and simulation (DESIGN.md §5, "Drop rates").
//!
//! The original server rolls a single 64000-sided value and walks an NPC's
//! drops in list order, so a list whose rates add up to more than 64000 is
//! effectively truncated.

/// Number of outcomes of the original server's single drop roll.
///
/// `eo-verity server/src/game/Npcvalues.cpp:256-285`: `GetDrop` draws
/// `random(64000)` (0..63999) once per NPC spawn.
pub const DROP_ROLL_RANGE: i64 = 64_000;

/// Default number of simulated kills for the NPC drops grid preview.
pub const DEFAULT_SIMULATION_KILLS: u64 = 100_000;

/// Default deterministic seed for the NPC drops grid preview.
///
/// Seeding with 1 matches the original server binary's main-thread start state
/// (`compat/core/include/compat/BorlandRandom.h:45-48`), keeping the preview
/// deterministic across runs.
pub const DEFAULT_SIMULATION_SEED: u32 = 1;

/// One percent of drop chance in the canonical 1/64000 rate.
///
/// The original server rolls once in 64,000 (`eo-verity
/// server/src/game/Npcvalues.cpp:256-286`), so one percent is 640 units
/// (`eo-verity/docs/server/EOSERV_IMPORT.md` §5: rate = percent × 640).
pub const RATE_PER_PERCENT: f64 = 640.0;

/// Converts a chance percentage to the canonical 1/64000 rate, rounding to the
/// nearest integer and clamping to 0..=100% (0..=64000). Non-finite input maps
/// to 0, matching the import rule (`eo-verity/docs/server/EOSERV_IMPORT.md` §5).
pub fn percent_to_rate(percent: f64) -> i64 {
    let scaled = (percent * RATE_PER_PERCENT).round();
    if !scaled.is_finite() {
        return 0;
    }
    scaled.clamp(0.0, DROP_ROLL_RANGE as f64) as i64
}

/// Parses plain percentage text as shown in the drop grid ("2.5%", "2.5" or
/// "2,5%") and returns the stored 1/64000 rate. Values outside 0..=100% are
/// refused rather than clamped; only imports clamp.
pub fn parse_percent_text(text: &str) -> Result<i64, String> {
    let trimmed = text.trim();
    let number = trimmed.strip_suffix('%').map(str::trim).unwrap_or(trimmed);
    if number.is_empty() {
        return Err(format!("`{}` is not a percentage", trimmed));
    }
    let normalized = if number.matches(',').count() == 1 && !number.contains('.') {
        number.replace(',', ".")
    } else {
        number.to_owned()
    };
    let percent = normalized
        .parse::<f64>()
        .map_err(|_| format!("`{}` is not a percentage", trimmed))?;
    if !percent.is_finite() {
        return Err(format!("`{}` is not a percentage", trimmed));
    }
    if !(0.0..=100.0).contains(&percent) {
        return Err(format!("`{}` must be between 0% and 100%", trimmed));
    }
    Ok(percent_to_rate(percent))
}

/// Formats a stored 1/64000 rate as a percentage with at least two decimals and
/// a third when needed so the text parses back to the same stored rate.
pub fn format_percent(rate: i64) -> String {
    let percent = rate as f64 * 100.0 / DROP_ROLL_RANGE as f64;
    let round_trip = |text: &str| -> Option<i64> {
        let value = text.trim_end_matches('%').parse::<f64>().ok()?;
        Some((value * RATE_PER_PERCENT).round() as i64)
    };
    let two = format!("{percent:.2}%");
    if round_trip(&two) == Some(rate) {
        two
    } else {
        format!("{percent:.3}%")
    }
}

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
/// even when its rate is 0; that off-by-one edge is ignored here and is kept
/// by [`simulate_drops`].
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

/// One drop row as the original server's `NpcDropItem` stores it.
///
/// `eo-verity server/src/game/Npcdrop.h:21-27`; `Npcvalue.cpp:26-34` keeps
/// the four fields per row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DropRule {
    /// Chance out of 64000 (`Npcvalues.cpp:270`).
    pub rate: i64,
    /// Minimum stack size; `0` makes a winning row drop nothing
    /// (`Npcvalues.cpp:273`).
    pub min_amount: i64,
    pub max_amount: i64,
}

/// Result of simulating [`DEFAULT_SIMULATION_KILLS`] kills with the original
/// server's drop algorithm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropSimulation {
    pub kills: u64,
    /// Number of kills that picked each row, in the row list's order.
    pub hits: Vec<u64>,
    /// Kills where nothing dropped (no row reached the roll, or the winning
    /// row had `min_amount == 0`).
    pub nothing: u64,
}

impl DropSimulation {
    /// Percentage of kills that picked row `index` (`0..=100`).
    pub fn row_percent(&self, index: usize) -> f64 {
        self.hits
            .get(index)
            .copied()
            .map_or(0.0, |hits| percent(hits, self.kills))
    }

    /// Percentage of kills where nothing dropped (`0..=100`).
    pub fn nothing_percent(&self) -> f64 {
        percent(self.nothing, self.kills)
    }
}

/// Percentage `hits / kills`, or 0 when no kills were simulated.
pub fn percent(hits: u64, kills: u64) -> f64 {
    if kills == 0 {
        0.0
    } else {
        hits as f64 * 100.0 / kills as f64
    }
}

/// Simulates `kills` NPC kills with the original server's drop algorithm.
///
/// This is `eo-verity server/src/game/Npcvalues.cpp:256-285` exactly:
///
/// - one `random(64000)` roll per kill (0..63999);
/// - rows are walked in list order, accumulating `sum += rate`, and the first
///   row whose `sum >= roll` wins; at most one drop is chosen per kill;
/// - a winning row with `min_amount == 0` drops nothing and stops the walk;
/// - the original's amount roll `random(max_amount - min_amount + 1)` is
///   drawn when the winner's range is above zero, so the deterministic
///   sequence has the same RNG draws as the server;
/// - no global drop-rate multiplier is applied (the original has none in
///   `GetDrop`; rates are stored directly out of 64000).
///
/// The RNG is the Borland C++Builder 5 generator the original uses:
/// `random(n)` is `_lrand() % n` with a 64-bit seed stepped by
/// `s * 0x0000015A00004E35 + 1` (`eo-verity
/// compat/core/src/BorlandRandom.cpp:31-73`). `seed` follows `srand(seed)`:
/// `lo = seed`, `hi = 0`, followed by one `rand()` prime step
/// (`BorlandRandom.cpp:43-51`).
pub fn simulate_drops(rules: &[DropRule], kills: u64, seed: u32) -> DropSimulation {
    let mut rng = BorlandRandom::seeded(seed);
    let mut hits = vec![0u64; rules.len()];
    let mut nothing = 0u64;
    for _ in 0..kills {
        let roll = i64::from(rng.random(DROP_ROLL_RANGE as i32));
        let mut sum: i64 = 0;
        let mut dropped = false;
        for (index, rule) in rules.iter().enumerate() {
            sum = sum.saturating_add(rule.rate);
            if sum >= roll {
                if rule.min_amount > 0 {
                    hits[index] += 1;
                    dropped = true;
                    let range = rule.max_amount.saturating_sub(rule.min_amount);
                    if range > 0 {
                        let draws = i32::try_from(range.saturating_add(1)).unwrap_or(i32::MAX);
                        let _ = rng.random(draws);
                    }
                }
                break;
            }
        }
        if !dropped {
            nothing += 1;
        }
    }
    DropSimulation {
        kills,
        hits,
        nothing,
    }
}

/// The original's Borland C++Builder 5 `random(n)` state
/// (`../eo-verity/compat/core/src/BorlandRandom.cpp:31-73`).
struct BorlandRandom {
    lo: u32,
    hi: u32,
}

impl BorlandRandom {
    fn seeded(seed: u32) -> Self {
        let mut rng = Self { lo: 0, hi: 0 };
        rng.srand(seed);
        rng
    }

    fn srand(&mut self, seed: u32) {
        self.lo = seed;
        self.hi = 0;
        self.rand();
    }

    fn rand(&mut self) -> i32 {
        self.lo = 0x015A_4E35u32.wrapping_mul(self.lo).wrapping_add(1);
        ((self.lo >> 16) & 0x7FFF) as i32
    }

    fn lrand(&mut self) -> u32 {
        let state = (u64::from(self.hi) << 32) | u64::from(self.lo);
        let next = state.wrapping_mul(0x0000_015A_0000_4E35u64).wrapping_add(1);
        self.lo = next as u32;
        self.hi = (next >> 32) as u32;
        self.hi & 0x7FFF_FFFF
    }

    fn random(&mut self, num: i32) -> i32 {
        if num == 0 {
            0
        } else {
            (self.lrand() as i32) % num
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_SIMULATION_KILLS, DEFAULT_SIMULATION_SEED, DropRule, effective_drop_rates,
        simulate_drops,
    };

    fn rule(rate: i64) -> DropRule {
        DropRule {
            rate,
            min_amount: 1,
            max_amount: 1,
        }
    }

    #[test]
    fn percent_text_converts_with_the_640_rule() {
        assert_eq!(super::parse_percent_text("2.5%"), Ok(1600));
        assert_eq!(super::parse_percent_text("2.5"), Ok(1600));
        assert_eq!(super::parse_percent_text("2,5%"), Ok(1600));
        assert_eq!(super::parse_percent_text(" 100 % "), Ok(64_000));
        assert_eq!(super::parse_percent_text("0"), Ok(0));
        assert!(super::parse_percent_text("-5").is_err());
        assert!(super::parse_percent_text("150").is_err());
        assert!(super::parse_percent_text("100.01%").is_err());
        assert_eq!(super::parse_percent_text("0.0015625"), Ok(1));
        assert!(super::parse_percent_text("abc").is_err());
        assert!(super::parse_percent_text("").is_err());
        assert!(super::parse_percent_text("%").is_err());
        assert!(super::parse_percent_text("1,2,3").is_err());
        assert_eq!(super::percent_to_rate(150.0), 64_000, "imports still clamp");
        assert_eq!(super::format_percent(19_200), "30.00%");
        assert_eq!(super::format_percent(1), "0.002%");
        assert_eq!(super::format_percent(14_000), "21.875%");
        assert_eq!(super::format_percent(50_000), "78.125%");
        assert_eq!(super::format_percent(102_400), "160.00%");
        assert_eq!(super::format_percent(64_001), "100.002%");
        for rate in 0..=64_000 {
            assert_eq!(
                super::parse_percent_text(&super::format_percent(rate)),
                Ok(rate),
                "every rate round-trips through its displayed percentage"
            );
        }
    }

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

    #[test]
    fn simulation_is_deterministic_for_a_seed() {
        let rules = [rule(19_200), rule(32_000), rule(640)];
        let first = simulate_drops(&rules, 5_000, 1);
        let second = simulate_drops(&rules, 5_000, 1);
        assert_eq!(first, second);
        assert_eq!(first.kills, 5_000);
        assert_eq!(first.hits.len(), 3);
        assert_eq!(first.hits.iter().sum::<u64>() + first.nothing, 5_000);
    }

    #[test]
    fn guaranteed_drop_and_empty_list() {
        let guaranteed = simulate_drops(&[rule(64_000)], 1_000, 1);
        assert_eq!(guaranteed.hits, vec![1_000]);
        assert_eq!(guaranteed.nothing, 0);
        assert_eq!(guaranteed.row_percent(0), 100.0);

        let empty = simulate_drops(&[], 1_000, 1);
        assert_eq!(empty.nothing, 1_000);
        assert_eq!(empty.nothing_percent(), 100.0);
        assert_eq!(empty.row_percent(0), 0.0);
    }

    #[test]
    fn one_drop_per_kill_matches_effective_rates() {
        let rules = [rule(40_000), rule(30_000), rule(10_000)];
        let result = simulate_drops(&rules, 100_000, 1);
        assert_eq!(result.hits[2], 0, "rows after 64000 never win");
        assert!(
            (result.row_percent(0) - 62.5).abs() < 1.0,
            "{:?}",
            result.row_percent(0)
        );
        assert!(
            (result.row_percent(1) - 37.5).abs() < 1.0,
            "{:?}",
            result.row_percent(1)
        );
        assert_eq!(result.hits.iter().sum::<u64>() + result.nothing, 100_000);
    }

    #[test]
    fn zero_min_amount_wins_the_roll_but_drops_nothing() {
        // A winning row with min_amount 0 stops the walk and drops nothing,
        // matching Npcvalues.cpp:273-282.
        let rules = [
            DropRule {
                rate: 32_000,
                min_amount: 0,
                max_amount: 0,
            },
            rule(32_000),
        ];
        let result = simulate_drops(&rules, 100_000, 1);
        assert_eq!(result.hits[0], 0, "a zero-minimum winner drops nothing");
        assert!((result.row_percent(1) - 50.0).abs() < 1.0, "{result:?}");
        assert!((result.nothing_percent() - 50.0).abs() < 1.0, "{result:?}");
        assert_eq!(result.hits.iter().sum::<u64>() + result.nothing, 100_000);
    }

    #[test]
    fn roll_zero_still_picks_the_first_row_even_at_rate_zero() {
        // The original's `sum >= roll` lets row 0 win roll 0 when its rate is 0.
        let rules = [rule(0), rule(64_000)];
        let result = simulate_drops(&rules, 100_000, 1);
        assert!(result.hits[0] > 0, "roll 0 picks the zero-rate first row");
        assert!(result.hits[0] < 10, "{:?}", result.hits);
        assert_eq!(result.hits[1] + result.hits[0] + result.nothing, 100_000);
    }

    #[test]
    fn simulation_is_deterministic_and_one_drop_per_kill() {
        let rules = [
            DropRule {
                rate: 32_000,
                min_amount: 1,
                max_amount: 1,
            },
            DropRule {
                rate: 24_000,
                min_amount: 1,
                max_amount: 2,
            },
        ];
        let first = simulate_drops(&rules, DEFAULT_SIMULATION_KILLS, DEFAULT_SIMULATION_SEED);
        let second = simulate_drops(&rules, DEFAULT_SIMULATION_KILLS, DEFAULT_SIMULATION_SEED);
        assert_eq!(first, second, "same seed gives the same simulation");
        assert_eq!(first.hits.iter().sum::<u64>() + first.nothing, first.kills);
        assert!((first.row_percent(0) - 50.0).abs() < 0.7, "{first:?}");
        assert!((first.row_percent(1) - 37.5).abs() < 0.7, "{first:?}");
        assert!((first.nothing_percent() - 12.5).abs() < 0.7, "{first:?}");
    }

    #[test]
    fn simulation_respects_list_order_and_truncates_past_64000() {
        let rules = [
            DropRule {
                rate: 40_000,
                min_amount: 1,
                max_amount: 1,
            },
            DropRule {
                rate: 30_000,
                min_amount: 1,
                max_amount: 1,
            },
            DropRule {
                rate: 10_000,
                min_amount: 1,
                max_amount: 1,
            },
        ];
        let sim = simulate_drops(&rules, 100_000, 7);
        assert_eq!(sim.hits.len(), 3);
        assert!((sim.row_percent(0) - 62.5).abs() < 0.8, "{sim:?}");
        assert!((sim.row_percent(1) - 37.5).abs() < 0.8, "{sim:?}");
        assert_eq!(sim.hits[2], 0, "row after 100% can never win");
        assert_eq!(sim.nothing, 0, "the rows cover every roll");
    }

    #[test]
    fn full_rate_always_drops_and_empty_list_always_nothing() {
        let full = [DropRule {
            rate: 64_000,
            min_amount: 1,
            max_amount: 1,
        }];
        let sim = simulate_drops(&full, 1000, 3);
        assert_eq!(sim.hits, vec![1000]);
        assert_eq!(sim.nothing, 0);
        let empty = simulate_drops(&[], 1000, 3);
        assert_eq!(empty.hits, Vec::<u64>::new());
        assert_eq!(empty.nothing, 1000);
    }

    #[test]
    fn winning_row_with_zero_minimum_amount_drops_nothing() {
        let rules = [DropRule {
            rate: 64_000,
            min_amount: 0,
            max_amount: 0,
        }];
        let sim = simulate_drops(&rules, 100, 1);
        assert_eq!(sim.hits, vec![0]);
        assert_eq!(sim.nothing, 100);
    }

    #[test]
    fn simulation_uses_64000_scale_and_seed_affects_rolls() {
        let rules = [DropRule {
            rate: 640,
            min_amount: 1,
            max_amount: 1,
        }];
        let sim = simulate_drops(&rules, DEFAULT_SIMULATION_KILLS, DEFAULT_SIMULATION_SEED);
        assert!((sim.row_percent(0) - 1.0).abs() < 0.25, "{sim:?}");
        let other = simulate_drops(&rules, DEFAULT_SIMULATION_KILLS, 99);
        assert_ne!(sim.hits, other.hits);
        assert_eq!(sim.kills, DEFAULT_SIMULATION_KILLS);
    }
}
