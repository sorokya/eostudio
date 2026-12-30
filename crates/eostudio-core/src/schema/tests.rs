use super::*;

const SHOPS_TOML: &str = include_str!("../../tests/data/shops.toml");
const SCHEMA_DOC: &str = include_str!("../../../../docs/schema.md");
const KNOWN_TABLES: &[&str] = &["shops", "items", "classes", "spells", "npcs", "maps"];

fn parse(source: &str, known_tables: &[&str]) -> Result<Schema, SchemaErrors> {
    let file = toml::from_str::<toml::Value>(source)
        .ok()
        .and_then(|value| {
            value
                .get("table")
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
        })
        .map_or_else(|| "test.toml".to_owned(), |table| format!("{table}.toml"));
    Schema::parse(&file, source, known_tables)
}

fn errors(source: &str, known_tables: &[&str]) -> Vec<SchemaError> {
    match parse(source, known_tables) {
        Ok(_) => panic!("expected schema errors, but parsing succeeded"),
        Err(errors) => errors.into_inner(),
    }
}

fn has_kind(errors: &[SchemaError], name: &str) -> bool {
    errors.iter().any(|error| error.kind.name() == name)
}

#[test]
fn docs_example_is_the_same_toml_as_the_test_fixture() {
    let bodies: Vec<&str> = SCHEMA_DOC
        .split("```toml\n")
        .skip(1)
        .map(|block| {
            block
                .split("\n```")
                .next()
                .expect("docs/schema.md toml block is closed")
        })
        .collect();
    assert!(
        bodies
            .iter()
            .any(|body| body.trim_end() == SHOPS_TOML.trim_end()),
        "docs/schema.md should contain the complete shops example verbatim"
    );
}

#[test]
fn parses_and_validates_the_docs_example() {
    let schema = Schema::parse("schema/shops.toml", SHOPS_TOML, KNOWN_TABLES)
        .expect("the docs example validates");
    assert_eq!(schema.table, "shops");
    let names: Vec<&str> = schema
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "behavior_id",
            "name",
            "min_level",
            "max_level",
            "class_requirement",
            "trades",
            "crafts",
        ]
    );
    assert_eq!(
        schema.field("behavior_id").expect("field").roles,
        vec![Role::BehaviorId, Role::Id]
    );
    assert_eq!(
        schema.field("class_requirement").expect("field").reference,
        Some(FieldRef::Table("classes".to_owned()))
    );
    let FieldType::List {
        min_items,
        max_items,
        ..
    } = &schema.field("trades").expect("trades").ty
    else {
        panic!("trades should be a list");
    };
    assert_eq!((*min_items, *max_items), (0, 64008));
    let FieldType::List {
        max_items: crafts_max,
        ..
    } = &schema.field("crafts").expect("crafts").ty
    else {
        panic!("crafts should be a list");
    };
    assert_eq!(crafts_max, &252);

    // Spans survive into the parsed model for the schema editor.
    let name_field = schema.field("name").expect("name field");
    let field_span = name_field.span.clone().expect("field span");
    assert!(
        SHOPS_TOML[field_span.clone()].contains("name"),
        "field span points at the field name: {:?}",
        &SHOPS_TOML[field_span]
    );

    let vanilla = schema.layout("vanilla").expect("vanilla layout");
    assert_eq!(vanilla.header.magic.as_deref(), Some("ESF"));
    assert!(
        vanilla.header.items.is_empty(),
        "vanilla ShopFile header is magic only (eo-protocol + Shopvalues.cpp)"
    );
    assert_eq!(vanilla.items.len(), 10);
    assert_eq!(
        vanilla.items[1].encoding,
        Encoding::Length {
            name: "name_length".to_owned(),
            encoding: ScalarEncoding::Char,
        }
    );
    assert_eq!(
        vanilla.items[2].encoding,
        Encoding::String {
            length: StringLength::Length("name_length".to_owned()),
        }
    );
    assert_eq!(
        vanilla.items[3].encoding,
        Encoding::Char,
        "vanilla min_level is a char"
    );
    let item_span = vanilla.items[0].span.clone().expect("layout item span");
    assert!(
        SHOPS_TOML[item_span].contains("behavior_id"),
        "layout item span points at the bound field"
    );
    let Encoding::Array { count, items } = &vanilla.items[9].encoding else {
        panic!("crafts should be an array");
    };
    assert_eq!(count, &ArrayCount::Length("crafts_count".to_owned()));
    assert_eq!(items.len(), 2);
    let Encoding::Array {
        count: ingredients_count,
        ..
    } = &items[1].encoding
    else {
        panic!("ingredients should be an array");
    };
    assert_eq!(ingredients_count, &ArrayCount::Fixed(4));

    let deep = schema.layout("deep").expect("deep layout");
    assert_eq!(deep.header.magic.as_deref(), Some("ESF"));
    let roles: Vec<HeaderRole> = deep.header.items.iter().map(|item| item.role).collect();
    assert_eq!(
        roles,
        [
            HeaderRole::Checksum,
            HeaderRole::Checksum,
            HeaderRole::RecordCount,
            HeaderRole::Version,
        ]
    );
    assert_eq!(deep.items.len(), 10);
    assert_eq!(
        deep.items[3].encoding,
        Encoding::Short,
        "deep min_level is a short (reoserv load_shop_file.rs)"
    );
    assert_eq!(deep.items[4].encoding, Encoding::Short);
}

#[test]
fn parses_enums_structs_lists_grouped_lengths_and_attach_to() {
    let source = r#"
table = "drops"
attach_to = "npcs"
owner_field = "npc_id"

[enums.Kind]
Alpha = 0
Beta = 1

[[fields]]
name = "npc_id"
type = "int"
min = 0
max = 64008
roles = ["owner"]

[[fields]]
name = "name"
type = "string"
max_length = 20
roles = ["name"]
default = ""

[[fields]]
name = "chant"
type = "string"
max_length = 20
default = ""

[[fields]]
name = "kind"
type = "enum"
enum = "Kind"
default = "Alpha"

[[fields]]
name = "target"
type = "int"
min = 0
max = 64008
roles = ["ref"]
ref = { by = "kind", map = { Alpha = "items", Beta = "spells" } }

[[fields]]
name = "flags"
type = "struct"
fields = [
  { name = "active", type = "bool", default = true },
  { name = "code", type = "string", max_length = 8, default = "abc" },
]

[[fields]]
name = "values"
type = "list"
min_items = 4
max_items = 4
of = { type = "int", min = 0, max = 64008 }
default = [1, 2, 3, 4]

[layouts.vanilla.header]
magic = "ESF"
items = [
  { name = "c1", role = "checksum", encoding = "short" },
  { name = "c2", role = "checksum", encoding = "short" },
  { name = "count", role = "record_count", encoding = "short" },
  { name = "version", role = "version", encoding = "char" },
]

[layouts.vanilla]

[[layouts.vanilla.items]]
length = "name_length"
encoding = "char"

[[layouts.vanilla.items]]
length = "chant_length"
encoding = "char"

[[layouts.vanilla.items]]
field = "name"
encoding = "string"
length = "name_length"

[[layouts.vanilla.items]]
field = "chant"
encoding = "string"
length = "chant_length"

[[layouts.vanilla.items]]
field = "npc_id"
encoding = "short"

[[layouts.vanilla.items]]
field = "kind"
encoding = "byte"

[[layouts.vanilla.items]]
field = "target"
encoding = "int"

[[layouts.vanilla.items]]
field = "flags"
encoding = "struct"
items = [
  { field = "active", encoding = "byte" },
  { field = "code", encoding = "fixed_string", length = 8, pad = 255 },
]

[[layouts.vanilla.items]]
field = "values"
encoding = "array"
count = 4
items = [{ encoding = "short" }]
"#;
    let schema = parse(source, &["drops", "npcs", "items", "spells"]).expect("valid schema");
    assert_eq!(
        schema.attach_to,
        Some(Attachment {
            table: "npcs".to_owned(),
            owner_field: "npc_id".to_owned(),
        })
    );
    assert_eq!(schema.enums["Kind"].value("Beta"), Some(1));
    assert_eq!(
        schema.field("kind").expect("kind").default,
        Some(DefaultValue::Enum("Alpha".to_owned()))
    );
    assert_eq!(
        schema.field("values").expect("values").default,
        Some(DefaultValue::List(vec![
            DefaultValue::Int(1),
            DefaultValue::Int(2),
            DefaultValue::Int(3),
            DefaultValue::Int(4),
        ]))
    );
    let layout = schema.layout("vanilla").expect("layout");
    assert_eq!(layout.header.items.len(), 4);
    assert_eq!(
        layout.items[0].encoding,
        Encoding::Length {
            name: "name_length".to_owned(),
            encoding: ScalarEncoding::Char,
        }
    );
    assert_eq!(
        layout.items[1].encoding,
        Encoding::Length {
            name: "chant_length".to_owned(),
            encoding: ScalarEncoding::Char,
        }
    );
    assert_eq!(
        layout.items[2].encoding,
        Encoding::String {
            length: StringLength::Length("name_length".to_owned()),
        }
    );
    let Encoding::Struct { items } = &layout.items[7].encoding else {
        panic!("flags should be a struct");
    };
    assert_eq!(
        items[1].encoding,
        Encoding::FixedString {
            length: 8,
            pad: 255
        }
    );
    assert!(layout.items[7].span.is_some());
    assert!(items[1].span.is_some());
}

#[test]
fn duplicate_field_names_are_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "int"
min = 0
max = 10

[[fields]]
name = "x"
type = "int"
min = 0
max = 10
"#;
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "duplicate_field"), "{errors:?}");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "duplicate_field")
        .expect("duplicate error");
    assert_eq!(error.file, "test.toml");
    assert!(error.line.is_some());
    assert!(error.column.is_some());
    assert!(error.path.contains("fields.x"));
}

#[test]
fn unknown_role_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "int"
min = 0
max = 10
roles = ["bogus"]
"#;
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "unknown_role"), "{errors:?}");
}

#[test]
fn static_ref_to_unknown_table_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "int"
min = 0
max = 10
ref = "missing"
"#;
    let errors = errors(source, &["test"]);
    assert!(has_kind(&errors, "unknown_table"), "{errors:?}");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "unknown_table")
        .expect("unknown table error");
    assert!(error.path.contains("fields.x.ref"));
}

#[test]
fn polymorphic_ref_by_must_be_an_enum_field() {
    let source = r#"
table = "test"

[enums.Kind]
A = 0

[[fields]]
name = "kind"
type = "string"
max_length = 10

[[fields]]
name = "x"
type = "int"
min = 0
max = 10
ref = { by = "kind", map = { A = "test" } }
"#;
    let errors = errors(source, &["test"]);
    assert!(has_kind(&errors, "ref_by_not_enum"), "{errors:?}");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "ref_by_not_enum")
        .expect("ref_by_not_enum error");
    assert!(error.path.contains("fields.x.ref"));
}

#[test]
fn polymorphic_ref_map_keys_must_be_enum_values() {
    let source = r#"
table = "test"

[enums.Kind]
A = 0

[[fields]]
name = "kind"
type = "enum"
enum = "Kind"

[[fields]]
name = "x"
type = "int"
min = 0
max = 10
ref = { by = "kind", map = { Missing = "test" } }
"#;
    let errors = errors(source, &["test"]);
    assert!(has_kind(&errors, "ref_map_unknown_value"), "{errors:?}");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "ref_map_unknown_value")
        .expect("ref_map_unknown_value error");
    assert!(error.path.contains("map.Missing"));
}

#[test]
fn layout_item_bound_to_missing_field_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "int"
min = 0
max = 10

[layouts.vanilla]

[[layouts.vanilla.items]]
field = "nope"
encoding = "short"
"#;
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "missing_field"), "{errors:?}");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "missing_field")
        .expect("missing field error");
    assert!(error.path.contains("layouts.vanilla.items[0]"));
}

#[test]
fn int_bounds_that_do_not_fit_the_encoding_are_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "int"
min = 0
max = 70000

[layouts.vanilla]

[[layouts.vanilla.items]]
field = "x"
encoding = "short"
"#;
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "bound_exceeds_encoding"), "{errors:?}");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "bound_exceeds_encoding")
        .expect("bound error");
    assert!(error.path.contains("layouts.vanilla.items[0].encoding"));
    match &error.kind {
        SchemaErrorKind::BoundExceedsEncoding {
            field,
            encoding,
            max,
            enc_max,
            ..
        } => {
            assert_eq!(field, "x");
            assert_eq!(encoding, "short");
            assert_eq!(*max, 70000);
            assert_eq!(*enc_max, EO_SHORT_MAX);
        }
        other => panic!("unexpected error kind: {other:?}"),
    }
}

#[test]
fn level_fields_cannot_exceed_their_encoding_capacity() {
    let char_source = r#"
table = "test"

[[fields]]
name = "level_requirement"
type = "int"
min = 0
max = 253
unit = "level"

[layouts.vanilla]

[[layouts.vanilla.items]]
field = "level_requirement"
encoding = "char"
"#;
    let errors = errors(char_source, &[]);
    assert!(has_kind(&errors, "bound_exceeds_encoding"), "{errors:?}");

    let char_ok = char_source.replace("max = 253", "max = 252");
    let schema = parse(&char_ok, &[]).expect("char level max 252 is accepted");
    assert!(matches!(
        schema.field("level_requirement").map(|field| &field.ty),
        Some(FieldType::Int { max: 252, .. })
    ));

    let short_ok = char_source.replace("encoding = \"char\"", "encoding = \"short\"");
    let schema = parse(&short_ok, &[]).expect("short level max 253 is accepted");
    assert!(matches!(
        schema.field("level_requirement").map(|field| &field.ty),
        Some(FieldType::Int { max: 253, .. })
    ));
}

#[test]
fn incompatible_field_type_for_encoding_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "string"
max_length = 10

[layouts.vanilla]

[[layouts.vanilla.items]]
field = "x"
encoding = "short"
"#;
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "incompatible_encoding"), "{errors:?}");
}

#[test]
fn enum_value_that_does_not_fit_the_encoding_is_rejected() {
    let source = r#"
table = "test"

[enums.Big]
One = 0
TooBig = 300

[[fields]]
name = "x"
type = "enum"
enum = "Big"

[layouts.vanilla]

[[layouts.vanilla.items]]
field = "x"
encoding = "char"
"#;
    let errors = errors(source, &[]);
    assert!(
        has_kind(&errors, "enum_value_exceeds_encoding"),
        "{errors:?}"
    );
}

#[test]
fn string_max_length_that_does_not_fit_prefix_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "string"
max_length = 300

[layouts.vanilla]

[[layouts.vanilla.items]]
field = "x"
encoding = "string"
prefix = "char"
"#;
    let errors = errors(source, &[]);
    assert!(
        has_kind(&errors, "string_too_long_for_encoding"),
        "{errors:?}"
    );
}

#[test]
fn string_max_length_that_does_not_fit_named_length_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "string"
max_length = 300

