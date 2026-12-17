//! SQL script generation for eo-verity, EOSERV/etheos and REOSERV player
//! databases, for SQLite and MySQL/MariaDB.
//!
//! Every data statement is guarded by `eostudio_migrations` (one transaction)
//! and driven by session temp mapping tables. SQLite uses `UPDATE ... FROM`;
//! MySQL uses `UPDATE ... JOIN`. Packed text columns are split and rejoined
//! with recursive CTEs so the generated SQL rewrites them directly; the same
//! mapping is also available to the `migrate-db` Rust fallback.

use eostudio_core::idlock::IdMapping;
use eostudio_core::project::{ServerSchema, SqlEngine};

use super::{
    PackedColumn, ScalarColumn, Transform, map_temp_name, npc_kills_column, packed_columns,
    quote_literal, scalar_columns, table_map,
};

fn ident(engine: SqlEngine, name: &str) -> String {
    match engine {
        SqlEngine::Sqlite => format!("\"{name}\""),
        SqlEngine::Mysql => format!("`{name}`"),
    }
}

fn sql_string(text: &str) -> String {
    quote_literal(text)
}

fn concat(engine: SqlEngine, parts: &[String]) -> String {
    match engine {
        SqlEngine::Sqlite => parts.join(" || "),
        SqlEngine::Mysql => format!("CONCAT({})", parts.join(", ")),
    }
}

fn source_expr(engine: SqlEngine, alias: Option<&str>, cols: &[&str]) -> String {
    let parts: Vec<String> = cols
        .iter()
        .map(|col| {
            let col_ref = match alias {
                Some(alias) => format!("{}.{}", ident(engine, alias), ident(engine, col)),
                None => ident(engine, col),
            };
            match engine {
                SqlEngine::Sqlite => format!("COALESCE({col_ref}, '')"),
                SqlEngine::Mysql => format!("IFNULL({col_ref}, '')"),
            }
        })
        .collect();
    concat(engine, &parts)
}

fn emit_map_table(
    out: &mut String,
    engine: SqlEngine,
    table: &str,
    changes: &std::collections::BTreeMap<u32, u32>,
    migration_id: &str,
) {
    let temp = map_temp_name(table);
    out.push_str(&format!(
        "-- id map: {table} ({} changed id(s))\n",
        changes.len()
    ));
    match engine {
        SqlEngine::Sqlite => {
            out.push_str(&format!(
                "CREATE TEMP TABLE IF NOT EXISTS {temp} (\n  old_id INTEGER NOT NULL PRIMARY KEY,\n  new_id INTEGER NOT NULL\n);\n"
            ));
            out.push_str(&format!("DELETE FROM {temp};\n"));
            out.push_str(&format!(
                "INSERT INTO {temp} (old_id, new_id)\nSELECT old_id, new_id FROM (\n"
            ));
        }
        SqlEngine::Mysql => {
            out.push_str(&format!(
                "CREATE TEMPORARY TABLE IF NOT EXISTS `{temp}` (\n  `old_id` INT NOT NULL PRIMARY KEY,\n  `new_id` INT NOT NULL\n);\n"
            ));
            out.push_str(&format!("DELETE FROM `{temp}`;\n"));
            out.push_str(&format!(
                "INSERT INTO `{temp}` (`old_id`, `new_id`)\nSELECT `old_id`, `new_id` FROM (\n"
            ));
        }
    }
    for (index, (old, new)) in changes.iter().enumerate() {
        let prefix = if index == 0 {
            "  SELECT"
        } else {
            "  UNION ALL SELECT"
        };
        out.push_str(&format!("{prefix} {old} AS old_id, {new} AS new_id\n"));
    }
    out.push_str(&format!(
        ") AS mapping\nWHERE NOT EXISTS (SELECT 1 FROM eostudio_migrations WHERE id = {});\n",
        sql_string(migration_id)
    ));
}

