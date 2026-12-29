use eostudio_core::client_tables::*;

#[test]
fn client_defaults_match_the_client_tables() {
    let tables = ClientTables::defaults_03x();
    assert_eq!(tables.npc.len(), 240);
    assert_eq!(tables.npc[10].x, -15);
    assert_eq!(tables.npc[10].y, -9);
    assert_eq!(tables.npc[10].attack_x, -4);
    assert_eq!(tables.npc[10].attack_y, 2);
    assert_eq!(tables.npc[10].name_height, 40);
    assert!(tables.npc[21].idle_animation);
    assert!(!tables.npc[0].idle_animation);
    let see_through: Vec<u16> = tables
        .npc
        .iter()
        .filter(|npc| npc.see_through)
        .map(|npc| npc.id)
        .collect();
    assert_eq!(see_through, vec![85, 99, 171]);
    assert_eq!(
        tables.npc.iter().filter(|npc| npc.idle_animation).count(),
        51
    );

    assert_eq!(tables.effects.len(), 240);
    let heaven = tables.effect(21).expect("Heaven");
    assert_eq!(heaven.id, 22);
    assert_eq!(heaven.frames, 5);
    assert_eq!(heaven.loops, 4);
    assert_eq!(heaven.character_offsets[0], Point::new(0, -114));
    assert_eq!(heaven.npc_offsets[0], Point::new(0, 0));
    assert!(heaven.flicker && !tables.effect(20).unwrap().flicker);
    let fireball = tables.effect(13).expect("FireBall");
    assert_eq!(fireball.character_offsets[0], Point::new(0, -160));
    assert_eq!(fireball.character_offsets[5], Point::new(0, -10));
    let whirl = tables.effect(18).expect("Whirl");
    assert_eq!(whirl.character_offsets[0], Point::new(-20, -10));
    assert_eq!(whirl.character_offsets[1], Point::new(0, 4));
    assert_eq!(whirl.character_offsets[3], Point::new(0, -24));
    assert!(!tables.effect(34).unwrap().behind);

    assert_eq!(tables.weapon(24).unwrap().swing_effect, 1);
    assert_eq!(tables.weapon(67).unwrap().swing_effect, 3);
    assert_eq!(tables.weapon(44).unwrap().swing_effect, 8);
    assert_eq!(tables.weapon(6).unwrap().swing_effect, 0);
    assert!(tables.weapon(42).unwrap().ranged);
    assert!(!tables.weapon(41).unwrap().ranged);
    assert!(tables.weapon(49).unwrap().instrument);
    assert!(tables.weapon(50).unwrap().instrument);
    assert!(!tables.weapon(51).unwrap().instrument);

    assert_eq!(tables.hat(7).unwrap().hair, HatHair::OverHat);
    assert_eq!(tables.hat(50).unwrap().hair, HatHair::OverHat);
    assert_eq!(tables.hat(16).unwrap().hair, HatHair::Hidden);
    assert_eq!(tables.hat(47).unwrap().hair, HatHair::Hidden);
    assert_eq!(tables.hat(6).unwrap().hair, HatHair::Normal);
    assert!(tables.shield(10).unwrap().on_back);
    assert!(tables.shield(19).unwrap().on_back);
    assert!(!tables.shield(9).unwrap().on_back);

    assert!(tables.skin(8).unwrap().extra_body_part);
    assert!(tables.skin(9).unwrap().extra_body_part);
    assert!(tables.skin(11).unwrap().extra_body_part);
    assert!(!tables.skin(10).unwrap().extra_body_part);

    let stand = tables
        .pose(PoseAction::Stand, PoseSide::Front, PoseGender::Male)
        .unwrap();
    assert_eq!(stand.offsets.body, Point::new(34, 20));
    assert_eq!(stand.offsets.kind, Point::new(39, 16));
    let ranged = tables
        .pose(PoseAction::Ranged, PoseSide::Back, PoseGender::Male)
        .unwrap();
    assert_eq!(ranged.offsets.hair, Point::new(29, 7));
    assert_eq!(ranged.offsets.back_item, Point::new(19, 1));
    assert_eq!(ranged.offsets.kind, Point::new(40, 16));
    let floor = tables
        .pose(PoseAction::Floor, PoseSide::Back, PoseGender::Female)
        .unwrap();
    assert_eq!(floor.offsets.back_item, Point::new(21, 6));
    assert_eq!(floor.offsets.boots, Point::new(27, 41));
    let walk = tables
        .pose(PoseAction::Walk, PoseSide::Front, PoseGender::Female)
        .unwrap();
    assert_eq!(walk.offsets.kind, Point::new(39, 17));
    assert_eq!(walk.offsets.kind_late, Point::new(39, 18));

    assert_eq!(
        tables.screen_offset(ScreenAction::MeleeAttack, 1),
        Point::new(-40, -19)
    );
    assert_eq!(
        tables.screen_offset(ScreenAction::WalkBase, 2),
        Point::new(-40, -7)
    );
    assert_eq!(tables.place(PlaceId::NpcName), Point::new(28, 1));
    assert_eq!(tables.place(PlaceId::NpcHealth), Point::new(-17, -52));
    assert_eq!(tables.place(PlaceId::SwingUp), Point::new(32, -15));
    assert_eq!(tables.constant(ClientConstant::HealthBarScalePercent), 36);

    assert_eq!(tables.gold_graphic(0), 134);
    assert_eq!(tables.gold_graphic(1), 134);
    assert_eq!(tables.gold_graphic(2), 135);
    assert_eq!(tables.gold_graphic(100), 136);
    assert_eq!(tables.gold_graphic(10000), 137);
    assert_eq!(tables.gold_graphic(100000), 138);
    assert_eq!(tables.gold_ground_graphic(1), 369);
    assert_eq!(tables.gold_ground_graphic(100000), 377);
}