[layouts.vanilla]

[[layouts.vanilla.items]]
length = "x_length"
encoding = "char"

[[layouts.vanilla.items]]
field = "x"
encoding = "string"
length = "x_length"
"#;
    let errors = errors(source, &[]);
    assert!(
        has_kind(&errors, "string_too_long_for_encoding"),
        "{errors:?}"
    );
}

#[test]
fn list_max_items_that_does_not_fit_named_length_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "values"
type = "list"
min_items = 0
max_items = 300
of = { type = "int", min = 0, max = 10 }

[layouts.vanilla]

[[layouts.vanilla.items]]
length = "values_count"
encoding = "char"

[[layouts.vanilla.items]]
field = "values"
encoding = "array"
count = "values_count"
items = [{ encoding = "short" }]
"#;
    let errors = errors(source, &[]);
    assert!(
        has_kind(&errors, "list_too_long_for_encoding"),
        "{errors:?}"
    );
}

#[test]
fn fixed_array_count_must_match_list_bounds() {
    let source = r#"
table = "test"

[[fields]]
name = "values"
type = "list"
min_items = 0
max_items = 10
of = { type = "int", min = 0, max = 10 }

[layouts.vanilla]

[[layouts.vanilla.items]]
field = "values"
encoding = "array"
count = 4
items = [{ encoding = "short" }]
"#;
    let errors = errors(source, &[]);
    assert!(
        has_kind(&errors, "fixed_array_count_mismatch"),
        "{errors:?}"
    );
}

#[test]
fn unused_length_item_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "string"
max_length = 10

[layouts.vanilla]

[[layouts.vanilla.items]]
length = "unused_length"
encoding = "char"

[[layouts.vanilla.items]]
field = "x"
encoding = "string"
prefix = "char"
"#;
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "length_unused"), "{errors:?}");
}

#[test]
fn undefined_length_reference_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "string"
max_length = 10

[layouts.vanilla]

[[layouts.vanilla.items]]
field = "x"
encoding = "string"
length = "missing_length"
"#;
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "length_undefined"), "{errors:?}");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "length_undefined")
        .expect("undefined length error");
    assert!(error.path.contains("layouts.vanilla.items[0].length"));
}

#[test]
fn later_length_reference_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "string"
max_length = 10

[layouts.vanilla]

[[layouts.vanilla.items]]
field = "x"
encoding = "string"
length = "x_length"

[[layouts.vanilla.items]]
length = "x_length"
encoding = "char"
"#;
    let errors = errors(source, &[]);
    assert!(
        has_kind(&errors, "length_used_before_definition"),
        "{errors:?}"
    );
    assert!(
        !has_kind(&errors, "length_unused"),
        "a later reference claims the length so it is not also reported unused: {errors:?}"
    );
}

#[test]
fn two_consumers_of_one_length_item_are_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "string"
max_length = 10

[[fields]]
name = "y"
type = "string"
max_length = 10

[layouts.vanilla]

[[layouts.vanilla.items]]
length = "shared_length"
encoding = "char"

[[layouts.vanilla.items]]
field = "x"
encoding = "string"
length = "shared_length"

[[layouts.vanilla.items]]
field = "y"
encoding = "string"
length = "shared_length"
"#;
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "length_ref_used_twice"), "{errors:?}");
}

#[test]
fn attach_to_unknown_table_is_rejected() {
    let source = r#"
table = "drops"
attach_to = "missing"
owner_field = "npc_id"

[[fields]]
name = "npc_id"
type = "int"
min = 0
max = 100
"#;
    let errors = errors(source, &["npcs"]);
    assert!(has_kind(&errors, "unknown_table"), "{errors:?}");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "unknown_table")
        .expect("unknown table error");
    assert_eq!(error.path, "attach_to");
}

#[test]
fn invalid_default_is_rejected() {
    let source = r#"
table = "test"

[[fields]]
name = "level"
type = "int"
min = 1
max = 10
default = 11
"#;
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "invalid_default"), "{errors:?}");
}

#[test]
fn toml_errors_carry_line_and_column() {
    let source = "table = \n";
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "toml"), "{errors:?}");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "toml")
        .expect("toml error");
    assert_eq!(error.file, "test.toml");
    assert!(error.line.is_some());
    assert!(error.column.is_some());
}

#[test]
fn multiple_errors_are_returned_together() {
    let source = r#"
table = "test"

[[fields]]
name = "x"
type = "int"
min = 0
max = 10
roles = ["nope"]

[[fields]]
name = "x"
type = "int"
min = 0
max = 10
"#;
    let errors = errors(source, &[]);
    assert!(has_kind(&errors, "unknown_role"), "{errors:?}");
    assert!(has_kind(&errors, "duplicate_field"), "{errors:?}");
}

#[test]
fn presets_validate_and_list_fields_and_roles() {
    assert_eq!(super::presets::preset_names()[0], "0.3.x");
    assert_eq!(super::presets::TABLE_NAMES.len(), 10);
    for preset in super::presets::preset_names() {
        let schemas = super::presets::load(preset);
        let tables: Vec<&str> = schemas.iter().map(|schema| schema.table.as_str()).collect();
        assert_eq!(tables, super::presets::TABLE_NAMES, "preset {preset}");
        for schema in &schemas {
            let roles: Vec<String> = schema
                .fields
                .iter()
                .filter(|field| !field.roles.is_empty())
                .map(|field| {
                    format!(
                        "{}:[{}]",
                        field.name,
                        field
                            .roles
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                })
                .collect();
            println!(
                "{} {} ({} fields, {} layouts): {}",
                preset,
                schema.table,
                schema.fields.len(),
                schema.layouts.len(),
                roles.join(" ")
            );
        }
    }
    // Roles the app relies on are present in the default preset.
    let items = super::presets::load_table("0.3.x", "items").expect("items");
    assert!(items.field("name").is_some_and(|f| f.role(&Role::Name)));
    assert!(
        items
            .field("graphic_id")
            .is_some_and(|f| f.role(&Role::Graphic(Some("gfx023".to_owned()))))
    );
    assert!(items.field("type").is_some_and(|f| f.role(&Role::ItemType)));
    assert!(
        items
            .field("type")
            .is_some_and(|f| f.role(&Role::EquipSlot))
    );
    assert!(
        items
            .field("str")
            .is_some_and(|f| f.role(&Role::Stat(Stat::Str)))
    );
    assert!(
        items
            .field("class_requirement")
            .and_then(|f| f.reference.clone())
            == Some(FieldRef::Table("classes".to_owned()))
    );

    let npcs = super::presets::load_table("0.3.x", "npcs").expect("npcs");
    assert!(
        npcs.field("graphic_id")
            .is_some_and(|f| f.role(&Role::Graphic(Some("gfx021".to_owned()))))
    );
    assert!(npcs.field("type").is_some_and(|f| f.role(&Role::NpcType)));
    assert!(
        npcs.field("behavior_id")
            .is_some_and(|f| f.role(&Role::BehaviorId))
    );
    assert!(matches!(
        npcs.field("behavior_id").and_then(|f| f.reference.clone()),
        Some(FieldRef::Polymorphic { .. })
    ));

    let spells = super::presets::load_table("0.3.x", "spells").expect("spells");
    assert!(
        spells
            .field("icon_id")
            .is_some_and(|f| f.role(&Role::Graphic(Some("gfx025".to_owned()))))
    );
    assert!(
        spells
            .field("graphic_id")
            .is_some_and(|f| f.role(&Role::Graphic(Some("gfx024".to_owned()))))
    );

    let shops = super::presets::load_table("0.3.x", "shops").expect("shops");
    assert!(shops.layout("vanilla").is_some());
    assert!(shops.layout("deep").is_some());
    let drops = super::presets::load_table("0.3.x", "drops").expect("drops");
    assert_eq!(
        drops.attach_to.as_ref().map(|a| a.table.as_str()),
        Some("npcs")
    );
    let talk = super::presets::load_table("0.3.x", "talk").expect("talk");
    assert_eq!(
        talk.attach_to.as_ref().map(|a| a.table.as_str()),
        Some("npcs")
    );
}

#[test]
fn preset_time_fields_have_units_and_mention_each_server() {
    fn assert_time_field(preset: &str, path: &str, unit: Option<&str>, help: Option<&str>) {
        let unit = unit.unwrap_or("");
        assert!(
            !unit.trim().is_empty(),
            "{preset} {path} should carry a unit label"
        );
        let help = help.expect("help text");
        let lower = help.to_ascii_lowercase();
        for name in ["original server", "eoserv", "reoserv", "game client"] {
            assert!(
                lower.contains(name),
                "{preset} {path} help should mention `{name}`: {help}"
            );
        }
    }

    for preset in super::presets::preset_names() {
        let schemas = super::presets::load(preset);
        let table = |name: &str| {
            schemas
                .iter()
                .find(|schema| schema.table == name)
                .unwrap_or_else(|| panic!("{preset} preset table {name}"))
        };

        let items = table("items");
        let spec1 = items.field("spec1").expect("items.spec1");
        let alcohol = spec1
            .hints
            .cases
            .iter()
            .find(|case| case.label.as_deref() == Some("Drunk time"))
            .expect("Alcohol spec1 case");
        assert_time_field(
            preset,
            "items.spec1 (Alcohol)",
            alcohol.unit.as_deref(),
            alcohol.help.as_deref(),
        );

        let spells = table("spells");
        for name in ["cast_time", "target_time"] {
            let field = spells.field(name).expect("spell time field");
            assert_time_field(
                preset,
                &format!("spells.{name}"),
                field.hints.unit.as_deref(),
                field.hints.help.as_deref(),
            );
        }

        let maps = table("maps");
        for (layer_key, expected_unit) in [("spawns", "s"), ("chests", "periods × 78 s")] {
            let layer = maps.entity_layer(layer_key).expect("map entity layer");
            let time = layer
                .fields
                .iter()
                .find(|field| field.name == "time")
                .expect("map time field");
            assert_eq!(
                time.hints.unit.as_deref(),
                Some(expected_unit),
                "{preset} maps.{layer_key}.time unit"
            );
            assert_time_field(
                preset,
                &format!("maps.{layer_key}.time"),
                time.hints.unit.as_deref(),
                time.hints.help.as_deref(),
            );
        }
        let spawns = maps.entity_layer("spawns").expect("spawns layer");
        let spawn_time = spawns
            .fields
            .iter()
            .find(|field| field.name == "time")
            .expect("spawn time");
        let static_case = spawn_time
            .hints
            .cases
            .iter()
            .find(|case| case.label.as_deref() == Some("Direction"))
            .expect("static NPC direction case");
        assert_eq!(
            static_case.unit.as_deref(),
            Some(""),
            "{preset} static NPC direction should have no time unit"
        );
        let direction_help = static_case.help.as_deref().unwrap_or("");
        assert!(
            !direction_help.contains(".cpp") && !direction_help.contains("Npccontrol"),
            "{preset} static direction help should not cite source files: {direction_help}"
        );
    }
}

#[test]
fn preset_0028_and_03_lay_out_vanilla_identically() {
    fn strip_encoding(encoding: &Encoding) -> Encoding {
        match encoding {
            Encoding::Array { count, items } => Encoding::Array {
                count: count.clone(),
                items: strip_items(items),
            },
            Encoding::Struct { items } => Encoding::Struct {
                items: strip_items(items),
            },
            other => other.clone(),
        }
    }
    fn strip_items(items: &[LayoutItem]) -> Vec<LayoutItem> {
        items
            .iter()
            .map(|item| LayoutItem {
                field: item.field.clone(),
                encoding: strip_encoding(&item.encoding),
                span: None,
            })
            .collect()
    }
    for table in super::presets::TABLE_NAMES {
        let old = super::presets::load_table("0.0.28", table).expect("0.0.28 table");
        let new = super::presets::load_table("0.3.x", table).expect("0.3.x table");
        let layout_name = if *table == "maps" { "emf" } else { "vanilla" };
        let old_layout = old.layout(layout_name).expect("0.0.28 layout");
        let new_layout = new.layout(layout_name).expect("0.3.x layout");
        assert_eq!(
            old_layout.header.magic, new_layout.header.magic,
            "header magic differs for {table}"
        );
        assert_eq!(
            old_layout.header.items, new_layout.header.items,
            "header items differ for {table}"
        );
        assert_eq!(
            strip_items(&old_layout.header.fields),
            strip_items(&new_layout.header.fields),
            "header fields differ for {table}"
        );
        assert_eq!(
            strip_items(&old_layout.items),
            strip_items(&new_layout.items),
            "vanilla layout differs for {table}"
        );
    }
}

#[test]
fn scaled_encoding_parses_and_validates() {
    let source = r#"
table = "test"

[[fields]]
name = "rate"
type = "int"
min = 0
max = 64008

[layouts.vanilla]
[[layouts.vanilla.items]]
field = "rate"
encoding = "short"
scale = { numerator = 5, denominator = 32 }
"#;
    let schema = parse(source, &["test"]).expect("scaled schema");
    assert_eq!(
        schema.layout("vanilla").expect("layout").items[0].encoding,
        Encoding::Scaled {
            encoding: ScalarEncoding::Short,
            numerator: 5,
            denominator: 32,
        }
    );

    let bad = r#"
table = "test"

[[fields]]
name = "x"
type = "string"
max_length = 10

[layouts.vanilla]
[[layouts.vanilla.items]]
field = "x"
encoding = "string"
prefix = "char"
scale = { numerator = 1, denominator = 2 }
"#;
    let scale_errors = errors(bad, &["test"]);
    assert!(
        has_kind(&scale_errors, "invalid_layout"),
        "{scale_errors:?}"
    );

    let zero = r#"
table = "test"

[[fields]]
name = "x"
type = "int"
min = 0
max = 10

[layouts.vanilla]
[[layouts.vanilla.items]]
field = "x"
encoding = "short"
scale = { numerator = 0, denominator = 2 }
"#;
    let zero_errors = errors(zero, &["test"]);
    assert!(has_kind(&zero_errors, "invalid_layout"), "{zero_errors:?}");
}

#[test]
fn padded_fixed_array_parses_and_validates() {
    let source = r#"
table = "test"

[[fields]]
name = "values"
type = "list"
min_items = 0
max_items = 3
of = { type = "int", min = 0, max = 10 }

[layouts.vanilla]
[[layouts.vanilla.items]]
field = "values"
encoding = "array"
count = 3
pad_missing = true
items = [{ encoding = "short" }]
"#;
    let schema = parse(source, &["test"]).expect("padded schema");
    let Encoding::Array { count, .. } =
        &schema.layout("vanilla").expect("layout").items[0].encoding
    else {
        panic!("expected array");
    };
    assert_eq!(count, &ArrayCount::FixedPadded(3));

    let bad = errors(&source.replace("count = 3", "count = 4"), &["test"]);
    assert!(has_kind(&bad, "fixed_array_count_mismatch"), "{bad:?}");
}

#[test]
fn id_role_validation() {
    let base = r#"
table = "shops"

[[fields]]
name = "id"
type = "int"
min = 0
max = 64008
roles = ["id"]
"#;
    let schema = parse(base, &["shops"]).expect("single id field validates");
    assert_eq!(
        schema.id_field().map(|field| field.name.as_str()),
        Some("id")
    );

    let two = format!(
        "{base}\n[[fields]]\nname = \"other\"\ntype = \"int\"\nmin = 0\nmax = 10\nroles = [\"id\"]\n"
    );
    let errors_two = errors(&two, &["shops"]);
    assert!(
        has_kind(&errors_two, "multiple_id_fields"),
        "{errors_two:?}"
    );

    let not_int = r#"
table = "shops"

[[fields]]
name = "id"
type = "string"
max_length = 10
roles = ["id"]
"#;
    let errors_type = errors(not_int, &["shops"]);
    assert!(
        has_kind(&errors_type, "id_field_not_int"),
        "{errors_type:?}"
    );

    let attached = r#"
table = "drops"
attach_to = "npcs"
owner_field = "npc_id"

[[fields]]
name = "npc_id"
type = "int"
min = 0
max = 64008
roles = ["owner"]

[[fields]]
name = "id"
type = "int"
min = 0
max = 64008
roles = ["id"]
"#;
    let errors_attached = errors(attached, &["npcs", "drops"]);
    assert!(
        has_kind(&errors_attached, "id_field_attached"),
        "{errors_attached:?}"
    );

    for preset in super::presets::preset_names() {
        for table in ["shops", "skill_masters", "inns"] {
            let schema = super::presets::load_table(preset, table).expect("preset table");
            assert_eq!(
                schema.id_field().map(|field| field.name.as_str()),
                Some("behavior_id"),
                "{preset} {table} should mark behavior_id with the id role"
            );
        }
    }
}

#[test]
fn preset_level_fields_fit_their_encodings() {
    let cap_short = [
        ("items", "level_requirement"),
        ("spells", "max_skill_level"),
    ];
    let cap_252 = [
        ("npcs", "level"),
        ("shops", "min_level"),
        ("shops", "max_level"),
        ("skill_masters", "min_level"),
        ("skill_masters", "max_level"),
        ("inns", "alternate_spawn_level"),
    ];
    for preset in super::presets::preset_names() {
        for (table, field_name) in cap_short {
            let schema = super::presets::load_table(preset, table).expect("preset table");
            let field = schema.field(field_name).expect("level field");
            assert!(
                matches!(field.ty, FieldType::Int { max: 253, .. }),
                "{preset} {table}.{field_name} max should be the level cap 253: {:?}",
                field.ty
            );
        }
        for (table, field_name) in cap_252 {
            let schema = super::presets::load_table(preset, table).expect("preset table");
            let field = schema.field(field_name).expect("level field");
            assert!(
                matches!(field.ty, FieldType::Int { max: 252, .. }),
                "{preset} {table}.{field_name} max should be 252: {:?}",
                field.ty
            );
        }
        let skill_masters = super::presets::load_table(preset, "skill_masters").expect("table");
        let FieldType::List { item, .. } = &skill_masters.field("skills").expect("skills").ty
        else {
            panic!("skills list");
        };
        let FieldType::Struct(fields) = item.as_ref() else {
            panic!("skills struct");
        };
        let level = fields
            .iter()
            .find(|field| field.name == "level_requirement")
            .expect("nested level requirement");
        assert!(
            matches!(level.ty, FieldType::Int { max: 252, .. }),
            "{preset} skills.level_requirement max should be 252"
        );
    }
}

#[test]
fn condition_matches_values_and_helpers_resolve_field_presentation() {
    let source = r#"
table = "items"

[enums.Kind]
Alpha = 0
Teleport = 4

[[fields]]
name = "kind"
type = "enum"
enum = "Kind"
default = "Alpha"

[[fields]]
name = "power"
type = "int"
min = 0
max = 100
default = 0
applies = { field = "kind", values = ["Teleport"] }
label = "Power"
help = "Base help."
unit = "points"
[[fields.cases]]
when = { field = "kind", values = ["Teleport"] }
label = "Map"
help = "Teleport map."
unit = "tiles"
ref = "maps"
[[fields.cases]]
when = { field = "kind", values = ["Alpha"] }
widget = "choice"
labels = ["Off", "On"]

[[fields]]
name = "level"
type = "int"
min = 0
max = 10
default = 0

[[fields]]
name = "secret"
type = "int"
min = 0
max = 10
default = 0
applies = { field = "level", values = [5] }

[groups.Power]
help = "Power group."
applies = { field = "kind", values = ["Teleport"] }

[layouts.vanilla]
"#;
    let schema = parse(source, &["items", "maps"]).expect("schema with conditions");
    let power = schema.field("power").expect("power field");
    let alpha = crate::record::Record::from_iter([
        (
            "kind".to_owned(),
            crate::record::Value::Enum("Alpha".to_owned()),
        ),
        ("level".to_owned(), crate::record::Value::Int(0)),
    ]);
    let teleport = crate::record::Record::from_iter([
        (
            "kind".to_owned(),
            crate::record::Value::Enum("Teleport".to_owned()),
        ),
        ("level".to_owned(), crate::record::Value::Int(5)),
    ]);
    let applies = power.hints.applies.as_ref().expect("applies condition");
    assert_eq!(applies.field, "kind");
    assert_eq!(
        applies.values,
        vec![ConditionValue::Label("Teleport".to_owned())]
    );
    assert!(applies.matches(&crate::record::Value::Enum("Teleport".to_owned())));
    assert!(!applies.matches(&crate::record::Value::Enum("Alpha".to_owned())));
    let int_condition = schema
        .field("secret")
        .and_then(|field| field.hints.applies.as_ref())
        .expect("int applies");
    assert_eq!(int_condition.values, vec![ConditionValue::Int(5)]);
    assert!(int_condition.matches(&crate::record::Value::Int(5)));
    assert!(!int_condition.matches(&crate::record::Value::Int(4)));

    assert!(!power.applies_to(&alpha));
    assert!(power.applies_to(&teleport));
    let alpha_presentation = power.presentation_for(&alpha);
    assert_eq!(alpha_presentation.label.as_deref(), Some("Power"));
    assert_eq!(alpha_presentation.help.as_deref(), Some("Base help."));
    assert_eq!(alpha_presentation.unit.as_deref(), Some("points"));
    assert_eq!(alpha_presentation.widget.as_deref(), Some("choice"));
    assert_eq!(alpha_presentation.labels, vec!["Off", "On"]);
    assert!(alpha_presentation.reference.is_none());
    let teleport_presentation = power.presentation_for(&teleport);
    assert_eq!(teleport_presentation.label.as_deref(), Some("Map"));
    assert_eq!(teleport_presentation.help.as_deref(), Some("Teleport map."));
    assert_eq!(teleport_presentation.unit.as_deref(), Some("tiles"));
    assert_eq!(
        teleport_presentation.reference,
        Some(FieldRef::Table("maps".to_owned()))
    );
    assert!(teleport_presentation.widget.is_none());

    let group = schema.group("Power").expect("group hints");
    assert_eq!(group.help.as_deref(), Some("Power group."));
    assert!(!group.applies_to(&alpha));
    assert!(group.applies_to(&teleport));
    assert!(schema.group("Missing").is_none());
}

#[test]
fn condition_validation_reports_spans_and_paths() {
    let missing_field = r#"
table = "items"

[[fields]]
name = "power"
type = "int"
min = 0
max = 10
applies = { field = "kind", values = ["Teleport"] }
"#;
    let errs = errors(missing_field, &[]);
    assert!(has_kind(&errs, "condition_field_missing"), "{errs:?}");
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "condition_field_missing")
        .expect("condition error");
    assert_eq!(error.path, "fields.power.applies.field");
    assert!(error.line.is_some() && error.column.is_some());

    let not_enum_or_int = r#"
table = "items"

[[fields]]
name = "kind"
type = "string"
max_length = 10

[[fields]]
name = "power"
type = "int"
min = 0
max = 10
applies = { field = "kind", values = ["Teleport"] }
"#;
    let errs = errors(not_enum_or_int, &[]);
    assert!(
        has_kind(&errs, "condition_field_not_enum_or_int"),
        "{errs:?}"
    );

    let unknown_label = r#"
table = "items"

[enums.Kind]
Alpha = 0

[[fields]]
name = "kind"
type = "enum"
enum = "Kind"

[[fields]]
name = "power"
type = "int"
min = 0
max = 10
applies = { field = "kind", values = ["Missing"] }
"#;
    let errs = errors(unknown_label, &[]);
    assert!(has_kind(&errs, "condition_value_invalid"), "{errs:?}");
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "condition_value_invalid")
        .expect("invalid condition value");
    assert_eq!(error.path, "fields.power.applies.values[0]");

    let empty = r#"