fn emit_scalar(
    out: &mut String,
    engine: SqlEngine,
    column: &ScalarColumn,
    map_table: &std::collections::BTreeMap<u32, u32>,
) {
    if map_table.is_empty() {
        return;
    }
    let table = ident(engine, column.table);
    let col = ident(engine, column.column);
    let temp = ident(engine, &map_temp_name(column.map_table));
    out.push_str(&format!(
        "-- {}.{} <- {} ({})\n",
        column.table, column.column, column.map_table, column.source
    ));
    match engine {
        SqlEngine::Sqlite => {
            out.push_str(&format!(
                "UPDATE {table} AS c\nSET {col} = m.new_id\nFROM {temp} AS m\nWHERE c.{col} = m.old_id;\n"
            ));
        }
        SqlEngine::Mysql => {
            out.push_str(&format!(
                "UPDATE {table} AS `c`\nJOIN {temp} AS `m` ON `c`.{col} = `m`.`old_id`\nSET `c`.{col} = `m`.`new_id`;\n"
            ));
        }
    }
}

fn id_part_expr(engine: SqlEngine, transform: Transform, token: &str) -> String {
    match transform {
        Transform::FirstComma => match engine {
            SqlEngine::Sqlite => format!(
                "CASE WHEN instr({token}, ',') > 0 THEN substr({token}, 1, instr({token}, ',') - 1) ELSE '' END"
            ),
            SqlEngine::Mysql => {
                format!("IF(LOCATE(',', {token}) > 0, SUBSTRING_INDEX({token}, ',', 1), '')")
            }
        },
        _ => token.to_owned(),
    }
}

fn position_condition(
    engine: SqlEngine,
    transform: Transform,
    n_expr: &str,
    token: &str,
) -> String {
    match transform {
        Transform::Whole => "1 = 1".to_owned(),
        Transform::FirstComma => match engine {
            SqlEngine::Sqlite => format!("instr({token}, ',') > 0"),
            SqlEngine::Mysql => format!("LOCATE(',', {token}) > 0"),
        },
        Transform::ColonPairs => format!("{n_expr} % 2 = 1"),
        Transform::QuestCache => match engine {
            SqlEngine::Sqlite => format!("(({n_expr} - 1) % 8) = 0"),
            SqlEngine::Mysql => format!("MOD({n_expr} - 1, 8) = 0"),
        },
    }
}

