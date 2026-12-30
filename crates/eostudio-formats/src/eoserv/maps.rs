//! EOSERV/etheos map import and export through the schema-driven EMF codec.
//!
//! Maps are the standard Endless Map File container used by Vanilla, EOSERV
//! and Deep; the schema layout (`layouts.emf` in `maps.toml`) models the full
//! file (`crate::emf`):
//! - `../etheos/src/map.cpp:469-706` loads `MapDir/%05i.emf` (default
//!   `./data/maps/` at `../etheos/src/eoserv_config.cpp:83, 471-482`):
//!   header, NPC spawns, legacy door keys, item spawns, tile specs, warps,
//!   chests. The file still carries the nine graphic layers and signs; the
//!   codec keeps them byte-identically even though etheos's server loader
//!   stops after the chest rows.
//! - Deep (EoPub serv_*.epf) loads the same full EMF through eolib
//!   (`../reoserv/src/world/load_maps.rs:26-101`, `reload_map.rs:27` and
//!   eolib `eo-protocol/xml/map/protocol.xml:162-...`).
//!
//! Both formats use the same EMF layout, so there are no format-specific
//! map fields to drop. Non-numeric map files (for example etheos data's
//! `00005c.emf` variants, which neither server loader opens by id) stay in
//! the passthrough tree verbatim so an EOSERV/Deep data folder still
//! round-trips byte for byte.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::keys::{Key, KeyAllocator};
use eostudio_core::map_model::MapDocument;
use eostudio_core::project::Project;
use eostudio_core::schema::{Role, Schema};

use crate::ConflictPolicy;
use crate::conflict::{resolve_key, seed_lock};
use crate::emf::{EMF_LAYOUT, decode_map, encode_map};
use crate::loss::LossReport;

use super::EoservError;
use super::roles::lock_lookup;

/// Classifies an EOSERV/etheos map path to its numeric map id.
///
/// etheos builds the file name as `MapDir + "%05i" + ".emf"`
/// (`../etheos/src/map.cpp:478-482`), so only direct `maps/<digits>.emf`
/// entries are loadable maps.
pub fn classify_etheos_path(path: &str) -> Option<u32> {
    let lower = crate::paths::lower_path(path);
    let rest = lower.strip_prefix("maps/")?;
    if rest.contains('/') {
        return None;
    }
    let stem = rest.strip_suffix(".emf")?;
    if stem.is_empty() || !stem.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    stem.parse::<u32>().ok()
}

fn document_name(map: &MapDocument, schema: &Schema) -> String {
    if let Some(field) = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .or_else(|| schema.field("name"))
        && let Some(eostudio_core::record::Value::Str(name)) = map.header.get(&field.name)
    {
        return name.clone();
    }
    String::new()
}