table = "items"

[[fields]]
name = "kind"
type = "int"
min = 0
max = 10

[[fields]]
name = "power"
type = "int"
min = 0
max = 10
applies = { field = "kind", values = [] }
"#;
    assert!(
        has_kind(&errors(empty, &[]), "condition_empty"),
        "empty condition values are rejected"
    );

    let int_label = r#"
table = "items"

[[fields]]
name = "kind"
type = "int"
min = 0
max = 10

[[fields]]
name = "power"
type = "int"
min = 0
max = 10
applies = { field = "kind", values = ["One"] }
"#;
    assert!(
        has_kind(&errors(int_label, &[]), "condition_value_invalid"),
        "int conditions need integer values"
    );

    let bad_case_ref = r#"
table = "items"

[enums.Kind]
Alpha = 0

[[fields]]
name = "kind"
type = "enum"
enum = "Kind"

[[fields]]
name = "power"
type = "int"
min = 0
max = 10
[[fields.cases]]
when = { field = "kind", values = ["Alpha"] }
ref = "missing"
"#;
    let errs = errors(bad_case_ref, &["items", "maps"]);
    assert!(has_kind(&errs, "unknown_table"), "{errs:?}");
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "unknown_table")
        .expect("unknown table");
    assert_eq!(error.path, "fields.power.cases[0].ref");

    let bad_group = r#"
table = "items"

[[fields]]
name = "power"
type = "int"
min = 0
max = 10

[groups.Power]
applies = { field = "missing", values = ["Alpha"] }
"#;
    let errs = errors(bad_group, &[]);
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "condition_field_missing")
        .expect("group condition error");
    assert_eq!(error.path, "groups.Power.applies.field");
}

#[test]
fn attached_schema_conditions_resolve_fields_of_the_owning_schema() {
    let owner_source = r#"
table = "npcs"

[enums.NpcType]
Passive = 1
Friendly = 0

[[fields]]
name = "type"
type = "enum"
enum = "NpcType"
default = "Friendly"
"#;
    let owner = parse(owner_source, &["npcs", "drops"]).expect("owner schema");
    let attached_source = r#"
table = "drops"
attach_to = "npcs"
owner_field = "npc_id"

[[fields]]
name = "npc_id"
type = "int"
min = 0
max = 100

[[fields]]
name = "drops"
type = "int"
min = 0
max = 100
applies = { field = "type", values = ["Passive"] }
"#;
    let schema =
        Schema::parse_with_owner("drops.toml", attached_source, &["npcs", "drops"], &owner)
            .expect("attached schema sees owner condition field");
    let drops = schema.field("drops").expect("drops field");
    let passive = crate::record::Record::from_iter([(
        "type".to_owned(),
        crate::record::Value::Enum("Passive".to_owned()),
    )]);
    let friendly = crate::record::Record::from_iter([(
        "type".to_owned(),
        crate::record::Value::Enum("Friendly".to_owned()),
    )]);
    assert!(drops.applies_to(&passive));
    assert!(!drops.applies_to(&friendly));

    let invalid = attached_source.replace("\"Passive\"", "\"Missing\"");
    let errors = Schema::parse_with_owner("drops.toml", &invalid, &["npcs", "drops"], &owner)
        .expect_err("unknown owner enum label is rejected");
    assert!(
        errors
            .iter()
            .any(|error| error.kind.name() == "condition_value_invalid"),
        "{errors:?}"
    );
}

#[test]
fn preset_item_type_rules_match_the_sources() {
    let items = super::presets::load_table("0.3.x", "items").expect("items");
    let record = |ty: &str| {
        crate::record::Record::from_iter([(
            "type".to_owned(),
            crate::record::Value::Enum(ty.to_owned()),
        )])
    };
    let teleport = record("Teleport");
    let armor = record("Armor");
    let weapon = record("Weapon");
    let heal = record("Heal");
    let general = record("General");
    let title = record("Reserved28");

    let spec1 = items.field("spec1").expect("spec1");
    assert!(spec1.applies_to(&teleport));
    assert!(!spec1.applies_to(&title));
    let spec1_presentation = spec1.presentation_for(&teleport);
    assert_eq!(spec1_presentation.label.as_deref(), Some("Map"));
    assert_eq!(
        spec1_presentation.reference,
        Some(FieldRef::Table("maps".to_owned()))
    );
    assert_eq!(
        spec1.presentation_for(&weapon).label.as_deref(),
        Some("Doll graphic")
    );
    assert_eq!(
        spec1
            .presentation_for(&record("Reserved5"))
            .label
            .as_deref(),
        Some("Skin")
    );
    assert_eq!(
        spec1.presentation_for(&record("Reserved7")).reference,
        Some(FieldRef::Table("spells".to_owned()))
    );

    let spec2 = items.field("spec2").expect("spec2");
    assert!(spec2.applies_to(&teleport));
    assert!(spec2.applies_to(&armor));
    assert!(!spec2.applies_to(&weapon));
    assert_eq!(
        spec2.presentation_for(&teleport).label.as_deref(),
        Some("X")
    );
    let armor_gender = spec2.presentation_for(&armor);
    assert_eq!(armor_gender.label.as_deref(), Some("Gender"));
    assert_eq!(armor_gender.widget.as_deref(), Some("choice"));
    assert_eq!(armor_gender.labels, vec!["Female", "Male"]);

    let spec3 = items.field("spec3").expect("spec3");
    assert!(spec3.applies_to(&teleport));
    assert!(!spec3.applies_to(&armor));
    assert_eq!(
        spec3.presentation_for(&teleport).label.as_deref(),
        Some("Y")
    );

    assert!(items.field("subtype").expect("subtype").applies_to(&weapon));
    assert!(
        items
            .field("subtype")
            .expect("subtype")
            .applies_to(&record("Shield"))
    );
    assert!(!items.field("subtype").expect("subtype").applies_to(&armor));
    for field_name in ["weight", "size", "special", "name", "type"] {
        assert!(
            items
                .field(field_name)
                .expect("common field")
                .applies_to(&general)
        );
    }
    assert!(items.field("hp").expect("hp").applies_to(&heal));
    assert!(items.field("hp").expect("hp").applies_to(&weapon));
    assert!(!items.field("hp").expect("hp").applies_to(&general));
    assert!(!items.field("min_damage").expect("damage").applies_to(&heal));
    assert!(
        items
            .field("min_damage")
            .expect("damage")
            .applies_to(&weapon)
    );
    assert!(
        items
            .field("level_requirement")
            .expect("level")
            .applies_to(&teleport)
    );
    assert!(
        items
            .field("class_requirement")
            .expect("class")
            .applies_to(&weapon)
    );
    assert!(
        !items
            .field("class_requirement")
            .expect("class")
            .applies_to(&teleport)
    );
    assert!(items.field("element").expect("element").applies_to(&weapon));
    assert!(!items.field("element").expect("element").applies_to(&heal));
    assert_eq!(
        items
            .field("hp")
            .expect("hp")
            .presentation_for(&heal)
            .help
            .as_deref()
            .map(|help| help.contains("when this item is used")),
        Some(true)
    );
}