fn emit_packed(
    out: &mut String,
    engine: SqlEngine,
    counter: usize,
    spec: &PackedColumn,
    map_table: &std::collections::BTreeMap<u32, u32>,
) {
    if map_table.is_empty() {
        return;
    }
    let map_temp = ident(engine, &map_temp_name(spec.map_table));
    let tok_table = format!("eostudio_tok_{counter}");
    let new_table = format!("eostudio_new_{counter}");
    let table = ident(engine, spec.table);
    let delim = sql_string(&spec.delimiter.to_string());
    out.push_str(&format!(
        "-- {} [{}] <- {} ({})\n",
        spec.table,
        spec.source_cols.join("+"),
        spec.map_table,
        spec.source
    ));

    let pk_defs: Vec<String> = spec
        .pk
        .iter()
        .map(|pk| match engine {
            SqlEngine::Sqlite => format!("  {} TEXT NOT NULL", ident(engine, pk)),
            SqlEngine::Mysql => format!("  {} VARCHAR(255) NOT NULL", ident(engine, pk)),
        })
        .collect();
    let pk_list = spec
        .pk
        .iter()
        .map(|pk| ident(engine, pk))
        .collect::<Vec<_>>()
        .join(", ");
    match engine {
        SqlEngine::Sqlite => {
            let tok_cols = pk_defs
                .iter()
                .cloned()
                .chain([
                    "  n INTEGER NOT NULL".to_owned(),
                    "  token TEXT".to_owned(),
                    "  rest TEXT".to_owned(),
                    "  more INTEGER NOT NULL".to_owned(),
                ])
                .collect::<Vec<_>>()
                .join(",\n");
            out.push_str(&format!(
                "CREATE TEMP TABLE IF NOT EXISTS {tok_table} (\n{tok_cols}\n);\n"
            ));
            out.push_str(&format!("DELETE FROM {tok_table};\n"));
            let src = source_expr(engine, None, spec.source_cols);
            let src_none =
                |col: &str| -> String { format!("COALESCE({}, '')", ident(engine, col)) };
            let full_src = if spec.source_cols.len() == 1 {
                src_none(spec.source_cols[0])
            } else {
                src
            };
            let initial_token = format!(
                "CASE WHEN instr({full_src}, {delim}) > 0 THEN substr({full_src}, 1, instr({full_src}, {delim}) - 1) ELSE {full_src} END"
            );
            let initial_rest = format!(
                "CASE WHEN instr({full_src}, {delim}) > 0 THEN substr({full_src}, instr({full_src}, {delim}) + 1) ELSE '' END"
            );
            let initial_more =
                format!("CASE WHEN instr({full_src}, {delim}) > 0 THEN 1 ELSE 0 END");
            let rec_token = format!(
                "CASE WHEN instr(rest, {delim}) > 0 THEN substr(rest, 1, instr(rest, {delim}) - 1) ELSE rest END"
            );
            let rec_rest = format!(
                "CASE WHEN instr(rest, {delim}) > 0 THEN substr(rest, instr(rest, {delim}) + 1) ELSE '' END"
            );
            let rec_more = format!("CASE WHEN instr(rest, {delim}) > 0 THEN 1 ELSE 0 END");
            let cte_cols = spec
                .pk
                .iter()
                .map(|pk| ident(engine, pk))
                .chain(
                    ["n", "token", "rest", "more"]
                        .into_iter()
                        .map(|name| ident(engine, name)),
                )
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!(
                "INSERT INTO {tok_table} ({pk_list}, n, token, rest, more)\nWITH RECURSIVE tokens({cte_cols}) AS (\n  SELECT {pk_list}, 1,\n    {initial_token},\n    {initial_rest},\n    {initial_more}\n  FROM {table}\n  WHERE {full_src} <> ''\n  UNION ALL\n  SELECT {pk_list}, n + 1,\n    {rec_token},\n    {rec_rest},\n    {rec_more}\n  FROM tokens\n  WHERE more = 1\n)\nSELECT {pk_list}, n, token, rest, more FROM tokens;\n"
            ));

            let new_cols = pk_defs
                .iter()
                .cloned()
                .chain(std::iter::once("  value TEXT".to_owned()))
                .collect::<Vec<_>>()
                .join(",\n");
            out.push_str(&format!(
                "CREATE TEMP TABLE IF NOT EXISTS {new_table} (\n{new_cols}\n);\n"
            ));
            out.push_str(&format!("DELETE FROM {new_table};\n"));
            let id_part = id_part_expr(engine, spec.transform, "t.token");
            let pos = position_condition(engine, spec.transform, "t.n", "t.token");
            let numeric = format!(
                "({id_part}) <> '' AND ({id_part}) = CAST(CAST(({id_part}) AS INTEGER) AS TEXT)"
            );
            let lookup = format!(
                "(SELECT CAST(m.new_id AS TEXT) FROM {map_temp} AS m WHERE m.old_id = CAST(({id_part}) AS INTEGER))"
            );
            let new_token = match spec.transform {
                Transform::FirstComma => format!(
                    "CASE WHEN {pos} AND {numeric} THEN COALESCE({lookup}, ({id_part})) || substr(t.token, instr(t.token, ',')) ELSE t.token END"
                ),
                _ => format!(
                    "CASE WHEN {pos} AND {numeric} THEN COALESCE({lookup}, t.token) ELSE t.token END"
                ),
            };
            let pk_t_cols = spec
                .pk
                .iter()
                .map(|pk| format!("t.{}", ident(engine, pk)))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!(
                "INSERT INTO {new_table} ({pk_list}, value)\nSELECT {pk_list}, group_concat(new_token, {delim})\nFROM (\n  SELECT {pk_t_cols}, t.n, {new_token} AS new_token\n  FROM {tok_table} AS t\n  ORDER BY {order_cols}\n)\nGROUP BY {group_cols};\n",
                order_cols = spec
                    .pk
                    .iter()
                    .map(|pk| format!("t.{}", ident(engine, pk)))
                    .chain(std::iter::once("t.n".to_owned()))
                    .collect::<Vec<_>>()
                    .join(", "),
                group_cols = pk_list,
            ));
            emit_new_to_target(out, engine, spec, &new_table);
        }
        SqlEngine::Mysql => {
            let tok_cols = pk_defs
                .iter()
                .cloned()
                .chain([
                    "  `n` INT NOT NULL".to_owned(),
                    "  `token` TEXT".to_owned(),
                    "  `rest` TEXT".to_owned(),
                    "  `more` TINYINT NOT NULL".to_owned(),
                ])
                .collect::<Vec<_>>()
                .join(",\n");
            out.push_str(&format!(
                "CREATE TEMPORARY TABLE IF NOT EXISTS `{tok_table}` (\n{tok_cols}\n);\n"
            ));
            out.push_str(&format!("DELETE FROM `{tok_table}`;\n"));
            let src = source_expr(engine, Some("c"), spec.source_cols);
            let initial_token = format!(
                "IF(LOCATE({delim}, {src}) > 0, SUBSTRING_INDEX({src}, {delim}, 1), {src})"
            );
            let initial_rest = format!(
                "IF(LOCATE({delim}, {src}) > 0, SUBSTRING({src}, LOCATE({delim}, {src}) + 1), '')"
            );
            let initial_more = format!("IF(LOCATE({delim}, {src}) > 0, 1, 0)");
            let rec_token = format!(
                "IF(LOCATE({delim}, `rest`) > 0, SUBSTRING_INDEX(`rest`, {delim}, 1), `rest`)"
            );
            let rec_rest = format!(
                "IF(LOCATE({delim}, `rest`) > 0, SUBSTRING(`rest`, LOCATE({delim}, `rest`) + 1), '')"
            );
            let rec_more = format!("IF(LOCATE({delim}, `rest`) > 0, 1, 0)");
            let cte_cols = spec
                .pk
                .iter()
                .map(|pk| ident(engine, pk))
                .chain(
                    ["n", "token", "rest", "more"]
                        .into_iter()
                        .map(|name| ident(engine, name)),
                )
                .collect::<Vec<_>>()
                .join(", ");
            let pk_select = spec
                .pk
                .iter()
                .map(|pk| format!("`c`.{}", ident(engine, pk)))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!(
                "INSERT INTO `{tok_table}` ({pk_list}, `n`, `token`, `rest`, `more`)\nWITH RECURSIVE `tokens`({cte_cols}) AS (\n  SELECT {pk_select}, 1,\n    {initial_token},\n    {initial_rest},\n    {initial_more}\n  FROM {table} AS `c`\n  WHERE {src} IS NOT NULL AND {src} <> ''\n  UNION ALL\n  SELECT {pk_list}, `n` + 1,\n    {rec_token},\n    {rec_rest},\n    {rec_more}\n  FROM `tokens`\n  WHERE `more` = 1\n)\nSELECT {pk_list}, `n`, `token`, `rest`, `more` FROM `tokens`;\n"
            ));

            let new_cols = pk_defs
                .iter()
                .cloned()
                .chain(std::iter::once("  `value` LONGTEXT".to_owned()))
                .collect::<Vec<_>>()
                .join(",\n");
            out.push_str(&format!(
                "CREATE TEMPORARY TABLE IF NOT EXISTS `{new_table}` (\n{new_cols}\n);\n"
            ));
            out.push_str(&format!("DELETE FROM `{new_table}`;\n"));
            let id_part = id_part_expr(engine, spec.transform, "`t`.`token`");
            let pos = position_condition(engine, spec.transform, "`t`.`n`", "`t`.`token`");
            let numeric = format!(
                "({id_part}) <> '' AND ({id_part}) = CAST(CAST(({id_part}) AS UNSIGNED) AS CHAR)"
            );
            let lookup = format!(
                "(SELECT CAST(`m`.`new_id` AS CHAR) FROM {map_temp} AS `m` WHERE `m`.`old_id` = CAST(({id_part}) AS UNSIGNED))"
            );
            let new_token = match spec.transform {
                Transform::FirstComma => format!(
                    "CASE WHEN {pos} AND {numeric} THEN CONCAT(COALESCE({lookup}, ({id_part})), SUBSTRING(`t`.`token`, LOCATE(',', `t`.`token`))) ELSE `t`.`token` END"
                ),
                _ => format!(
                    "CASE WHEN {pos} AND {numeric} THEN COALESCE({lookup}, `t`.`token`) ELSE `t`.`token` END"
                ),
            };
            out.push_str(&format!(
                "INSERT INTO `{new_table}` ({pk_list}, `value`)\nSELECT {pk_list}, GROUP_CONCAT(`new_token` ORDER BY `n` SEPARATOR {delim})\nFROM (\n  SELECT {pk_list_cols}, `t`.`n`, {new_token} AS `new_token`\n  FROM `{tok_table}` AS `t`\n) AS `r`\nGROUP BY {group_cols};\n",
                pk_list_cols = spec
                    .pk
                    .iter()
                    .map(|pk| format!("`t`.{}", ident(engine, pk)))
                    .collect::<Vec<_>>()
                    .join(", "),
                group_cols = pk_list,
            ));
            emit_new_to_target(out, engine, spec, &new_table);
        }
    }
    // Keep a shared-order drop for both engines so a re-run in one connection
    // starts clean even though the guard makes the updates a no-op.
    match engine {
        SqlEngine::Sqlite => {
            out.push_str(&format!("DROP TABLE IF EXISTS {tok_table};\n"));
            out.push_str(&format!("DROP TABLE IF EXISTS {new_table};\n"));
        }
        SqlEngine::Mysql => {
            out.push_str(&format!("DROP TEMPORARY TABLE IF EXISTS `{tok_table}`;\n"));
            out.push_str(&format!("DROP TEMPORARY TABLE IF EXISTS `{new_table}`;\n"));
        }
    }
}