/// Imports decoded EMF files into `project`, returning the map count.
///
/// Every map key and lock id is allocated before converting numeric `ref`
/// fields to project keys, like `crate::vanilla::import`, so warps can refer
/// to any map in the same import.
pub(crate) fn import(
    entries: &[(String, u32, Vec<u8>)],
    project: &mut Project,
    _warnings: &mut Vec<String>,
    policy: ConflictPolicy,
    conflicts_in: &mut crate::ConflictCounts,
) -> Result<usize, EoservError> {
    if entries.is_empty() {
        return Ok(0);
    }
    let conflicts = &mut *conflicts_in;
    let schema = project
        .schema("maps")
        .cloned()
        .ok_or_else(|| EoservError::MissingSchema {
            table: "maps".to_owned(),
        })?;
    let mut sorted: Vec<&(String, u32, Vec<u8>)> = entries.iter().collect();
    sorted.sort_by(|left, right| (left.1, &left.0).cmp(&(right.1, &right.0)));

    let mut raw_maps: Vec<(u32, String, MapDocument)> = Vec::with_capacity(sorted.len());
    let mut seen_ids: BTreeMap<u32, String> = BTreeMap::new();
    for (path, id, bytes) in sorted {
        if *id == 0 {
            return Err(EoservError::invalid(
                path,
                "map id 0 is reserved and cannot be stored in the project",
            ));
        }
        if let Some(first) = seen_ids.get(id) {
            return Err(EoservError::invalid(
                path,
                format!("duplicate map id {id}; both `{first}` and `{path}` are the same map"),
            ));
        }
        seen_ids.insert(*id, path.clone());
        let map =
            decode_map(&schema, EMF_LAYOUT, path, bytes).map_err(|source| EoservError::Emf {
                path: path.clone(),
                source,
            })?;
        raw_maps.push((*id, path.clone(), map));
    }

    let existing_keys: Vec<Key> = project.map_documents.keys().cloned().collect();
    let existing_set: BTreeSet<Key> = existing_keys.iter().cloned().collect();
    let mut allocator = KeyAllocator::new(existing_keys);
    let mut pending: Vec<(Key, MapDocument)> = Vec::with_capacity(raw_maps.len());
    for (id, path, map) in raw_maps {
        let name = document_name(&map, &schema);
        let Some(key) = resolve_key(
            &existing_set,
            &mut allocator,
            &name,
            "map",
            id,
            conflicts,
            policy,
        ) else {
            continue;
        };
        seed_lock(&mut project.lock, "maps", &key, id)
            .map_err(|error| EoservError::invalid(&path, error))?;
        pending.push((key, map));
    }

    let converted: Vec<(Key, MapDocument)> = {
        let lookup = lock_lookup(&project.lock);
        pending
            .into_iter()
            .map(|(key, map)| (key, map.ids_to_refs(&schema, &lookup)))
            .collect()
    };
    let count = converted.len();
    for (key, map) in converted {
        project.insert_map_document(key, map);
    }
    Ok(count)
}

fn map_keys_in_order(project: &Project) -> Vec<Key> {
    let table_lock = project.lock.table("maps");
    let mut keys: Vec<Key> = project.map_documents.keys().cloned().collect();
    keys.sort_by_key(|key| {
        (
            table_lock
                .and_then(|lock| lock.id_of(key))
                .unwrap_or(u32::MAX),
            key.clone(),
        )
    });
    keys
}

/// Exports every project map as `maps/%05i.emf`.
pub(crate) fn export(
    project: &Project,
    losses: &mut LossReport,
) -> Result<Vec<(String, Vec<u8>)>, EoservError> {
    if project.map_documents.is_empty() {
        return Ok(Vec::new());
    }
    let schema = project
        .schema("maps")
        .cloned()
        .ok_or_else(|| EoservError::MissingSchema {
            table: "maps".to_owned(),
        })?;
    crate::emf::report_unstored_map_data(&schema, losses);
    let lookup = |table: &str, key: &Key| -> Option<u32> {
        project.lock.table(table).and_then(|lock| lock.id_of(key))
    };
    let mut out = Vec::with_capacity(project.map_documents.len());
    for key in map_keys_in_order(project) {
        let document = project
            .map_document(&key)
            .cloned()
            .ok_or_else(|| EoservError::invalid("maps", format!("missing map `{key}`")))?;
        let id = project
            .lock
            .table("maps")
            .and_then(|lock| lock.id_of(&key))
            .ok_or_else(|| EoservError::invalid("maps", format!("no locked id for map `{key}`")))?;
        let raw = document
            .refs_to_ids(&schema, &lookup)
            .map_err(|source| EoservError::Ref {
                path: format!("maps[{key}]"),
                source,
            })?;
        let path = format!("maps/{id:05}.emf");
        let bytes =
            encode_map(&schema, EMF_LAYOUT, &path, &raw).map_err(|source| EoservError::Emf {
                path: path.clone(),
                source,
            })?;
        out.push((path, bytes));
    }
    Ok(out)
}