#[test]
fn preset_npc_type_rules_match_the_sources() {
    let npcs = super::presets::load_table("0.3.x", "npcs").expect("npcs");
    let record = |ty: &str| {
        crate::record::Record::from_iter([(
            "type".to_owned(),
            crate::record::Value::Enum(ty.to_owned()),
        )])
    };
    let behavior = npcs.field("behavior_id").expect("behavior id");
    for (ty, label, table) in [
        ("Shop", "Shop", "shops"),
        ("Inn", "Inn", "inns"),
        ("Trainer", "Skill master", "skill_masters"),
        ("Quest", "Quest", "quests"),
    ] {
        let rec = record(ty);
        assert!(behavior.applies_to(&rec), "{ty}");
        let presentation = behavior.presentation_for(&rec);
        assert_eq!(presentation.label.as_deref(), Some(label), "{ty}");
        assert_eq!(
            presentation.reference,
            Some(FieldRef::Table(table.to_owned())),
            "{ty}"
        );
    }
    for ty in ["Passive", "Aggressive"] {
        let rec = record(ty);
        assert!(behavior.applies_to(&rec), "{ty}");
        let presentation = behavior.presentation_for(&rec);
        assert_eq!(
            presentation.label.as_deref(),
            Some("Kill-steal protection"),
            "{ty}"
        );
        assert_eq!(presentation.widget.as_deref(), Some("choice"));
        assert_eq!(
            presentation.labels,
            vec!["Protected".to_owned(), "Unprotected".to_owned()]
        );
        assert!(
            presentation
                .help
                .as_deref()
                .is_some_and(|help| help.contains("only the first attacker")),
        );
    }
    for ty in ["Friendly", "Reserved3", "Bank", "Barber", "Reserved8"] {
        assert!(
            !behavior.applies_to(&record(ty)),
            "behavior id does not apply to {ty}"
        );
    }
    let combat_fields = [
        "hp",
        "tp",
        "min_damage",
        "max_damage",
        "accuracy",
        "evade",
        "armor",
        "return_damage",
        "element",
        "element_damage",
        "element_weakness",
        "element_weakness_damage",
        "level",
        "experience",
    ];
    assert!(
        npcs.enum_has_flag("NpcType", "Reserved3", "combat"),
        "the default combat flag includes types 1-5"
    );
    assert!(!npcs.enum_has_flag("NpcType", "Friendly", "combat"));
    for field_name in combat_fields {
        let field = npcs.field(field_name).expect(field_name);
        for ty in [
            "Passive",
            "Aggressive",
            "Reserved3",
            "Reserved4",
            "Reserved5",
        ] {
            assert!(
                field.applies_to(&record(ty)),
                "{field_name} applies to {ty}"
            );
        }
        for ty in ["Friendly", "Shop", "Inn", "Trainer", "Quest"] {
            assert!(
                !field.applies_to(&record(ty)),
                "{field_name} does not apply to {ty}"
            );
        }
    }
    assert!(
        !npcs
            .group("Stats")
            .expect("Stats group")
            .applies_to(&record("Shop"))
    );
    assert!(
        npcs.group("Stats")
            .expect("Stats group")
            .applies_to(&record("Passive"))
    );
    assert!(
        !npcs
            .group("Combat")
            .expect("Combat group")
            .applies_to(&record("Friendly"))
    );
    assert!(
        npcs.group("Combat")
            .expect("Combat group")
            .applies_to(&record("Reserved4"))
    );

    let drops = super::presets::load_table("0.3.x", "drops").expect("drops");
    let drop_field = drops.field("drops").expect("drops field");
    assert!(drop_field.applies_to(&record("Passive")));
    assert!(drop_field.applies_to(&record("Aggressive")));
    assert!(drop_field.applies_to(&record("Reserved3")));
    assert!(drop_field.applies_to(&record("Reserved5")));
    assert!(!drop_field.applies_to(&record("Shop")));
    assert!(
        !drops
            .group("Drops")
            .expect("Drops group")
            .applies_to(&record("Friendly"))
    );
    assert!(
        drops
            .group("Drops")
            .expect("Drops group")
            .applies_to(&record("Aggressive"))
    );
    let talk = super::presets::load_table("0.3.x", "talk").expect("talk");
    for ty in ["Friendly", "Passive", "Shop", "Quest"] {
        for field in &talk.fields {
            assert!(
                field.hints.applies.is_none() && field.applies_to(&record(ty)),
                "talk field {} applies to all NPC types",
                field.name
            );
        }
    }
}

#[test]
fn preset_help_has_no_source_citations_or_format_jargon() {
    let forbidden = regex_like_contains;
    fn collect_help<'a>(fields: &'a [Field], help: &mut Vec<&'a str>) {
        for field in fields {
            if let Some(text) = &field.hints.help {
                help.push(text);
            }
            for case in &field.hints.cases {
                if let Some(text) = &case.help {
                    help.push(text);
                }
            }
            match &field.ty {
                FieldType::Struct(nested) => collect_help(nested, help),
                FieldType::List { item, .. } => {
                    if let FieldType::Struct(nested) = item.as_ref() {
                        collect_help(nested, help);
                    }
                }
                _ => {}
            }
        }
    }
    // Help may name the game's servers and client (Original server, EOSERV,
    // REOSERV, game client) to explain differences; file names, formats and
    // source-layout jargon stay out of user-facing text.
    let bad_tokens = [
        ".cpp",
        ".h",
        ".rs",
        ".md",
        ".toml",
        "gfx0",
        "0.3.29",
        "0.0.28",
        "Deep",
        "vanilla",
        "layout",
        "encoding",
        "spec_value",
        "GetSpec",
        "record",
        "field",
    ];
    for preset in super::presets::preset_names() {
        for schema in super::presets::load(preset) {
            let mut helps = Vec::new();
            collect_help(&schema.fields, &mut helps);
            for map in schema.map.iter().flat_map(|map| &map.entity_layers) {
                collect_help(&map.fields, &mut helps);
            }
            for group in schema.groups.values() {
                if let Some(text) = &group.help {
                    helps.push(text.as_str());
                }
            }
            for help in helps {
                let lower = help.to_ascii_lowercase();
                for token in bad_tokens {
                    assert!(
                        !lower.contains(&token.to_ascii_lowercase()),
                        "{preset} {} help contains `{token}`: {help}",
                        schema.table
                    );
                }
                assert!(
                    !forbidden(help),
                    "{preset} {} help looks like a source citation: {help}",
                    schema.table
                );
            }
        }
    }

    fn regex_like_contains(text: &str) -> bool {
        let bytes = text.as_bytes();
        bytes
            .windows(2)
            .any(|pair| pair[0] == b':' && pair[1].is_ascii_digit())
    }
}

struct ExpectedBound {
    kind: &'static str,
    path: String,
    int: Option<(i64, i64)>,
    string_max: Option<u32>,
}

fn collect_expected_bounds(fields: &[Field], prefix: &str, out: &mut Vec<ExpectedBound>) {
    for field in fields {
        let path = if prefix.is_empty() {
            field.name.clone()
        } else {
            format!("{prefix}.{}", field.name)
        };
        collect_expected_type(&field.ty, &path, out);
    }
}

fn collect_expected_type(ty: &FieldType, path: &str, out: &mut Vec<ExpectedBound>) {
    match ty {
        FieldType::Int { min, max } => out.push(ExpectedBound {
            kind: "int",
            path: path.to_owned(),
            int: Some((*min, *max)),
            string_max: None,
        }),
        FieldType::String { max_length } => out.push(ExpectedBound {
            kind: "string",
            path: path.to_owned(),
            int: None,
            string_max: Some(*max_length),
        }),
        FieldType::Struct(fields) => collect_expected_bounds(fields, path, out),
        FieldType::List { item, .. } => {
            let element_path = format!("{path}[]");
            match item.as_ref() {
                FieldType::Struct(fields) => {
                    collect_expected_bounds(fields, &element_path, out);
                }
                other => collect_expected_type(other, &element_path, out),
            }
        }
        FieldType::Bool | FieldType::Enum { .. } => {}
    }
}

#[derive(Default)]
struct ObservedCap {
    int_min: Option<i64>,
    int_max: Option<i64>,
    string_max: Option<i64>,
}

fn collect_lengths(items: &[LayoutItem]) -> std::collections::HashMap<String, ScalarEncoding> {
    items
        .iter()
        .filter_map(|item| match &item.encoding {
            Encoding::Length { name, encoding } => Some((name.clone(), *encoding)),
            _ => None,
        })
        .collect()
}

fn scalar_capacity(encoding: &Encoding) -> Option<(i64, i64)> {
    match encoding {
        Encoding::Char | Encoding::Short | Encoding::Three | Encoding::Int | Encoding::Byte => {
            let encoding = match encoding {
                Encoding::Char => ScalarEncoding::Char,
                Encoding::Short => ScalarEncoding::Short,
                Encoding::Three => ScalarEncoding::Three,
                Encoding::Int => ScalarEncoding::Int,
                Encoding::Byte => ScalarEncoding::Byte,
                _ => unreachable!(),
            };
            Some((0, encoding.max_value()))
        }
        Encoding::Scaled {
            encoding,
            numerator,
            denominator,
        } => {
            let max = (i128::from(encoding.max_value()) * i128::from(*denominator)
                / i128::from(*numerator)) as i64;
            Some((0, max))
        }
        _ => None,
    }
}

fn string_capacity(
    encoding: &Encoding,
    lengths: &std::collections::HashMap<String, ScalarEncoding>,
) -> Option<i64> {
    match encoding {
        Encoding::String {
            length: StringLength::Prefix(prefix),
        } => Some(prefix.max_length()),
        Encoding::String {
            length: StringLength::Length(name),
        } => lengths.get(name).map(|encoding| encoding.max_value()),
        Encoding::FixedString { length, .. } => Some(i64::from(*length)),
        Encoding::Named { encoding, .. } => string_capacity(encoding, lengths),
        Encoding::Text { length, .. } => match length {
            crate::schema::TextLength::Fixed { length, .. } => Some(i64::from(*length)),
            crate::schema::TextLength::Prefix { prefix, offset } => {
                Some((prefix.max_length() - i64::from(*offset)).max(0))
            }
        },
        _ => None,
    }
}

fn observe_layout_items(
    items: &[LayoutItem],
    fields: &[Field],
    prefix: &str,
    caps: &mut std::collections::BTreeMap<String, ObservedCap>,
) {
    let lengths = collect_lengths(items);
    for item in items {
        let Some(field_name) = item.field.as_deref() else {
            continue;
        };
        let Some(field) = fields.iter().find(|field| field.name == field_name) else {
            continue;
        };
        let path = if prefix.is_empty() {
            field_name.to_owned()
        } else {
            format!("{prefix}.{field_name}")
        };
        observe_field_type(&field.ty, &item.encoding, &path, &lengths, caps);
    }
}

fn observe_field_type(
    ty: &FieldType,
    encoding: &Encoding,
    path: &str,
    lengths: &std::collections::HashMap<String, ScalarEncoding>,
    caps: &mut std::collections::BTreeMap<String, ObservedCap>,
) {
    match ty {
        FieldType::Int { .. } => {
            if let Some((min, max)) = scalar_capacity(encoding) {
                let cap = caps.entry(path.to_owned()).or_default();
                cap.int_min = Some(cap.int_min.map_or(min, |current| current.max(min)));
                cap.int_max = Some(cap.int_max.map_or(max, |current| current.min(max)));
            }
        }
        FieldType::String { .. } => {
            if let Some(max) = string_capacity(encoding, lengths) {
                let cap = caps.entry(path.to_owned()).or_default();
                cap.string_max = Some(cap.string_max.map_or(max, |current| current.min(max)));
            }
        }
        FieldType::Struct(fields) => {
            if let Encoding::Struct { items } = encoding {
                observe_layout_items(items, fields, path, caps);
            }
        }
        FieldType::List { item, .. } => {
            if let Encoding::Array { items, .. } = encoding {
                let element_prefix = format!("{path}[]");
                match item.as_ref() {
                    FieldType::Struct(fields) => {
                        if items.len() == 1 && items[0].field.is_none() {
                            if let Encoding::Struct { items: nested } = &items[0].encoding {
                                observe_layout_items(nested, fields, &element_prefix, caps);
                            }
                        } else {
                            observe_layout_items(items, fields, &element_prefix, caps);
                        }
                    }
                    other => {
                        if let Some(child) = items.first() {
                            let nested_lengths = collect_lengths(items);
                            observe_field_type(
                                other,
                                &child.encoding,
                                &element_prefix,
                                &nested_lengths,
                                caps,
                            );
                        }
                    }
                }
            }
        }
        FieldType::Bool | FieldType::Enum { .. } => {}
    }
}

/// The fields whose preset bounds are narrower than their layout encoding
/// because the game defines a smaller range (both presets use the same table).
/// `(table, field path, min, max)`; every other integer field uses the full
/// encoding capacity.
pub(super) const NARROWER_GAME_RANGES: &[(&str, &str, i64, i64)] = &[
    ("classes", "stat_group", 0, 4),
    ("drops", "drops[].rate", 0, 64000),
    ("inns", "alternate_spawn_x", 0, 249),
    ("inns", "alternate_spawn_y", 0, 249),
    ("inns", "sleep_x", 0, 249),
    ("inns", "sleep_y", 0, 249),
    ("inns", "spawn_x", 0, 249),
    ("inns", "spawn_y", 0, 249),
    ("items", "element_damage", 0, 100),
    ("items", "level_requirement", 0, 253),
    ("npcs", "element_weakness_damage", 0, 100),
    ("shops", "trades[].max_amount", 0, 100),
    ("spells", "element_power", 0, 100),
    ("spells", "max_skill_level", 0, 253),
    ("talk", "rate", 0, 100),
];