#[test]
fn preset_0028_keeps_its_drawing_differences() {
    let tables = ClientTables::for_preset("0.0.28").expect("0.0.28 defaults");
    assert_eq!(tables.npc[10].x, 0);
    assert_eq!(tables.npc[10].y, -5);
    assert_eq!(tables.npc[10].name_height, 40);
    assert_eq!(tables.place(PlaceId::NpcAnchor), Point::new(32, 40));
    assert_eq!(tables.place(PlaceId::NpcHealth), Point::new(-17, -52));
    assert_eq!(tables.place(PlaceId::NpcDamageMiss), Point::new(-12, -79));
    assert!(!tables.skin(8).unwrap().extra_body_part);
    let ranged = tables
        .pose(PoseAction::Ranged, PoseSide::Front, PoseGender::Female)
        .unwrap();
    assert_eq!(ranged.offsets.back_item, Point::new(18, 0));
    let floor = tables
        .pose(PoseAction::Floor, PoseSide::Back, PoseGender::Female)
        .unwrap();
    assert_eq!(floor.offsets.back_item, Point::new(18, 6));
}

#[test]
fn canonical_toml_round_trips_and_catches_bad_input() {
    let tables = ClientTables::defaults_03x();
    let text = tables.to_toml();
    assert!(text.starts_with("# EO Studio client drawing tables."));
    assert!(text.contains("preset = \"0.3.x\""));
    assert!(text.contains("npc = [\n"));
    let npc_lines = text
        .lines()
        .skip_while(|line| *line != "npc = [")
        .skip(1)
        .take_while(|line| *line != "]")
        .count();
    assert_eq!(npc_lines, 240, "one line per NPC graphic");
    let parsed = ClientTables::from_toml(&text).expect("canonical text loads");
    assert_eq!(parsed, tables);
    assert_eq!(parsed.to_toml(), text);

    let bad = text.replacen("preset = \"0.3.x\"", "preset = \"bogus\"", 1);
    let error = ClientTables::from_toml(&bad).expect_err("bad preset is rejected");
    assert!(error.to_string().contains("preset"), "{error}");
    let bad_row = text.replacen("id = 1, x = 0", "id = 1, x = \"left\"", 1);
    let error = ClientTables::from_toml(&bad_row).expect_err("bad type is rejected");
    assert!(error.to_string().contains("npc[0]"), "{error}");
}