fn emit_new_to_target(out: &mut String, engine: SqlEngine, spec: &PackedColumn, new_table: &str) {
    let table = ident(engine, spec.table);
    let pk_join: Vec<String> = spec
        .pk
        .iter()
        .map(|pk| match engine {
            SqlEngine::Sqlite => format!("c.{} = r.{}", ident(engine, pk), ident(engine, pk)),
            SqlEngine::Mysql => {
                format!("`c`.{} = `r`.{}", ident(engine, pk), ident(engine, pk))
            }
        })
        .collect();
    let pk_join = pk_join.join(" AND ");
    match engine {
        SqlEngine::Sqlite => {
            out.push_str(&format!("UPDATE {table} AS c\nSET "));
            if spec.target_cols.len() == 1 {
                out.push_str(&format!(
                    "{} = r.value\n",
                    ident(engine, spec.target_cols[0])
                ));
            } else {
                let first = spec.target_cols[0];
                let second = spec.target_cols[1];
                out.push_str(&format!(
                    "{} = substr(r.value, 1, 255),\n  {} = CASE WHEN length(r.value) > 255 THEN substr(r.value, 256) ELSE '' END\n",
                    ident(engine, first),
                    ident(engine, second)
                ));
            }
            out.push_str(&format!("FROM {new_table} AS r\nWHERE {pk_join};\n"));
        }
        SqlEngine::Mysql => {
            out.push_str(&format!(
                "UPDATE {table} AS `c`\nJOIN `{new_table}` AS `r` ON {pk_join}\nSET "
            ));
            if spec.target_cols.len() == 1 {
                out.push_str(&format!(
                    "`c`.{} = `r`.`value`;\n",
                    ident(engine, spec.target_cols[0])
                ));
            } else {
                let first = spec.target_cols[0];
                let second = spec.target_cols[1];
                out.push_str(&format!(
                    "`c`.{} = LEFT(`r`.`value`, 255),\n  `c`.{} = IF(CHAR_LENGTH(`r`.`value`) > 255, SUBSTRING(`r`.`value`, 256), '');\n",
                    ident(engine, first),
                    ident(engine, second)
                ));
            }
        }
    }
}