#[test]
fn preset_numeric_bounds_and_string_lengths_equal_their_encoding_capacities() {
    for preset in super::presets::preset_names() {
        for schema in super::presets::load(preset) {
            let mut caps = std::collections::BTreeMap::new();
            let document_fields = schema.document_fields();
            for layout in schema.layouts.values() {
                if layout.kind == crate::schema::LayoutKind::Single {
                    observe_layout_items(&layout.header.fields, &schema.fields, "", &mut caps);
                    observe_layout_items(&layout.items, &document_fields, "", &mut caps);
                } else {
                    observe_layout_items(&layout.items, &schema.fields, "", &mut caps);
                }
            }
            let mut expected = Vec::new();
            collect_expected_bounds(&document_fields, "", &mut expected);
            let mut seen_narrower = std::collections::BTreeSet::new();
            for bound in expected {
                let cap = caps.get(&bound.path).unwrap_or_else(|| {
                    panic!(
                        "{preset} {} field `{}` is not present in any layout",
                        schema.table, bound.path
                    )
                });
                match bound.kind {
                    "int" => {
                        let (min, max) = bound.int.expect("int bounds");
                        let cap_min = cap.int_min.expect("int capacity min");
                        let cap_max = cap.int_max.expect("int capacity max");
                        assert!(
                            min >= cap_min && max <= cap_max,
                            "{preset} {}.{} bounds {min}..={max} exceed encoding capacity \
                             {cap_min}..={cap_max}",
                            schema.table,
                            bound.path
                        );
                        let narrower = NARROWER_GAME_RANGES.iter().find(|(table, path, _, _)| {
                            *table == schema.table && *path == bound.path
                        });
                        if let Some((_, _, expected_min, expected_max)) = narrower {
                            assert_eq!(
                                (min, max),
                                (*expected_min, *expected_max),
                                "{preset} {}.{} game range",
                                schema.table,
                                bound.path
                            );
                            assert!(
                                min > cap_min || max < cap_max,
                                "{preset} {}.{} should be narrower than its encoding capacity",
                                schema.table,
                                bound.path
                            );
                            seen_narrower.insert((schema.table.clone(), bound.path.clone()));
                        } else {
                            assert_eq!(
                                min, cap_min,
                                "{preset} {}.{} min should match encoding capacity",
                                schema.table, bound.path
                            );
                            assert_eq!(
                                max, cap_max,
                                "{preset} {}.{} max should match smallest encoding capacity",
                                schema.table, bound.path
                            );
                        }
                    }
                    "string" => {
                        assert_eq!(
                            cap.string_max,
                            bound.string_max.map(i64::from),
                            "{preset} {}.{} max_length should match smallest encoding capacity",
                            schema.table,
                            bound.path
                        );
                    }
                    other => panic!("unexpected bound kind {other}"),
                }
            }
            for (table, path, _, _) in NARROWER_GAME_RANGES {
                if *table == schema.table {
                    assert!(
                        seen_narrower.contains(&((*table).to_owned(), (*path).to_owned())),
                        "{preset} {table}.{path} should be listed as a narrower game range"
                    );
                }
            }
        }
    }
}

#[test]
fn enum_flags_parse_and_conditions_test_them_in_applies_cases_and_groups() {
    let source = r#"
table = "npcs"

[enums.NpcType]
Friendly = 0
Passive = 1
Aggressive = 2
Reserved3 = 3
Reserved4 = 4
Reserved5 = 5
Shop = 6

[enum_flags.NpcType]
combat = ["Passive", "Aggressive", "Reserved3"]

[[fields]]
name = "type"
type = "enum"
enum = "NpcType"
default = "Friendly"

[[fields]]
name = "hp"
type = "int"
min = 0
max = 100
default = 0
applies = { field = "type", flag = "combat" }

[[fields]]
name = "behavior_id"
type = "int"
min = 0
max = 100
default = 0
applies = { field = "type", flag = "combat" }
[[fields.cases]]
when = { field = "type", flag = "combat" }
label = "Kill-steal protection"
widget = "choice"
labels = ["Protected", "Unprotected"]

[groups.Combat]
help = "Fightable types."
applies = { field = "type", flag = "combat" }
"#;
    let schema = parse(source, &["npcs"]).expect("flag schema");
    let definition = schema.enum_def("NpcType").expect("NpcType");
    assert_eq!(
        definition.flag("combat").expect("combat flag"),
        ["Passive", "Aggressive", "Reserved3"]
    );
    assert!(schema.enum_has_flag("NpcType", "Reserved3", "combat"));
    assert!(!schema.enum_has_flag("NpcType", "Friendly", "combat"));
    assert!(!schema.enum_has_flag("NpcType", "Reserved4", "combat"));
    assert!(!schema.enum_has_flag("Missing", "Passive", "combat"));

    let record = |ty: &str| {
        crate::record::Record::from_iter([(
            "type".to_owned(),
            crate::record::Value::Enum(ty.to_owned()),
        )])
    };
    let hp = schema.field("hp").expect("hp");
    let applies = hp.hints.applies.as_ref().expect("flag applies");
    assert_eq!(applies.field, "type");
    assert_eq!(applies.flag.as_deref(), Some("combat"));
    assert_eq!(
        applies.values,
        vec![
            ConditionValue::Label("Passive".to_owned()),
            ConditionValue::Label("Aggressive".to_owned()),
            ConditionValue::Label("Reserved3".to_owned()),
        ]
    );
    assert!(hp.applies_to(&record("Reserved3")));
    assert!(!hp.applies_to(&record("Friendly")));
    assert!(!hp.applies_to(&record("Reserved4")));
    assert!(schema.field_has_flag(
        schema.field("type").expect("type"),
        &record("Passive"),
        "combat"
    ));

    let behavior = schema.field("behavior_id").expect("behavior");
    assert_eq!(
        behavior
            .presentation_for(&record("Aggressive"))
            .label
            .as_deref(),
        Some("Kill-steal protection")
    );
    assert_eq!(
        behavior.presentation_for(&record("Shop")).label,
        behavior.hints.label
    );
    let group = schema.group("Combat").expect("Combat");
    assert!(group.applies_to(&record("Passive")));
    assert!(!group.applies_to(&record("Shop")));

    let canonical = schema.to_toml();
    assert!(canonical.contains("[enum_flags.NpcType]"), "{canonical}");
    assert!(
        canonical.contains("combat = [\"Passive\", \"Aggressive\", \"Reserved3\"]"),
        "{canonical}"
    );
    assert!(
        canonical.contains("applies = { field = \"type\", flag = \"combat\" }"),
        "{canonical}"
    );
    assert!(
        canonical.contains("when = { field = \"type\", flag = \"combat\" }"),
        "{canonical}"
    );
}

#[test]
fn attached_schema_flag_conditions_resolve_against_the_owner_enum_flags() {
    let owner_source = r#"
table = "npcs"

[enums.NpcType]
Friendly = 0
Passive = 1
Reserved3 = 3
Shop = 6

[enum_flags.NpcType]
combat = ["Passive", "Reserved3"]

[[fields]]
name = "type"
type = "enum"
enum = "NpcType"
default = "Friendly"
"#;
    let owner = parse(owner_source, &["npcs", "drops"]).expect("owner");
    let attached_source = r#"
table = "drops"
attach_to = "npcs"
owner_field = "npc_id"

[[fields]]
name = "npc_id"
type = "int"
min = 0
max = 100

[[fields]]
name = "drops"
type = "int"
min = 0
max = 100
applies = { field = "type", flag = "combat" }
"#;
    let drops = Schema::parse_with_owner("drops.toml", attached_source, &["npcs", "drops"], &owner)
        .expect("attached schema uses owner flags");
    let record = |ty: &str| {
        crate::record::Record::from_iter([(
            "type".to_owned(),
            crate::record::Value::Enum(ty.to_owned()),
        )])
    };
    let field = drops.field("drops").expect("drops");
    assert!(field.applies_to(&record("Reserved3")));
    assert!(!field.applies_to(&record("Friendly")));

    let bad = attached_source.replace("flag = \"combat\"", "flag = \"missing\"");
    let errors = Schema::parse_with_owner("drops.toml", &bad, &["npcs", "drops"], &owner)
        .expect_err("unknown owner flag is rejected");
    assert!(has_kind(&errors, "condition_flag_unknown"), "{errors:?}");
}

#[test]
fn enum_flag_and_flag_condition_validation_reports_spans_and_paths() {
    let unknown_enum = r#"
table = "npcs"

[enums.NpcType]
Passive = 1

[enum_flags.Missing]
combat = ["Passive"]
"#;
    let errs = errors(unknown_enum, &["npcs"]);
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "unknown_enum")
        .expect("unknown enum flag table error");
    assert_eq!(error.path, "enum_flags.Missing");
    assert!(error.line.is_some() && error.column.is_some(), "{error:?}");

    let unknown_label = r#"
table = "npcs"

[enums.NpcType]
Passive = 1
Aggressive = 2

[enum_flags.NpcType]
combat = ["Passive", "Missing"]
"#;
    let errs = errors(unknown_label, &["npcs"]);
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "enum_flag_unknown_value")
        .expect("unknown flag label error");
    assert_eq!(error.path, "enum_flags.NpcType.combat[1]");
    assert_eq!(error.line, Some(9));
    assert!(error.column.is_some(), "{error:?}");

    let unknown_condition_flag = r#"
table = "npcs"

[enums.NpcType]
Passive = 1

[[fields]]
name = "type"
type = "enum"
enum = "NpcType"
default = "Passive"

[[fields]]
name = "hp"
type = "int"
min = 0
max = 10
applies = { field = "type", flag = "missing" }
"#;
    let errs = errors(unknown_condition_flag, &["npcs"]);
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "condition_flag_unknown")
        .expect("unknown condition flag error");
    assert_eq!(error.path, "fields.hp.applies.flag");
    assert!(error.line.is_some(), "{error:?}");

    let flag_on_int = r#"
table = "npcs"

[[fields]]
name = "level"
type = "int"
min = 0
max = 10

[[fields]]
name = "hp"
type = "int"
min = 0
max = 10
applies = { field = "level", flag = "combat" }
"#;
    let errs = errors(flag_on_int, &["npcs"]);
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "condition_flag_not_enum")
        .expect("flag on int field error");
    assert_eq!(error.path, "fields.hp.applies.flag");

    let both = unknown_condition_flag.replace(
        "applies = { field = \"type\", flag = \"missing\" }",
        "applies = { field = \"type\", flag = \"missing\", values = [\"Passive\"] }",
    );
    let errs = errors(&both, &["npcs"]);
    assert!(has_kind(&errs, "condition_invalid"), "{errs:?}");

    let bad_case = unknown_condition_flag.replace(
        "applies = { field = \"type\", flag = \"missing\" }",
        "applies = { field = \"type\", flag = \"missing\" }\n[[fields.cases]]\nwhen = { field = \"type\", flag = \"missing\" }",
    );
    let errs = errors(&bad_case, &["npcs"]);
    assert!(
        errs.iter()
            .any(|error| error.kind.name() == "condition_flag_unknown"
                && error.path == "fields.hp.cases[0].when.flag"),
        "{errs:?}"
    );

    let bad_group = unknown_condition_flag.replace(
        "[[fields]]\nname = \"hp\"\ntype = \"int\"\nmin = 0\nmax = 10\napplies = { field = \"type\", flag = \"missing\" }",
        "[groups.Flagged]\napplies = { field = \"type\", flag = \"missing\" }",
    );
    let errs = errors(&bad_group, &["npcs"]);
    assert!(
        errs.iter()
            .any(|error| error.kind.name() == "condition_flag_unknown"
                && error.path == "groups.Flagged.applies.flag"),
        "{errs:?}"
    );
}

#[test]
fn schema_canonical_toml_round_trips_presets_and_docs_example() {
    fn clear_field_spans(fields: &mut [Field]) {
        for field in fields {
            field.span = None;
            for case in &mut field.hints.cases {
                case.span = None;
            }
            match &mut field.ty {
                FieldType::Struct(nested) => clear_field_spans(nested),
                FieldType::List { item, .. } => {
                    if let FieldType::Struct(nested) = item.as_mut() {
                        clear_field_spans(nested);
                    }
                }
                _ => {}
            }
        }
    }
    fn clear_layout_spans(items: &mut [LayoutItem]) {
        for item in items {
            item.span = None;
            match &mut item.encoding {
                Encoding::Array { items, .. } | Encoding::Struct { items } => {
                    clear_layout_spans(items);
                }
                _ => {}
            }
        }
    }
    fn normalized(mut schema: Schema) -> Schema {
        clear_field_spans(&mut schema.fields);
        for layout in schema.layouts.values_mut() {
            clear_layout_spans(&mut layout.header.fields);
            clear_layout_spans(&mut layout.items);
        }
        if let Some(map) = schema.map.as_mut() {
            for layer in &mut map.graphic_layers {
                layer.span = None;
            }
            for layer in &mut map.grid_layers {
                layer.span = None;
            }
            for layer in &mut map.entity_layers {
                layer.span = None;
                clear_field_spans(&mut layer.fields);
            }
        }
        schema
    }

    let known = &[
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "skill_masters",
        "drops",
        "inns",
        "talk",
        "maps",
        "quests",
    ];
    for preset in super::presets::preset_names() {
        let schemas = super::presets::load(preset);
        for schema in schemas {
            let canonical = schema.to_toml();
            let file = format!("schema/{}.toml", schema.table);
            let reparsed = match &schema.attach_to {
                Some(attachment) => {
                    let owner = super::presets::load(preset)
                        .into_iter()
                        .find(|candidate| candidate.table == attachment.table)
                        .expect("owner schema");
                    Schema::parse_with_owner(&file, &canonical, known, &owner)
                        .expect("canonical attached schema parses")
                }
                None => Schema::parse(&file, &canonical, known).expect("canonical schema parses"),
            };
            assert_eq!(
                reparsed.to_toml(),
                canonical,
                "{preset} {} canonical TOML is stable",
                schema.table
            );
            assert_eq!(
                normalized(reparsed),
                normalized(schema.clone()),
                "{preset} {} round-trips through canonical TOML",
                schema.table
            );
        }
    }
    let shops = Schema::parse("shops.toml", SHOPS_TOML, KNOWN_TABLES).expect("shops");
    let canonical = shops.to_toml();
    let reparsed = Schema::parse("shops.toml", &canonical, KNOWN_TABLES).expect("canonical shops");
    assert_eq!(reparsed.to_toml(), canonical);
    assert_eq!(normalized(reparsed), normalized(shops));
}