#[test]
fn walk_covers_every_group_and_gold_has_a_common_row() {
    let tables = ClientTables::defaults_03x();
    let entries = tables.walk_entries();
    for group in ClientGroup::ALL {
        assert!(
            entries.iter().any(|entry| entry.group == group),
            "missing {group:?}"
        );
    }
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry.group == ClientGroup::Npc)
            .count(),
        240
    );
    let heaven = entries
        .iter()
        .find(|entry| entry.group == ClientGroup::Effect && entry.key == "22")
        .unwrap();
    assert_eq!(heaven.field_i64("character_0_y"), Some(-114));
    assert_eq!(heaven.field_i64("npc_0_y"), Some(0));
    assert!(heaven.field_bool("flicker").unwrap());
}

#[test]
fn field_edits_track_changes_and_reset_one_or_all_values() {
    let mut tables = ClientTables::defaults_03x();
    assert!(!tables.field_changed(ClientGroup::Npc, "11", "x"));
    assert!(tables.set_field(ClientGroup::Npc, "11", "x", FieldValue::Int(-20),));
    assert!(!tables.set_field(ClientGroup::Npc, "11", "x", FieldValue::Int(-20),));
    assert!(tables.field_changed(ClientGroup::Npc, "11", "x"));
    assert_eq!(
        tables.field_value(ClientGroup::Npc, "11", "x"),
        Some(FieldValue::Int(-20))
    );
    assert!(tables.set_field(
        ClientGroup::Npc,
        "11",
        "idle_animation",
        FieldValue::Bool(true),
    ));
    assert!(tables.reset_field(ClientGroup::Npc, "11", "x"));
    assert!(!tables.field_changed(ClientGroup::Npc, "11", "x"));
    assert!(tables.field_changed(ClientGroup::Npc, "11", "idle_animation"));
    assert!(tables.reset_entry(ClientGroup::Npc, "11"));
    assert!(!tables.field_changed(ClientGroup::Npc, "11", "idle_animation"));
    assert_eq!(tables, ClientTables::defaults_03x());

    // Effect frames grow/clear their offset rows, and Reset All restores the
    // default frames and every offset.
    let effect_key = tables.effect(13).expect("effect 13").id.to_string();
    let default_frames = tables.effect(13).expect("effect 13").frames;
    let extra_frame = default_frames as usize + 1;
    assert!(tables.set_field(
        ClientGroup::Effect,
        &effect_key,
        "frames",
        FieldValue::Int(i64::from(default_frames + 2)),
    ));
    assert!(tables.set_field(
        ClientGroup::Effect,
        &effect_key,
        &format!("character_{extra_frame}_x"),
        FieldValue::Int(42),
    ));
    assert!(tables.field_changed(
        ClientGroup::Effect,
        &effect_key,
        &format!("character_{extra_frame}_x")
    ));
    let fireball = tables.effect(13).expect("effect 13");
    assert_eq!(fireball.frames, default_frames + 2);
    assert_eq!(
        fireball.character_offsets.len(),
        default_frames as usize + 2
    );
    assert_eq!(fireball.character_offsets[extra_frame].x, 42);
    assert!(tables.reset_entry(ClientGroup::Effect, &effect_key));
    let fireball = tables.effect(13).expect("effect 13");
    assert_eq!(fireball.frames, default_frames);
    assert_eq!(fireball.character_offsets.len(), default_frames as usize);
    assert!(!tables.field_changed(
        ClientGroup::Effect,
        &effect_key,
        &format!("character_{extra_frame}_x")
    ));

    // Choice, places, constants and gold rows validate their bounds.
    assert!(tables.set_field(ClientGroup::Hat, "7", "hair", FieldValue::Int(2)));
    assert_eq!(tables.hat(7).unwrap().hair, HatHair::Hidden);
    assert!(!tables.set_field(ClientGroup::Hat, "7", "hair", FieldValue::Int(9)));
    assert!(tables.set_field(ClientGroup::Place, "npc_name", "x", FieldValue::Int(400)));
    assert_eq!(tables.place(PlaceId::NpcName).x, 400);
    assert!(tables.reset_field(ClientGroup::Place, "npc_name", "x"));
    assert_eq!(tables.place(PlaceId::NpcName).x, 28);
    assert!(tables.set_field(
        ClientGroup::Constant,
        "damage_digit_step",
        "value",
        FieldValue::Int(10)
    ));
    assert_eq!(tables.constant(ClientConstant::DamageDigitStep), 10);
    assert!(tables.set_field(ClientGroup::Gold, "2", "graphic", FieldValue::Int(142)));
    assert_eq!(tables.gold[1].graphic, 142);
    assert!(tables.reset_field(ClientGroup::Gold, "2", "graphic"));
    assert_eq!(tables.gold[1].graphic, 135);
}