pub(crate) fn generate(
    schema: ServerSchema,
    engine: SqlEngine,
    mapping: &IdMapping,
    migration_id: &str,
) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut notes: Vec<String> = Vec::new();
    let schema_file = match (schema, engine) {
        (ServerSchema::EoVerity, SqlEngine::Sqlite) => "../eo-verity/server/sql/schema.sqlite.sql",
        (ServerSchema::EoVerity, SqlEngine::Mysql) => "../eo-verity/server/sql/schema.mysql.sql",
        (ServerSchema::Eoserv, _) => "../etheos/install.sql",
        (ServerSchema::Reoserv, SqlEngine::Sqlite) => {
            "../reoserv/data/migrations/0001-bootstrap.sqlite.sql"
        }
        (ServerSchema::Reoserv, SqlEngine::Mysql) => {
            "../reoserv/data/migrations/0001-bootstrap.mysql.sql"
        }
    };
    out.push_str("-- EO Studio player-data id migration\n");
    out.push_str(&format!("-- migration id: {migration_id}\n"));
    out.push_str(&format!(
        "-- server schema: {schema} (schema rows: {schema_file})\n"
    ));
    out.push_str(&format!("-- engine: {engine}\n"));
    out.push_str("-- Guarded by eostudio_migrations; safe to run more than once.\n");
    out.push_str("-- Id changes:\n");
    for (table, changes) in &mapping.tables {
        if changes.is_empty() {
            continue;
        }
        let rendered: Vec<String> = changes
            .iter()
            .map(|(old, new)| format!("{old}->{new}"))
            .collect();
        out.push_str(&format!("--   {table}: {}\n", rendered.join(", ")));
    }
    out.push('\n');

    match engine {
        SqlEngine::Sqlite => {
            out.push_str(
                "CREATE TABLE IF NOT EXISTS eostudio_migrations (\n  id TEXT NOT NULL PRIMARY KEY\n);\n",
            );
            out.push_str("BEGIN;\n\n");
        }
        SqlEngine::Mysql => {
            out.push_str(
                "CREATE TABLE IF NOT EXISTS `eostudio_migrations` (\n  `id` VARCHAR(128) NOT NULL PRIMARY KEY\n);\n",
            );
            out.push_str("START TRANSACTION;\n\n");
        }
    }

    // Temp mapping tables for every changed table.
    for (table, changes) in &mapping.tables {
        if changes.is_empty() {
            continue;
        }
        emit_map_table(&mut out, engine, table, changes, migration_id);
        out.push('\n');
    }

    // Integer columns.
    for column in scalar_columns(schema) {
        if let Some(changes) = table_map(mapping, column.map_table) {
            emit_scalar(&mut out, engine, &column, changes);
            out.push('\n');
        }
    }

    // Packed text columns.
    let mut counter = 0usize;
    for spec in packed_columns(schema) {
        if let Some(changes) = table_map(mapping, spec.map_table) {
            emit_packed(&mut out, engine, counter, &spec, changes);
            counter += 1;
            out.push('\n');
        }
    }

    if let Some(npc_kills) = npc_kills_column(schema)
        && table_map(mapping, "npcs").is_some()
    {
        let note = format!(
            "{}.{} is a JSON object keyed by NPC id; SQL scripts leave it for `eostudio-cli migrate-db` ({}).",
            npc_kills.table, npc_kills.column, npc_kills.source
        );
        out.push_str(&format!("-- note: {note}\n"));
        notes.push(note);
    }
    let not_id_note = match schema {
        ServerSchema::EoVerity => {
            "skincolor is a skin enum, not an id into a record table; left unchanged."
        }
        ServerSchema::Eoserv | ServerSchema::Reoserv => {
            "race is a skin enum and home is an inn name string, not numeric record ids; left unchanged."
        }
    };
    let note = not_id_note.to_owned();
    out.push_str(&format!("-- note: {note}\n"));
    notes.push(note);

    match engine {
        SqlEngine::Sqlite => {
            out.push_str(&format!(
                "INSERT OR IGNORE INTO eostudio_migrations (id) VALUES ({});\n",
                sql_string(migration_id)
            ));
            out.push_str("COMMIT;\n");
        }
        SqlEngine::Mysql => {
            out.push_str(&format!(
                "INSERT IGNORE INTO `eostudio_migrations` (`id`) VALUES ({});\n",
                sql_string(migration_id)
            ));
            out.push_str("COMMIT;\n");
        }
    }
    (out, notes)
}
