//! Deep `serv_drops.epf` drop-rate conversion and loss reporting.
//!
//! Deep stores each drop chance in 1/10000 units; the EoPub loader reads the short and
//! computes `rate = floor(stored / 10000 * 64000)` = `floor(stored * 32 / 5)`
//! (`../reoserv/src/utils/load_drop_file.rs:84`). The canonical project rate is
//! out of 64000 (`DESIGN.md` §5; eo-verity
//! `server/src/game/Npcvalues.cpp:256-285`), and the schema's `deep` layout
//! applies `scale = { numerator = 5, denominator = 32 }` (`docs/schema.md`).
//!
//! Decoding is lossless for the rates the loader actually plays: every stored
//! short maps to `floor(stored * 32 / 5)`, and the codec's rounded encode
//! (`round(canonical * 5 / 32)`) maps that canonical value back to the same
//! stored short. Exporting an arbitrary project rate can still land on a
//! neighbouring representable rate; every such change is a loss entry.

use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{Field, Role, Schema};

use crate::loss::{LossAction, LossEntry, LossReport};

use crate::eoserv::roles::{field_int, find_role, list_struct_fields};

/// Deep's stored rate unit scale: `canonical * 5 / 32`.
pub const SCALE_NUMERATOR: i64 = 5;
/// Deep's stored rate unit scale: `stored * 32 / 5`.
pub const SCALE_DENOMINATOR: i64 = 32;
/// Largest canonical drop rate.
pub const MAX_DROP_RATE: i64 = 64_000;

/// The short stored in a Deep drop row for a canonical 1/64000 rate.
///
/// Matches the codec's scaled-integer encode (`round(value * n / d)`,
/// `crates/eostudio-formats/src/codec.rs`) and the loader's inverse formula.
pub fn stored_rate(canonical: i64) -> i64 {
    let canonical = i128::from(canonical.clamp(0, MAX_DROP_RATE));
    let stored = (canonical * i128::from(SCALE_NUMERATOR) + i128::from(SCALE_DENOMINATOR / 2))
        / i128::from(SCALE_DENOMINATOR);
    stored as i64
}

/// The canonical 1/64000 rate the loader reads back from a Deep stored short.
pub fn decoded_rate(stored: i64) -> i64 {
    let stored = i128::from(stored.max(0));
    let canonical = (stored * i128::from(SCALE_DENOMINATOR)) / i128::from(SCALE_NUMERATOR);
    canonical as i64
}

/// Finds the drop list field: a list of structs with a `drop_rate` row role.
pub fn find_drop_list_field(schema: &Schema) -> Option<&Field> {
    schema.fields.iter().find(|field| {
        list_struct_fields(field).is_some_and(|fields| find_role(fields, &Role::DropRate).is_some())
    })
}

/// Reports every drop whose canonical rate changes when exported to Deep's
/// 1/10000 units. Called after schema clamping, so `rate` is in 0..=64000.
pub fn report_export_losses(
    schema: &Schema,
    record: &Record,
    file: &str,
    table: &str,
    label: &str,
    losses: &mut LossReport,
) {
    let Some(list_field) = find_drop_list_field(schema) else {
        return;
    };
    let Some(subfields) = list_struct_fields(list_field) else {
        return;
    };
    let Some(rate_field) = find_role(subfields, &Role::DropRate) else {
        return;
    };
    let Some(Value::List(rows)) = record.get(&list_field.name) else {
        return;
    };
    for row in rows {
        let Value::Struct(row) = row else {
            continue;
        };
        let Some(rate) = field_int(row, rate_field) else {
            continue;
        };
        let stored = stored_rate(rate);
        let effective = decoded_rate(stored);
        if effective != rate {
            losses.push(
                LossEntry::new(
                    "drop-rate-normalised",
                    LossAction::Normalised,
                    file,
                    table,
                    label,
                    rate_field.name.clone(),
                    "Deep serv_drops.epf stores rates in 1/10000 units; the nearest representable rate is used (the 1/10000 scale floors it back to 1/64000)",
                )
                .old(format!("{rate}/64000"))
                .new_value(format!("{effective}/64000")),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_round_trips_every_stored_short_in_the_valid_range() {
        for stored in 0..=10_000 {
            let rate = decoded_rate(stored);
            assert!((0..=MAX_DROP_RATE).contains(&rate));
            assert_eq!(stored_rate(rate), stored, "stored {stored} -> rate {rate}");
        }
    }

    #[test]
    fn canonical_rates_that_are_not_representable_change_on_export() {
        // 12346 is not in the image of floor(stored * 32 / 5): stored 1929
        // decodes back to 12345.
        assert_eq!(stored_rate(12_346), 1_929);
        assert_eq!(decoded_rate(1_929), 12_345);
        // Multiples of 32 are exact (stored 5 -> 32/64000).
        assert_eq!(stored_rate(32), 5);
        assert_eq!(decoded_rate(5), 32);
    }
}