#[test]
fn places_are_relative_to_the_ground_tile_after_the_view_clip() {
    let tables = ClientTables::defaults_03x();
    assert_eq!(tables.place(PlaceId::CharacterAnchor), Point::new(23, -40));
    assert_eq!(tables.place(PlaceId::NpcAnchor), Point::new(31, 40));
    assert_eq!(tables.place(PlaceId::EffectAnchor), Point::new(31, -14));
    assert_eq!(tables.place(PlaceId::ItemAnchor), Point::new(32, 16));
    assert_eq!(tables.place(PlaceId::SwingAnchor), Point::new(-11, -34));
    assert_eq!(tables.place(PlaceId::SwingUp), Point::new(32, -15));
    assert_eq!(tables.place(PlaceId::EmoteAnchor), Point::new(6, -92));
    assert_eq!(tables.place(PlaceId::NpcName), Point::new(28, 1));
    assert_eq!(tables.place(PlaceId::ItemName), Point::new(28, 1));
    assert_eq!(tables.place(PlaceId::PlayerName), Point::new(28, -44));
    assert_eq!(tables.place(PlaceId::PlayerText), Point::new(30, -50));
    assert_eq!(tables.place(PlaceId::NpcBalloon), Point::new(24, -22));
    assert_eq!(tables.place(PlaceId::PlayerBalloon), Point::new(24, -58));
    assert_eq!(tables.place(PlaceId::NpcHealth), Point::new(-17, -52));
    assert_eq!(tables.place(PlaceId::NpcDamageMiss), Point::new(-13, -81));
    assert_eq!(tables.place(PlaceId::NpcDamageDigits), Point::new(-4, -82));
    assert_eq!(tables.place(PlaceId::PlayerHealth), Point::new(-9, -17));
    assert_eq!(tables.place(PlaceId::PlayerHealthFloor), Point::new(-9, 1));
    assert_eq!(tables.place(PlaceId::PlayerHealthChair), Point::new(-9, -4));
    assert_eq!(tables.place(PlaceId::PlayerDamageMiss), Point::new(-4, -44));
    assert_eq!(
        tables.place(PlaceId::PlayerDamageDigits),
        Point::new(4, -44)
    );
    assert_eq!(
        tables.place(PlaceId::PlayerDamageFloorMiss),
        Point::new(-4, -27)
    );
    assert_eq!(
        tables.place(PlaceId::PlayerDamageFloorDigits),
        Point::new(4, -27)
    );
    assert_eq!(
        tables.place(PlaceId::PlayerDamageChairMiss),
        Point::new(-4, -31)
    );
    assert_eq!(
        tables.place(PlaceId::PlayerDamageChairDigits),
        Point::new(4, -31)
    );

    let v28 = ClientTables::for_preset("0.0.28").expect("0.0.28 defaults");
    assert_eq!(v28.place(PlaceId::CharacterAnchor), Point::new(23, -40));
    assert_eq!(v28.place(PlaceId::NpcAnchor), Point::new(32, 40));
    assert_eq!(v28.place(PlaceId::NpcName), Point::new(28, 1));
    assert_eq!(v28.place(PlaceId::NpcHealth), Point::new(-17, -52));
    assert_eq!(v28.place(PlaceId::NpcDamageMiss), Point::new(-12, -79));
    assert_eq!(v28.place(PlaceId::NpcDamageDigits), Point::new(-4, -79));
    assert_eq!(v28.place(PlaceId::PlayerHealth), Point::new(-9, -17));
    assert_eq!(v28.place(PlaceId::PlayerDamageMiss), Point::new(-4, -44));
}