#[test]
fn case_roles_parse_validate_and_round_trip_coordinate_triples() {
    let source = r#"
table = "items"

[enums.Kind]
Teleport = 4
Armor = 12

[[fields]]
name = "kind"
type = "enum"
enum = "Kind"
default = "Teleport"

[[fields]]
name = "map_id"
type = "int"
min = 0
max = 64008
default = 0
[[fields.cases]]
when = { field = "kind", values = ["Teleport"] }
role = "coord_map"
ref = "maps"

[[fields]]
name = "x"
type = "int"
min = 0
max = 252
default = 0
[[fields.cases]]
when = { field = "kind", values = ["Teleport"] }
roles = ["coord_x", "ref"]

[[fields]]
name = "y"
type = "int"
min = 0
max = 252
default = 0
[[fields.cases]]
when = { field = "kind", values = ["Teleport"] }
role = "coord_y"

[layouts.vanilla]
"#;
    let known = &["items", "maps"];
    let schema = parse(source, known).expect("case roles schema validates");
    let teleport = crate::record::Record::from_iter([(
        "kind".to_owned(),
        crate::record::Value::Enum("Teleport".to_owned()),
    )]);
    let armor = crate::record::Record::from_iter([(
        "kind".to_owned(),
        crate::record::Value::Enum("Armor".to_owned()),
    )]);
    let map_field = schema.field("map_id").expect("map field");
    assert_eq!(
        map_field.presentation_for(&teleport).roles,
        vec![Role::CoordMap(None)]
    );
    assert_eq!(map_field.presentation_for(&armor).roles, Vec::<Role>::new());
    assert_eq!(
        schema
            .field("x")
            .expect("x field")
            .presentation_for(&teleport)
            .roles,
        vec![Role::CoordX(None), Role::Ref]
    );
    let triples = schema.coord_triples(&teleport);
    assert_eq!(triples.len(), 1);
    assert_eq!(triples[0].group, None);
    assert_eq!(triples[0].map.name, "map_id");
    assert_eq!(triples[0].x.name, "x");
    assert_eq!(triples[0].y.name, "y");
    assert!(schema.coord_triples(&armor).is_empty());

    let canonical = schema.to_toml();
    assert!(canonical.contains("role = \"coord_map\""), "{canonical}");
    assert!(
        canonical.contains("roles = [\"coord_x\", \"ref\"]"),
        "{canonical}"
    );
    let reparsed = parse(&canonical, known).expect("canonical case roles parse");
    assert_eq!(reparsed.to_toml(), canonical);
    assert_eq!(
        reparsed
            .field("x")
            .expect("x field")
            .presentation_for(&teleport)
            .roles,
        vec![Role::CoordX(None), Role::Ref]
    );

    let bad_single = source.replace("role = \"coord_map\"", "role = \"bogus\"");
    let errs = errors(&bad_single, known);
    assert!(has_kind(&errs, "unknown_role"), "{errs:?}");
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "unknown_role")
        .expect("unknown role error");
    assert_eq!(error.path, "fields.map_id.cases[0].role");

    let bad_list = source.replace("roles = [\"coord_x\", \"ref\"]", "roles = [\"bogus\"]");
    let errs = errors(&bad_list, known);
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "unknown_role")
        .expect("unknown role list error");
    assert_eq!(error.path, "fields.x.cases[0].roles[0]");
}

#[test]
fn preset_coordinate_triples_resolve_teleport_cases_and_inn_base_roles() {
    for preset in super::presets::preset_names() {
        let items = super::presets::load_table(preset, "items").expect("items");
        let record = |kind: &str| {
            crate::record::Record::from_iter([(
                "type".to_owned(),
                crate::record::Value::Enum(kind.to_owned()),
            )])
        };
        let teleport = record("Teleport");
        let triples = items.coord_triples(&teleport);
        assert_eq!(triples.len(), 1, "{preset} Teleport has one triple");
        assert_eq!(triples[0].map.name, "spec1");
        assert_eq!(triples[0].x.name, "spec2");
        assert_eq!(triples[0].y.name, "spec3");
        assert_eq!(triples[0].group, None);
        assert!(
            items
                .field("spec1")
                .expect("spec1")
                .presentation_for(&teleport)
                .reference
                .is_some(),
            "{preset} Teleport spec1 keeps its map reference"
        );
        assert!(
            items.coord_triples(&record("Weapon")).is_empty(),
            "{preset} Weapon spec1 is not a coordinate map"
        );
        assert!(
            items.coord_triples(&record("Armor")).is_empty(),
            "{preset} Armor spec2 is not a coordinate axis"
        );
        assert!(items.field("type").expect("type").hints.tooltip);
        assert!(items.field("graphic_id").expect("graphic").hints.tooltip);
        assert!(!items.field("name").expect("name").hints.tooltip);

        let inns = super::presets::load_table(preset, "inns").expect("inns");
        let empty = crate::record::Record::new();
        let triples = inns.coord_triples(&empty);
        let summary: Vec<(Option<&str>, &str, &str, &str)> = triples
            .iter()
            .map(|triple| {
                (
                    triple.group,
                    triple.map.name.as_str(),
                    triple.x.name.as_str(),
                    triple.y.name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (Some("spawn"), "spawn_map", "spawn_x", "spawn_y"),
                (Some("sleep"), "sleep_map", "sleep_x", "sleep_y"),
                (
                    Some("alternate_spawn"),
                    "alternate_spawn_map",
                    "alternate_spawn_x",
                    "alternate_spawn_y"
                ),
            ],
            "{preset} inns coordinate triples"
        );
    }
}

#[test]
fn case_bounds_are_presentation_and_validation_only() {
    use crate::record::{Record, Value};
    let source = r#"
table = "items"

[enums.Kind]
Teleport = 0
Armor = 1

[[fields]]
name = "type"
type = "enum"
enum = "Kind"
label = "Type"

[[fields]]
name = "value"
type = "int"
min = 0
max = 252
default = 0
label = "Value"
[[fields.cases]]
when = { field = "type", values = ["Teleport"] }
min = 0
max = 249
label = "X"
[[fields.cases]]
when = { field = "type", values = ["Armor"] }
max = 10
label = "Gender"

[[layouts.vanilla.items]]
field = "type"
encoding = "char"

[[layouts.vanilla.items]]
field = "value"
encoding = "char"
"#;
    let schema = parse(source, &["items"]).expect("case bounds parse");
    let mut teleport = Record::new();
    teleport.insert("type".to_owned(), Value::Enum("Teleport".to_owned()));
    teleport.insert("value".to_owned(), Value::Int(200));
    let field = schema.field("value").expect("value field");
    let presentation = field.presentation_for(&teleport);
    assert_eq!(presentation.int_bounds(), Some((0, 249)));
    assert_eq!(presentation.label.as_deref(), Some("X"));
    let mut armor = Record::new();
    armor.insert("type".to_owned(), Value::Enum("Armor".to_owned()));
    armor.insert("value".to_owned(), Value::Int(200));
    let presentation = field.presentation_for(&armor);
    assert_eq!(presentation.int_bounds(), Some((0, 10)));
    let plain = Record::new();
    assert_eq!(field.presentation_for(&plain).int_bounds(), Some((0, 252)));

    // Bounds outside the encoding capacity are schema errors with a path.
    let bad = source.replace("max = 249", "max = 253");
    let errors = errors(&bad, &["items"]);
    assert!(has_kind(&errors, "invalid_case_bounds"), "{errors:?}");
    assert!(errors.iter().any(|error| error.path.contains("cases[0]")));

    // Case bounds round-trip through canonical TOML.
    let round_trip = schema.to_toml();
    assert!(round_trip.contains("min = 0\nmax = 249"), "{round_trip}");
    let again = parse(&round_trip, &["items"]).expect("round trip");
    assert_eq!(again.to_toml(), schema.to_toml());
}

#[test]
fn enum_attrs_parse_round_trip_and_warn_on_unknown_names() {
    let source = r#"
table = "items"

[enums.ItemType]
Weapon = 10
Armor = 12

[enum_attrs.ItemType.Armor]
equip_slot = "armor"
paperdoll = "armor"
doll_field = "spec1"
gender_field = "spec2"
previews = ["inventory", "ground", "equipment"]
mystery = "kept"

[[fields]]
name = "type"
type = "enum"
enum = "ItemType"
default = "Armor"
"#;
    let schema = parse(source, &["items"]).expect("enum attrs parse");
    assert_eq!(
        schema.enum_attr("ItemType", "Armor", "equip_slot"),
        Some(&EnumAttrValue::String("armor".to_owned()))
    );
    assert_eq!(
        schema.enum_attr_str("ItemType", "Armor", "paperdoll"),
        Some("armor")
    );
    assert_eq!(
        schema.enum_attr_str("ItemType", "Armor", "doll_field"),
        Some("spec1")
    );
    assert_eq!(
        schema.enum_attr_str("ItemType", "Armor", "gender_field"),
        Some("spec2")
    );
    assert_eq!(
        schema.enum_attr_list("ItemType", "Armor", "previews"),
        Some(
            [
                "inventory".to_owned(),
                "ground".to_owned(),
                "equipment".to_owned()
            ]
            .as_slice()
        )
    );
    assert_eq!(
        schema.enum_attr("ItemType", "Armor", "mystery"),
        Some(&EnumAttrValue::String("kept".to_owned()))
    );
    assert_eq!(schema.enum_attr("ItemType", "Weapon", "equip_slot"), None);
    assert_eq!(schema.enum_attr("Missing", "Armor", "equip_slot"), None);
    assert_eq!(schema.warnings.len(), 1, "{:?}", schema.warnings);
    let warning = &schema.warnings[0];
    assert!(matches!(
        warning.kind,
        SchemaWarningKind::UnknownEnumAttr { .. }
    ));
    assert_eq!(warning.path, "enum_attrs.ItemType.Armor.mystery");
    assert!(warning.line.is_some() && warning.column.is_some());

    let canonical = schema.to_toml();
    assert!(
        canonical.contains("[enum_attrs.ItemType.Armor]"),
        "{canonical}"
    );
    assert!(canonical.contains("equip_slot = \"armor\""), "{canonical}");
    assert!(
        canonical.contains("previews = [\"inventory\", \"ground\", \"equipment\"]"),
        "{canonical}"
    );
    assert!(canonical.contains("mystery = \"kept\""), "{canonical}");
    let reparsed = parse(&canonical, &["items"]).expect("canonical attrs parse");
    assert_eq!(reparsed.to_toml(), canonical);
    assert_eq!(reparsed.enums, schema.enums);
    assert_eq!(reparsed.warnings.len(), 1);
}

#[test]
fn enum_attr_validation_reports_spans_unknown_enum_label_and_types() {
    let base = r#"
table = "items"

[enums.ItemType]
Armor = 12

[[fields]]
name = "type"
type = "enum"
enum = "ItemType"
default = "Armor"
"#;

    let unknown_enum = format!("{base}\n[enum_attrs.Missing.Armor]\nequip_slot = \"armor\"\n");
    let errs = errors(&unknown_enum, &["items"]);
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "unknown_enum")
        .expect("unknown enum attr table");
    assert_eq!(error.path, "enum_attrs.Missing");
    assert!(error.line.is_some() && error.column.is_some(), "{error:?}");

    let unknown_label = format!("{base}\n[enum_attrs.ItemType.Plate]\nequip_slot = \"armor\"\n");
    let errs = errors(&unknown_label, &["items"]);
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "enum_attr_unknown_value")
        .expect("unknown enum attr label");
    assert_eq!(error.path, "enum_attrs.ItemType.Plate");
    assert!(error.line.is_some() && error.column.is_some(), "{error:?}");

    let wrong_type = format!("{base}\n[enum_attrs.ItemType.Armor]\nequip_slot = 12\n");
    let errs = errors(&wrong_type, &["items"]);
    let error = errs
        .iter()
        .find(|error| error.kind.name() == "enum_attr_invalid_value")
        .expect("wrong enum attr type");
    assert_eq!(error.path, "enum_attrs.ItemType.Armor.equip_slot");
    assert!(error.line.is_some() && error.column.is_some(), "{error:?}");

    let wrong_previews = format!("{base}\n[enum_attrs.ItemType.Armor]\npreviews = \"inventory\"\n");
    let errs = errors(&wrong_previews, &["items"]);
    assert!(
        errs.iter()
            .any(|error| error.kind.name() == "enum_attr_invalid_value"
                && error.path == "enum_attrs.ItemType.Armor.previews"),
        "{errs:?}"
    );

    let unknown_slot = format!("{base}\n[enum_attrs.ItemType.Armor]\nequip_slot = \"cape\"\n");
    let errs = errors(&unknown_slot, &["items"]);
    assert!(
        errs.iter()
            .any(|error| error.kind.name() == "enum_attr_invalid_value"),
        "{errs:?}"
    );
}

#[test]
fn preset_item_attrs_and_equippable_flag_cover_the_wearables() {
    for preset in super::presets::preset_names() {
        let items = super::presets::load_table(preset, "items").expect("items");
        for label in [
            "Weapon",
            "Shield",
            "Armor",
            "Hat",
            "Boots",
            "Gloves",
            "Accessory",
            "Belt",
            "Necklace",
            "Ring",
            "Armlet",
            "Bracer",
        ] {
            assert!(
                items.enum_has_flag("ItemType", label, "equippable"),
                "{preset} {label} is equippable"
            );
            assert!(
                items
                    .enum_attr_str("ItemType", label, "equip_slot")
                    .is_some(),
                "{preset} {label} has equip_slot"
            );
        }
        for (label, slot, paperdoll) in [
            ("Weapon", "weapon", "weapon"),
            ("Shield", "shield", "shield"),
            ("Armor", "armor", "armor"),
            ("Hat", "hat", "hat"),
            ("Boots", "boots", "boots"),
        ] {
            assert_eq!(
                items.enum_attr_str("ItemType", label, "equip_slot"),
                Some(slot),
                "{preset} {label}"
            );
            assert_eq!(
                items.enum_attr_str("ItemType", label, "paperdoll"),
                Some(paperdoll),
                "{preset} {label}"
            );
            assert_eq!(
                items.enum_attr_str("ItemType", label, "doll_field"),
                Some("spec1"),
                "{preset} {label}"
            );
            assert_eq!(
                items.enum_attr_list("ItemType", label, "previews"),
                Some(
                    [
                        "inventory".to_owned(),
                        "ground".to_owned(),
                        "equipment".to_owned()
                    ]
                    .as_slice()
                ),
                "{preset} {label}"
            );
        }
        assert_eq!(
            items.enum_attr_str("ItemType", "Armor", "gender_field"),
            Some("spec2"),
            "{preset} Armor gender"
        );
        assert_eq!(
            items.enum_attr_str("ItemType", "Gloves", "paperdoll"),
            None,
            "{preset} Gloves has no worn graphic"
        );
    }
}

