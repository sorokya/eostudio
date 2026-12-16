use super::*;

const SHOPS_TOML: &str = include_str!("../../tests/data/shops.toml");
const SCHEMA_DOC: &str = include_str!("../../../../docs/schema.md");
const KNOWN_TABLES: &[&str] = &["shops", "items", "classes", "spells", "npcs", "maps"];

fn parse(source: &str, known_tables: &[&str]) -> Result<Schema, SchemaErrors> {
    Schema::parse("test.toml", source, known_tables)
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
    let mut blocks = SCHEMA_DOC.split("```toml\n").skip(1);
    let block = blocks.next().expect("docs/schema.md has a toml block");
    let body = block
        .split("\n```")
        .next()
        .expect("docs/schema.md toml block is closed");
    assert!(
        blocks.next().is_none(),
        "docs should have one complete example"
    );
    assert_eq!(body.trim_end(), SHOPS_TOML.trim_end());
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
    assert_eq!(super::presets::TABLE_NAMES.len(), 9);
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
        let old_layout = old.layout("vanilla").expect("0.0.28 vanilla");
        let new_layout = new.layout("vanilla").expect("0.3.x vanilla");
        assert_eq!(
            old_layout.header, new_layout.header,
            "header differs for {table}"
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
    let cap_253 = [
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
        for (table, field_name) in cap_253 {
            let schema = super::presets::load_table(preset, table).expect("preset table");
            let field = schema.field(field_name).expect("level field");
            assert!(
                matches!(field.ty, FieldType::Int { max: 253, .. }),
                "{preset} {table}.{field_name} max should be 253: {:?}",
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