#[test]
fn project_item_helpers_read_enum_attributes() {
    use crate::combat::{EquipSlot, EquipSlotKind};
    use crate::gfx_lib::SheetKind;
    use crate::project::{Project, blank_record};

    let mut project = Project::from_preset("0.3.x", "Item Attr Helpers").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    let mut armor = blank_record(&schema);
    armor.insert("type".into(), crate::record::Value::Enum("Armor".into()));
    armor.insert("spec1".into(), crate::record::Value::Int(7));
    armor.insert("spec2".into(), crate::record::Value::Int(1));
    let key = crate::keys::Key::new("armor").expect("key");
    project.insert_record("items", key.clone(), armor);
    let armor = &project.tables["items"][&key];

    assert_eq!(
        project.item_equip_slot_kind(armor),
        Some(EquipSlotKind::Armor)
    );
    assert_eq!(project.item_equip_slot(armor), Some(EquipSlot::Armor));
    assert_eq!(project.item_paperdoll(armor), Some(SheetKind::Armor));
    assert_eq!(project.item_doll_field(armor), Some("spec1"));
    assert_eq!(project.item_gender_field(armor), Some("spec2"));
    assert_eq!(project.item_doll_graphic(armor), Some(7));
    assert_eq!(project.item_gender(armor), Some(true));
    assert_eq!(
        project.item_previews(armor),
        vec![
            PreviewPane::Inventory,
            PreviewPane::Ground,
            PreviewPane::Equipment
        ]
    );

    let mut gloves = blank_record(&schema);
    gloves.insert("type".into(), crate::record::Value::Enum("Gloves".into()));
    let key = crate::keys::Key::new("gloves").expect("key");
    project.insert_record("items", key.clone(), gloves);
    let gloves = &project.tables["items"][&key];
    assert_eq!(project.item_equip_slot(gloves), Some(EquipSlot::Gloves));
    assert_eq!(project.item_paperdoll(gloves), None);
    assert_eq!(project.item_gender(gloves), None);
    assert_eq!(
        project.item_previews(gloves),
        vec![PreviewPane::Inventory, PreviewPane::Ground]
    );
}

#[test]
fn master_detail_hints_and_new_roles_parse_and_round_trip() {
    let source = r#"
table = "skill_masters"

[groups.Skills]
help = "List help."
detail_label = "Skill requirements"
detail_help = "What the selected row needs."

[[fields]]
name = "skills"
type = "list"
min_items = 2
max_items = 2
label = "Skills"
widget = "master_detail"
columns = ["skill_id", "price"]
group = "Skills"
of = { type = "struct", fields = [
  { name = "skill_id", type = "int", min = 0, max = 100, roles = ["ref"], ref = "spells", label = "Spell", short_label = "Spell name" },
  { name = "price", type = "int", min = 0, max = 100, label = "Price" },
  { name = "amount", type = "int", min = 0, max = 100, roles = ["amount"], label = "Amount" },
  { name = "rate", type = "int", min = 0, max = 100, roles = ["talk_rate"], label = "Rate" },
  { name = "group", type = "int", min = 0, max = 100, roles = ["stat_group"], label = "Group" },
] }

[[layouts.vanilla.items]]
field = "skills"
encoding = "array"
count = 2
items = [
  { field = "skill_id", encoding = "char" },
  { field = "price", encoding = "char" },
]
"#;
    let schema = Schema::parse(
        "schema/skill_masters.toml",
        source,
        &["skill_masters", "spells"],
    )
    .expect("schema parses");
    let skills = schema.field("skills").expect("skills");
    assert_eq!(skills.hints.widget.as_deref(), Some("master_detail"));
    assert_eq!(skills.hints.columns, vec!["skill_id", "price"]);
    let group = schema.group("Skills").expect("Skills group");
    assert_eq!(group.detail_label.as_deref(), Some("Skill requirements"));
    assert_eq!(
        group.detail_help.as_deref(),
        Some("What the selected row needs.")
    );
    let FieldType::Struct(fields) = (match &skills.ty {
        FieldType::List { item, .. } => item.as_ref(),
        _ => panic!("list"),
    }) else {
        panic!("struct");
    };
    assert_eq!(fields[0].hints.short_label.as_deref(), Some("Spell name"));
    assert!(fields[2].role(&Role::Amount));
    assert!(fields[3].role(&Role::TalkRate));
    assert!(fields[4].role(&Role::StatGroup));
    let written = schema.to_toml();
    assert!(written.contains("widget = \"master_detail\""));
    assert!(written.contains("columns = [\"skill_id\", \"price\"]"));
    assert!(written.contains("short_label = \"Spell name\""));
    assert!(written.contains("detail_label = \"Skill requirements\""));
    assert!(written.contains("detail_help = \"What the selected row needs.\""));
    let reparsed = Schema::parse(
        "schema/skill_masters.toml",
        &written,
        &["skill_masters", "spells"],
    )
    .expect("round trip parses");
    assert_eq!(written, reparsed.to_toml());
    assert_eq!(
        reparsed
            .group("Skills")
            .and_then(|group| group.detail_label.clone()),
        Some("Skill requirements".to_owned())
    );
}

#[test]
fn preset_string_schemas_define_tables_layouts_and_groups() {
    for preset in super::presets::preset_names() {
        let source = super::presets::string_schema_source(preset);
        let schema = Schema::parse("schema/strings.toml", source, &[])
            .unwrap_or_else(|error| panic!("{preset}: {error}"));
        assert_eq!(schema.table, "strings");
        let strings = schema.strings.as_ref().expect("strings definitions");
        assert_eq!(strings.tables.len(), 12);
        let credits = strings.table("dat001").expect("credits");
        assert_eq!(credits.title, "Credits");
        assert_eq!(credits.encoding, super::StringEncoding::Plain);
        assert_eq!(credits.layout, super::StringLayout::Lines);
        let check = strings.table("dat002").expect("credits check");
        assert!(matches!(
            check.layout,
            super::StringLayout::Derived {
                kind: super::StringDerived::CreditsCheck,
                ref source,
            } if source == "dat001"
        ));
        let filter = strings.table("dat003").expect("word filter");
        assert_eq!(
            filter.encoding,
            super::StringEncoding::WholeFileScramble(26)
        );
        assert_eq!(filter.layout, super::StringLayout::List { delimiter: ':' });
        assert!(
            !credits.indexed,
            "credits are read in sequence, not by line id"
        );
        assert!(!filter.indexed);
        assert!(strings.table("dat004").expect("song names").indexed);
        assert_eq!(strings.groups.len(), 2);
        let dialog = strings.group("dialog").expect("dialog group");
        assert_eq!(dialog.title, "Dialog Texts");
        assert_eq!(dialog.layout, super::StringGroupLayout::Pairs);
        assert!(dialog.indexed, "dialog lines are looked up by id");
        assert_eq!(
            dialog
                .columns
                .iter()
                .map(|column| (column.language.as_str(), column.file.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("English", "dat005"),
                ("Dutch", "dat007"),
                ("Swedish", "dat009"),
                ("Portuguese", "dat011"),
            ]
        );
        let ui = strings.group("ui").expect("ui group");
        assert_eq!(ui.title, "UI Texts");
        assert_eq!(ui.layout, super::StringGroupLayout::Lines);
        assert!(ui.indexed, "UI text id maps to line id - 1");
        assert_eq!(ui.columns.len(), 4);
        assert_eq!(strings.derived_tables().count(), 1);
        // Canonical writing preserves the schema.
        let written = schema.to_toml();
        let reparsed = Schema::parse("schema/strings.toml", &written, &[]).expect("rewritten");
        assert_eq!(reparsed, schema);
    }
}

#[test]
fn string_group_indexed_round_trips_all_layout_combinations_and_defaults_false() {
    let source = r#"
table = "strings"
[[string_tables]]
file = "dat005"
title = "English"
encoding = "line_scramble_7"
layout = "lines"
[[string_tables]]
file = "dat006"
title = "Dutch"
encoding = "line_scramble_7"
layout = "lines"
[[string_tables]]
file = "dat007"
title = "Swedish"
encoding = "line_scramble_7"
layout = "lines"
[[string_tables]]
file = "dat008"
title = "Portuguese"
encoding = "line_scramble_7"
layout = "lines"

[[string_groups]]
id = "lines_default"
title = "Lines Default"
layout = "lines"
[[string_groups.columns]]
language = "English"
file = "dat005"

[[string_groups]]
id = "lines_true"
title = "Lines True"
layout = "lines"
indexed = true
[[string_groups.columns]]
language = "English"
file = "dat006"

[[string_groups]]
id = "pairs_default"
title = "Pairs Default"
layout = "pairs"
[[string_groups.columns]]
language = "English"
file = "dat007"

[[string_groups]]
id = "pairs_true"
title = "Pairs True"
layout = "pairs"
indexed = true
[[string_groups.columns]]
language = "English"
file = "dat008"
"#;
    let schema = Schema::parse("schema/strings.toml", source, &[]).expect("four groups parse");
    let strings = schema.strings.as_ref().expect("strings schema");
    let indexed: Vec<(&str, bool)> = strings
        .groups
        .iter()
        .map(|group| (group.id.as_str(), group.indexed))
        .collect();
    assert_eq!(
        indexed,
        vec![
            ("lines_default", false),
            ("lines_true", true),
            ("pairs_default", false),
            ("pairs_true", true),
        ],
        "indexed defaults to false for both layouts"
    );
    let written = schema.to_toml();
    assert!(!written.contains("indexed = false"), "{written}");
    assert_eq!(written.matches("indexed = true").count(), 2, "{written}");
    let reparsed = Schema::parse("schema/strings.toml", &written, &[]).expect("rewritten parses");
    assert_eq!(reparsed, schema, "all four combinations survive writing");
    let extra = r#"
table = "strings"
[[string_tables]]
file = "dat005"
title = "English"
encoding = "line_scramble_7"
layout = "lines"
[[string_groups]]
id = "explicit_false"
title = "Explicit False"
layout = "pairs"
indexed = false
[[string_groups.columns]]
language = "English"
file = "dat005"
"#;
    let explicit = Schema::parse("schema/strings.toml", extra, &[]).expect("explicit false parses");
    assert!(
        !explicit
            .strings
            .as_ref()
            .expect("strings")
            .group("explicit_false")
            .expect("group")
            .indexed
    );
    let rewritten = explicit.to_toml();
    let reread = Schema::parse("schema/strings.toml", &rewritten, &[]).expect("rewritten false");
    assert_eq!(
        reread, explicit,
        "explicit false survives writing and reading"
    );
}

#[test]
fn string_schema_errors_report_file_and_path() {
    let bad = r#"
table = "strings"
[[string_tables]]
file = "dat003"
title = "Word Filter"
encoding = "plain"
layout = "list"
delimiter = "::"
"#;
    let errors = Schema::parse("schema/strings.toml", bad, &[]).expect_err("bad delimiter");
    let text = errors.to_string();
    assert!(text.contains("schema/strings.toml"), "{text}");
    assert!(text.contains("string_tables[0].delimiter"), "{text}");

    let bad = r#"
table = "strings"
[[string_tables]]
file = "dat001"
title = "Credits"
encoding = "plain"
layout = "lines"
[[string_groups]]
id = "dialog"
title = "Dialog Texts"
[[string_groups.columns]]
language = "English"
file = "dat999"
"#;
    let errors = Schema::parse("schema/strings.toml", bad, &[]).expect_err("unknown group file");
    let text = errors.to_string();
    assert!(text.contains("string_groups[0].columns[0].file"), "{text}");

    let bad = r#"
table = "strings"
[[string_tables]]
file = "dat005"
title = "English"
encoding = "plain"
layout = "lines"
[[string_groups]]
id = "dialog"
title = "Dialog Texts"
layout = "triples"
[[string_groups.columns]]
language = "English"
file = "dat005"
"#;
    let errors = Schema::parse("schema/strings.toml", bad, &[]).expect_err("bad group layout");
    let text = errors.to_string();
    assert!(text.contains("string_groups[0].layout"), "{text}");
    assert!(text.contains("lines or pairs"), "{text}");
}

#[test]
fn graphic_role_file_names_must_be_graphics_libraries() {
    let source = r#"
table = "pets"

[[fields]]
name = "picture"
type = "int"
min = 0
max = 64008
default = 0
roles = ["graphic:../gfx021"]
"#;
    let errors = Schema::parse("schema/pets.toml", source, &["pets"])
        .expect_err("path-like graphic file must be rejected");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "invalid_graphic_file")
        .expect("invalid graphic file error");
    assert_eq!(error.path, "fields.picture.roles[0]");
    assert_eq!(error.line, Some(10));
    assert!(error.column.is_some(), "{error:?}");
    assert!(error.to_string().contains("../gfx021"), "{error}");

    let valid = source.replace("../gfx021", "gfx021");
    Schema::parse("schema/pets.toml", &valid, &["pets"]).expect("gfx021 role parses");
}

#[test]
fn schema_rejects_unsafe_table_names_and_file_name_mismatches() {
    let long = format!("a{}", "b".repeat(64));
    for table in [
        "../pets",
        ".git",
        "con",
        "nul",
        "com1",
        "lpt9",
        "Pets",
        "pet-toys",
        "1pets",
        "",
        long.as_str(),
    ] {
        let source = format!("table = {}\n", toml::Value::String(table.to_owned()));
        let file = format!("schema/{}.toml", table);
        let errors = Schema::parse(&file, &source, &[table])
            .expect_err(&format!("table {table:?} must be rejected"));
        let text = errors.to_string();
        assert!(
            text.contains("invalid table name") || text.contains("table name"),
            "{table:?}: {text}"
        );
        assert!(
            errors.iter().any(|error| error.line.is_some()
                && error.column.is_some()
                && error.path == "table"),
            "{table:?}: {errors:?}"
        );
    }
    let errors = Schema::parse("schema/items.toml", "table = \"pets\"\n", &["pets"])
        .expect_err("mismatched schema file name");
    let error = errors
        .iter()
        .find(|error| error.kind.name() == "table_file_name_mismatch")
        .expect("mismatch error");
    assert_eq!(error.file, "schema/items.toml");
    assert_eq!(error.line, Some(1));
    assert!(error.column.is_some(), "{error:?}");
    assert!(error.to_string().contains("pets"), "{error}");
    assert!(error.to_string().contains("items"), "{error}");

    let bad_string = r#"
table = "strings"
[[string_tables]]
file = "CON"
title = "Bad"
encoding = "plain"
layout = "lines"
"#;
    let errors =
        Schema::parse("schema/strings.toml", bad_string, &[]).expect_err("bad string file stem");
    let text = errors.to_string();
    assert!(text.contains("string_tables[0].file"), "{text}");
    assert!(text.contains("lowercase"), "{text}");
}

#[test]
fn table_labels_icons_files_splits_and_builds_parse_and_round_trip() {
    let source = r#"
table = "pets"
label = "Pets"
singular = "Pet"
icon = "npcs"
description = "Pet records."

[[fields]]
name = "name"
type = "string"
max_length = 32

[[fields]]
name = "graphic_id"
type = "int"
min = 0
max = 64008

[layouts.vanilla]
file = "pub/dpt001.epf"
split = 900
builds = ["server", "client", "eoserv", "deep"]
eof = true
magic = ""
"#;
    let source = source.replace("magic = \"\"\n", "");
    let schema = Schema::parse("schema/pets.toml", &source, &["pets"]).expect("pets schema");
    assert_eq!(schema.label.as_deref(), Some("Pets"));
    assert_eq!(schema.singular.as_deref(), Some("Pet"));
    assert_eq!(schema.icon.as_deref(), Some("npcs"));
    let layout = schema.layout("vanilla").expect("vanilla layout");
    assert_eq!(layout.file.as_deref(), Some("pub/dpt001.epf"));
    assert_eq!(layout.split, Some(900));
    assert!(layout.eof);
    assert_eq!(
        layout.builds.as_deref(),
        Some(
            &[
                super::BuildKind::Server,
                super::BuildKind::Client,
                super::BuildKind::Eoserv,
                super::BuildKind::Deep,
            ][..]
        )
    );
    let written = schema.to_toml();
    assert!(written.contains("label = \"Pets\""), "{written}");
    assert!(written.contains("singular = \"Pet\""), "{written}");
    assert!(written.contains("icon = \"npcs\""), "{written}");
    assert!(written.contains("file = \"pub/dpt001.epf\""), "{written}");
    assert!(written.contains("split = 900"), "{written}");
    assert!(
        written.contains("builds = [\"server\", \"client\", \"eoserv\", \"deep\"]"),
        "{written}"
    );
    assert!(written.contains("eof = true"), "{written}");
    let reparsed = Schema::parse("schema/pets.toml", &written, &["pets"]).expect("reparse");
    assert_eq!(reparsed.label, schema.label);
    assert_eq!(reparsed.singular, schema.singular);
    assert_eq!(reparsed.icon, schema.icon);
    assert_eq!(reparsed.layout("vanilla").unwrap().file, layout.file);
    assert_eq!(reparsed.layout("vanilla").unwrap().split, layout.split);
    assert_eq!(reparsed.layout("vanilla").unwrap().builds, layout.builds);
    assert!(reparsed.layout("vanilla").unwrap().eof);
    assert_eq!(reparsed.to_toml(), written);
}

#[test]
fn built_in_table_can_be_renamed_on_screen() {
    let source = r#"
table = "items"
label = "Gear"
singular = "Gear Item"
icon = "shops"

[[fields]]
name = "name"
type = "string"
max_length = 32

[layouts.vanilla]
"#;
    let schema = Schema::parse("schema/items.toml", source, &["items"]).expect("renamed items");
    assert_eq!(schema.label.as_deref(), Some("Gear"));
    assert_eq!(schema.singular.as_deref(), Some("Gear Item"));
    assert_eq!(schema.icon.as_deref(), Some("shops"));
    // Missing file/split/builds keep built-in defaults.
    let entry = super::file_for_build(&schema, super::BuildKind::Server).expect("legacy file");
    assert_eq!(entry.file, "pub/dat001.eif");
    assert_eq!(entry.split, Some(900));
    assert_eq!(entry.part_path(2), "pub/dat002.eif");
}

#[test]
fn schema_file_validation_reports_line_column_and_rejects_unsafe_and_built_in_paths() {
    let base = |file: &str| {
        let quoted = toml::Value::String(file.to_owned()).to_string();
        format!(
            "table = \"pets\"\n\n[[fields]]\nname = \"name\"\ntype = \"string\"\nmax_length = 8\n\n[layouts.vanilla]\nfile = {quoted}\n"
        )
    };
    for (file, needle) in [
        ("../pets.epf", "`..`"),
        ("/pub/pets.epf", "absolute"),
        ("C:/pub/pets.epf", "drive"),
        ("pub/CON.txt", "Windows device"),
        ("pub/dat001.eif", "built-in"),
        ("eostudio.toml", "project file"),
        ("ids.lock.toml", "project file"),
        ("maps/00001.emf", "map files"),
        ("quests/00001.txt", "quest files"),
    ] {
        let source = base(file);
        let errors = Schema::parse("schema/pets.toml", &source, &["pets"])
            .expect_err(&format!("{file} must be rejected"));
        let text = errors.to_string();
        assert!(
            text.contains("schema/pets.toml:") && text.contains("layouts.vanilla.file"),
            "{file}: {text}"
        );
        assert!(
            text.to_lowercase().contains(&needle.to_lowercase()),
            "{file}: {text}"
        );
        assert!(
            errors[0].line.is_some() && errors[0].column.is_some(),
            "{file}: {text}"
        );
    }
}

#[test]
fn schema_file_paths_reject_hidden_git_spellings_and_non_printable_names() {
    let base = |file: &str| {
        let quoted = toml::Value::String(file.to_owned()).to_string();
        format!(
            "table = \"pets\"\n\n[[fields]]\nname = \"name\"\ntype = \"string\"\nmax_length = 8\n\n[layouts.vanilla]\nfile = {quoted}\n"
        )
    };
    for file in [
        ".git/config",
        "pub/.git/config",
        "pub/.hidden.epf",
        "pub/pets.epf.",
        "pub/pets.epf ",
        "pub /pets.epf",
        "PUB/.GIT/config",
        "pub/GIT~1/config",
        "pub/git~1.epf",
        "pub/.g\u{200b}it/config",
        "pub/pet\u{1}.epf",
        "pub/pet\u{7f}.epf",
        "pub/pet\u{200b}.epf",
        "pub/pet\u{202e}.epf",
        "pub/pet\n.epf",
        "pub/pet\u{e000}.epf",
    ] {
        let source = base(file);
        let errors = Schema::parse("schema/pets.toml", &source, &["pets"])
            .expect_err(&format!("{file:?} must be rejected"));
        let text = errors.to_string();
        assert!(
            text.contains("schema/pets.toml:") && text.contains("layouts.vanilla.file"),
            "{file:?}: {text}"
        );
        assert!(
            errors[0].line.is_some() && errors[0].column.is_some(),
            "{file:?}: {text}"
        );
    }
    for file in ["pub/dpt001.epf", "pub/p\u{eb}ts001.epf"] {
        let source = base(file);
        Schema::parse("schema/pets.toml", &source, &["pets"])
            .unwrap_or_else(|errors| panic!("{file:?} should be accepted: {errors}"));
    }
}

#[test]
fn schema_rejects_unknown_icon_build_split_and_reserved_table_name() {
    let icon = Schema::parse(
        "schema/pets.toml",
        "table = \"pets\"\nicon = \"no_such_icon\"\n",
        &["pets"],
    )
    .expect_err("unknown icon");
    assert!(
        icon.to_string().contains("unknown icon `no_such_icon`"),
        "{icon}"
    );
    assert!(icon[0].line.is_some() && icon[0].column.is_some());

    let builds = Schema::parse(
        "schema/pets.toml",
        "table = \"pets\"\n[layouts.vanilla]\nfile = \"pub/dpt001.epf\"\nbuilds = [\"server\", \"phone\"]\n",
        &["pets"],
    )
    .expect_err("unknown build");
    assert!(
        builds.to_string().contains("unknown build `phone`"),
        "{builds}"
    );

    let split = Schema::parse(
        "schema/pets.toml",
        "table = \"pets\"\n[layouts.vanilla]\nfile = \"pub/dpt001.epf\"\nsplit = 0\n",
        &["pets"],
    )
    .expect_err("split zero");
    assert!(
        split.to_string().contains("invalid split size 0"),
        "{split}"
    );

    let table = Schema::parse("schema/gfx.toml", "table = \"gfx\"\n", &["gfx"])
        .expect_err("reserved folder");
    assert!(
        table.to_string().contains("clashes with a project folder"),
        "{table}"
    );
    assert!(table[0].line.is_some() && table[0].column.is_some());
}

#[test]
fn file_map_matches_parts_and_keeps_legacy_built_in_files() {
    let legacy = super::presets::load("0.3.x");
    let map = super::FileMap::from_schemas(legacy.iter());
    let items = map
        .classify_for_build("pub/dat002.eif", super::BuildKind::Server)
        .expect("split part 2");
    assert_eq!(items.table, "items");
    assert_eq!(items.part, 2);
    assert_eq!(items.path, "pub/dat002.eif");
    let deep = map
        .classify_for_build("PUB/SERV_SHOPS.EPF", super::BuildKind::Deep)
        .expect("deep shops");
    assert_eq!(deep.table, "shops");
    assert_eq!(deep.layout, "deep");
    let shop_vanilla = map
        .classify_for_build("pub/dts001.esf", super::BuildKind::Server)
        .expect("vanilla shops");
    assert_eq!(shop_vanilla.table, "shops");
    assert_eq!(shop_vanilla.layout, "vanilla");

    let custom = Schema::parse(
        "schema/pets.toml",
        r#"
table = "pets"
[[fields]]
name = "name"
type = "string"
max_length = 8
[[fields]]
name = "owner_id"
type = "int"
min = 0
max = 64008
roles = ["ref"]
ref = "npcs"
[layouts.vanilla]
file = "pub/dpt001.epf"
split = 2
builds = ["server", "client"]
"#,
        &["pets", "npcs"],
    )
    .expect("custom pets");
    let map = super::FileMap::from_schemas([&custom]);
    assert_eq!(
        map.classify_for_build("pub/dpt001.epf", super::BuildKind::Server)
            .unwrap()
            .part,
        1
    );
    let part = map
        .classify_for_build("pub/dpt002.epf", super::BuildKind::Server)
        .unwrap();
    assert_eq!(part.table, "pets");
    assert_eq!(part.part, 2);
    assert!(
        map.classify_for_build("pub/dpt001.epf", super::BuildKind::Deep)
            .is_none()
    );
}

fn odd_maps_source() -> String {
    let source = super::presets::preset_sources("0.3.x")
        .into_iter()
        .find(|(table, _)| *table == "maps")
        .expect("maps preset")
        .1;
    let source = source.replacen("color = \"#8a8f98\"", "color = \"#fff\"", 1);
    let source = source.replacen("glyph = \"wall\"", "glyph = \"my-wall\"", 1);
    let source = source.replacen(
        "[enum_attrs.MusicControl.finish_play_repeat]\nlabel = \"Finish, Repeat\"",
        "[enum_attrs.MusicControl.finish_play_repeat]\nlabel = \"Finish, Repeat\"\ncolor = \"gray\"\nglyph = \"\"",
        1,
    );
    let source = source.replacen(
        "# Grid layers: the tile-spec grid.",
        "[[map.graphic_layers]]\nkey = \"My Picture!\"\nlabel = \"Odd Picture\"\ngfx = \"gfx003\"\npass = \"row\"\nanchor = \"top_left\"\n\n# Grid layers: the tile-spec grid.",
        1,
    );
    let source = source.replacen(
        "[[map.grid_layers]]\nkey = \"specs\"",
        "[[map.grid_layers]]\nkey = \"My Grid!\"\nlabel = \"Odd Grid\"\nenum = \"TileSpec\"\nfield = \"odd_tile_spec\"\n\n[[map.grid_layers]]\nkey = \"specs\"",
        1,
    );
    source.replacen(
        "[[map.entity_layers]]\nkey = \"spawns\"",
        "[[map.entity_layers]]\nkey = \"My Objects!\"\nlabel = \"Odd Objects\"\nstack = false\nrow_grouped = false\n\n[[map.entity_layers]]\nkey = \"spawns\"",
        1,
    )
}

#[test]
fn old_odd_map_keys_and_enum_attrs_load_and_round_trip() {
    let source = odd_maps_source();
    let schema = Schema::parse("schema/maps.toml", &source, super::presets::TABLE_NAMES)
        .expect("0.1.0 odd values still load");
    let map = schema.map.as_ref().expect("map schema");
    assert!(
        map.graphic_layers
            .iter()
            .any(|layer| layer.key == "My Picture!")
    );
    assert!(map.grid_layers.iter().any(|layer| layer.key == "My Grid!"));
    assert!(
        map.entity_layers
            .iter()
            .any(|layer| layer.key == "My Objects!")
    );
    assert_eq!(
        schema.enum_attr_str("TileSpec", "wall", "color"),
        Some("#fff")
    );
    assert_eq!(
        schema.enum_attr_str("TileSpec", "wall", "glyph"),
        Some("my-wall")
    );
    assert_eq!(
        schema.enum_attr_str("MusicControl", "finish_play_repeat", "color"),
        Some("gray")
    );
    assert_eq!(
        schema.enum_attr_str("MusicControl", "finish_play_repeat", "glyph"),
        Some("")
    );
    let written = schema.to_toml();
    assert!(written.contains("key = \"My Picture!\""), "{written}");
    assert!(written.contains("key = \"My Grid!\""), "{written}");
    assert!(written.contains("key = \"My Objects!\""), "{written}");
    assert!(written.contains("color = \"#fff\""), "{written}");
    assert!(written.contains("glyph = \"my-wall\""), "{written}");
    assert!(written.contains("color = \"gray\""), "{written}");
    assert!(written.contains("glyph = \"\""), "{written}");
    let reparsed = Schema::parse("schema/maps.toml", &written, super::presets::TABLE_NAMES)
        .expect("canonical odd schema reparses");
    assert_eq!(reparsed.to_toml(), written);

    let long = "a".repeat(65);
    for bad in ["../x", long.as_str(), ""] {
        let odd = source.replacen("key = \"My Picture!\"", &format!("key = \"{bad}\""), 1);
        assert_ne!(odd, source);
        let schema = Schema::parse("schema/maps.toml", &odd, super::presets::TABLE_NAMES)
            .unwrap_or_else(|errors| panic!("old layer key {bad:?} loads: {errors}"));
        assert!(schema.to_toml().contains(&format!("key = \"{bad}\"")));
    }
}

#[test]
fn map_marker_keys_reject_bad_values_with_line_numbers() {
    let source = super::presets::preset_sources("0.3.x")
        .into_iter()
        .find(|(table, _)| *table == "maps")
        .expect("maps preset")
        .1;
    let bad_color = source.replacen(
        "key = \"spawns\"\nlabel = \"NPC Spawns\"",
        "key = \"spawns\"\nlabel = \"NPC Spawns\"\nmarker_color = \"not-a-color\"",
        1,
    );
    assert_ne!(bad_color, source);
    let errors = Schema::parse("schema/maps.toml", &bad_color, super::presets::TABLE_NAMES)
        .expect_err("bad marker color");
    let error = errors
        .iter()
        .find(|error| error.path.ends_with(".marker_color"))
        .unwrap_or_else(|| panic!("missing marker_color error: {errors}"));
    assert!(error.kind.to_string().contains("#rrggbb"), "{error}");
    assert!(error.line.is_some() && error.column.is_some(), "{error}");

    let bad_glyph = source.replacen(
        "key = \"spawns\"\nlabel = \"NPC Spawns\"",
        "key = \"spawns\"\nlabel = \"NPC Spawns\"\nmarker_glyph = \"not a glyph!\"",
        1,
    );
    let errors = Schema::parse("schema/maps.toml", &bad_glyph, super::presets::TABLE_NAMES)
        .expect_err("bad marker glyph");
    let error = errors
        .iter()
        .find(|error| error.path.ends_with(".marker_glyph"))
        .unwrap_or_else(|| panic!("missing marker_glyph error: {errors}"));
    assert!(error.kind.to_string().contains("marker_glyph"), "{error}");
    assert!(error.line.is_some() && error.column.is_some(), "{error}");
}
