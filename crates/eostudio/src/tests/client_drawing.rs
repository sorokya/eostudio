use super::harness::*;
use crate::msg::ClientDrawingMsg;
use eostudio_core::client_tables::{
    ClientConstant, ClientGroup, ClientTables, FieldValue, PlaceId,
};
use eostudio_core::gfx_lib;
use eostudio_core::project::Project;

fn find_target_for_table(
    project: &Project,
    table: &str,
    gfx_file: Option<&str>,
) -> Option<(Key, String)> {
    let ids: Option<Vec<u32>> = gfx_file.map(|file| {
        gfx_lib::group_entries(file, &project.gfx_ids(file))
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    });
    project.tables.get(table)?.iter().find_map(|(key, _)| {
        let target = crate::client_drawing::target_for_record(project, table, key)?;
        if let Some(ids) = &ids {
            let id = target.key.parse::<u32>().ok()?;
            if !ids.contains(&id) {
                return None;
            }
        }
        Some((key.clone(), target.key))
    })
}

fn open_gfx_document(h: &mut Harness<App>, file: &str, entry_id: u32) -> DocKey {
    let doc = DocKey::Gfx(file.to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        .and_then(|gfx| {
            gfx.visible
                .iter()
                .position(|&entry| gfx.entries[entry].id == entry_id)
        });
    if let Some(row) = row {
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row,
        }));
        h.paint();
        h.paint();
    }
    doc
}

fn doc_undo_len(h: &Harness<App>, doc: &DocKey) -> usize {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .map(|document| document.undo.len())
        .unwrap_or(0)
}

fn default_value(tables: &ClientTables, group: ClientGroup, key: &str, field: &str) -> FieldValue {
    ClientTables::for_preset(&tables.preset)
        .expect("preset")
        .field_value(group, key, field)
        .expect("default field")
}

#[test]
fn client_drawing_graphics_panels_edit_mark_coalesce_reset_undo_and_preview() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r7-client-drawing-gfx", 1024, 768)
    else {
        eprintln!("skipping client_drawing_graphics_panels: test data is missing");
        return;
    };
    if !project.graphics.files.contains_key("gfx021")
        || !project.graphics.files.contains_key("gfx024")
    {
        eprintln!("skipping client_drawing_graphics_panels: graphics test data is missing");
        return;
    }
    let Some((npc_key, npc_graphic)) = find_target_for_table(&project, "npcs", Some("gfx021"))
    else {
        eprintln!("skipping client_drawing_graphics_panels: no NPC graphic");
        return;
    };
    let _ = npc_key;
    let npc_id = npc_graphic.parse::<u32>().expect("npc graphic id");
    let doc = open_gfx_document(&mut h, "gfx021", npc_id);

    let (group, hint, reset_all, label0, spin0, reset0, reset1, preview) = {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("graphics document");
        let panel = gfx
            .client_drawing
            .as_ref()
            .expect("NPC client drawing panel");
        assert_eq!(panel.rows.len(), 7);
        (
            panel.group,
            panel.hint,
            panel.reset_all,
            panel.rows[0].label,
            panel.rows[0].spin,
            panel.rows[0].reset,
            panel.rows[1].reset,
            gfx.preview,
        )
    };
    assert!(h.ui()[group].is_visible(), "client drawing panel visible");
    let hint_text = h.ui()[hint].caption().to_owned();
    assert!(
        hint_text.starts_with("Used by ") && hint_text.contains("NPC"),
        "hint: {hint_text}"
    );
    assert_eq!(h.ui()[label0].caption(), "X (right)");
    let old_x = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == npc_id as u16)
        .expect("npc table row")
        .x;
    assert_eq!(h.ui()[spin0].get_value(), old_x);
    let default_x = default_value(
        &h.app().open.as_ref().unwrap().project.client_tables,
        ClientGroup::Npc,
        &npc_graphic,
        "x",
    )
    .as_i64()
    .unwrap() as i32;

    // Editing a value updates the table, marks the label and preview, and
    // starts one undo step.
    let scene_before = h.ui()[preview].renderer().scene().clone();
    let edited_x = old_x + 17;
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
        doc: doc.clone(),
        row: 0,
        value: FieldValue::Int(i64::from(edited_x)),
    }));
    h.paint();
    h.paint();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .npc
            .iter()
            .find(|row| row.id == npc_id as u16)
            .copied()
            .unwrap()
            .x,
        edited_x
    );
    assert!(h.ui()[label0].caption().ends_with('*'), "changed marker");
    assert_eq!(h.ui()[spin0].get_value(), edited_x);
    assert_eq!(doc_undo_len(&h, &doc), 1);
    let scene_after = h.ui()[preview].renderer().scene().clone();
    assert_ne!(
        scene_before, scene_after,
        "editing the NPC offset rebuilds the live graphics preview"
    );

    // A second step on the same value coalesces into the same undo entry.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
        doc: doc.clone(),
        row: 0,
        value: FieldValue::Int(i64::from(edited_x - 1)),
    }));
    h.paint();
    h.paint();
    assert_eq!(doc_undo_len(&h, &doc), 1, "held spinner coalesces");

    // A different value starts a new undo step.
    let old_y = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == npc_id as u16)
        .copied()
        .unwrap()
        .y;
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
        doc: doc.clone(),
        row: 1,
        value: FieldValue::Int(i64::from(old_y + 4)),
    }));
    h.paint();
    h.paint();
    assert_eq!(doc_undo_len(&h, &doc), 2);
    assert!(h.ui()[reset1].is_enabled());

    // Undo reverts only the last value; redo brings it back.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    h.paint();
    let y_now = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == npc_id as u16)
        .copied()
        .unwrap()
        .y;
    assert_eq!(y_now, old_y);
    assert!(!h.ui()[label0].caption().starts_with("Y"));
    h.send(Msg::Menu(MenuMsg::Redo));
    h.paint();
    h.paint();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .npc
            .iter()
            .find(|row| row.id == npc_id as u16)
            .copied()
            .unwrap()
            .y,
        old_y + 4
    );

    // Reset one value and Reset All; each is one undo step.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::ResetField {
        doc: doc.clone(),
        row: 0,
    }));
    h.paint();
    h.paint();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .npc
            .iter()
            .find(|row| row.id == npc_id as u16)
            .copied()
            .unwrap()
            .x,
        default_x
    );
    assert_eq!(h.ui()[label0].caption(), "X (right)");
    assert_eq!(h.ui()[spin0].get_value(), default_x);
    assert!(!h.ui()[reset0].is_enabled());
    h.send(Msg::ClientDrawing(ClientDrawingMsg::ResetAll {
        doc: doc.clone(),
    }));
    h.paint();
    h.paint();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .npc
            .iter()
            .find(|row| row.id == npc_id as u16)
            .copied()
            .unwrap()
            .y,
        old_y
    );
    assert!(!h.ui()[reset0].is_enabled());
    let _ = reset_all;

    // Effect document: per-frame grid edits and marks changed cells.
    let effect_id = gfx_lib::group_entries("gfx024", &project.gfx_ids("gfx024"))
        .first()
        .map(|entry| entry.id)
        .or_else(|| {
            find_target_for_table(&project, "spells", Some("gfx024"))
                .and_then(|(_, key)| key.parse().ok())
        })
        .unwrap_or(1);
    let effect_doc = open_gfx_document(&mut h, "gfx024", effect_id);
    let (grid, effect_group, effect_rows) = {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == effect_doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("effect graphics document");
        let panel = gfx
            .client_drawing
            .as_ref()
            .expect("effect client drawing panel");
        (
            panel.grid.expect("effect frame grid"),
            panel.group,
            panel.rows.len(),
        )
    };
    assert_eq!(effect_rows, 6);
    assert!(h.ui()[effect_group].is_visible());
    assert!(h.ui()[grid].is_visible());
    let original = h.ui()[grid]
        .cell(0, 1)
        .trim()
        .trim_end_matches('*')
        .trim()
        .to_owned();
    let new_x = original.parse::<i64>().unwrap_or(0) + 9;
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetGridField {
        doc: effect_doc.clone(),
        row: 0,
        col: 1,
        value: new_x,
    }));
    h.paint();
    h.paint();
    assert_eq!(h.ui()[grid].cell(0, 1), format!("{new_x} *"));
    let changed = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .effects
        .iter()
        .find(|entry| entry.id == effect_id as u16)
        .expect("effect row");
    assert_eq!(changed.character_offsets[0].x as i64, new_x);
    h.send(Msg::ClientDrawing(ClientDrawingMsg::ResetAll {
        doc: effect_doc.clone(),
    }));
    h.paint();
    h.paint();
    assert!(!h.ui()[grid].cell(0, 1).ends_with('*'));
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .effects
            .iter()
            .find(|entry| entry.id == effect_id as u16)
            .unwrap()
            .character_offsets[0]
            .x as i64,
        default_value(
            &h.app().open.as_ref().unwrap().project.client_tables,
            ClientGroup::Effect,
            &effect_id.to_string(),
            "character_0_x"
        )
        .as_i64()
        .unwrap()
    );
}

#[test]
fn client_drawing_record_previews_npc_item_and_spell() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r7-client-drawing-records", 1024, 768)
    else {
        eprintln!("skipping client_drawing_record_previews: test data is missing");
        return;
    };
    // NPC record preview.
    if let Some((npc_key, graphic)) = find_target_for_table(&project, "npcs", Some("gfx021")) {
        let doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: npc_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        h.paint();
        let (group, hint, label0, spin0) = {
            let editor = w2_editor(&h, &doc);
            let preview = editor.preview.as_ref().expect("npc preview");
            let RecordPreview::Npc(npc) = preview else {
                panic!("npc preview kind");
            };
            let panel = &npc.client_drawing.panel;
            assert!(h.ui()[panel.group].is_visible());
            (
                panel.group,
                panel.hint,
                panel.rows[0].label,
                panel.rows[0].spin,
            )
        };
        let hint_text = h.ui()[hint].caption().to_owned();
        assert!(
            hint_text.starts_with("Used by ") && hint_text.contains("NPC"),
            "npc record hint: {hint_text}"
        );
        let graph_id = graphic.parse::<u16>().unwrap();
        let old_x = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .npc
            .iter()
            .find(|row| row.id == graph_id)
            .copied()
            .unwrap()
            .x;
        h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
            doc: doc.clone(),
            row: 0,
            value: FieldValue::Int(i64::from(old_x + 6)),
        }));
        h.paint();
        h.paint();
        assert_eq!(h.ui()[spin0].get_value(), old_x + 6);
        assert!(h.ui()[label0].caption().ends_with('*'));
        assert!(h.ui()[group].is_visible());
        h.send(Msg::Menu(MenuMsg::Undo));
        h.paint();
        h.paint();
        assert_eq!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .client_tables
                .npc
                .iter()
                .find(|row| row.id == graph_id)
                .copied()
                .unwrap()
                .x,
            old_x
        );
        assert_eq!(h.ui()[label0].caption(), "X (right)");
    }

    // Spell record preview: fields edit the effect entry.
    if let Some((spell_key, graphic)) = find_target_for_table(&project, "spells", Some("gfx024")) {
        let doc = DocKey::Record {
            table: "spells".to_owned(),
            key: spell_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        h.paint();
        let (hint, frame_spin) = {
            let editor = w2_editor(&h, &doc);
            let preview = editor.preview.as_ref().expect("spell preview");
            let RecordPreview::Spell(spell) = preview else {
                panic!("spell preview kind");
            };
            let panel = &spell.client_drawing.panel;
            assert!(h.ui()[panel.group].is_visible());
            (panel.hint, panel.rows[3].spin)
        };
        let hint_text = h.ui()[hint].caption().to_owned();
        assert!(
            hint_text.starts_with("Used by ") && hint_text.ends_with("spells"),
            "spell record hint: {hint_text}"
        );
        let effect_id = graphic.parse::<u16>().unwrap();
        let old_frames = h.ui()[frame_spin].get_value();
        h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
            doc: doc.clone(),
            row: 3,
            value: FieldValue::Int(i64::from(old_frames + 1)),
        }));
        h.paint();
        h.paint();
        assert_eq!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .client_tables
                .effects
                .iter()
                .find(|entry| entry.id == effect_id)
                .unwrap()
                .frames,
            (old_frames + 1) as u32
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        h.paint();
        h.paint();
        assert_eq!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .client_tables
                .effects
                .iter()
                .find(|entry| entry.id == effect_id)
                .unwrap()
                .frames,
            old_frames as u32
        );
    }

    // Item record preview for an equipment doll graphic.
    if let Some((item_key, _)) = find_target_for_table(&project, "items", None) {
        let doc = DocKey::Record {
            table: "items".to_owned(),
            key: item_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        h.paint();
        let editor = w2_editor(&h, &doc);
        if let Some(RecordPreview::Item(item)) = editor.preview.as_ref() {
            let panel = &item.client_drawing.panel;
            assert!(h.ui()[panel.group].is_visible());
            let hint_text = h.ui()[panel.hint].caption().to_owned();
            assert!(
                hint_text.starts_with("Used by ") && hint_text.contains("item"),
                "item record hint: {hint_text}"
            );
        }
    }
}

#[test]
fn client_drawing_document_tabs_edit_undo_resize_and_tree_key() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r7-client-drawing-doc", 1024, 768)
    else {
        eprintln!("skipping client_drawing_document: test data is missing");
        return;
    };
    let doc = DocKey::ClientDrawing;
    assert_eq!(
        crate::documents::encode_document_key(&doc),
        "client-drawing"
    );
    assert_eq!(
        crate::documents::decode_document_key("client-drawing"),
        Some(DocKey::ClientDrawing)
    );
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    assert_eq!(
        document_title(
            h.app().open.as_ref().map(|open| open.project.as_ref()),
            &doc
        ),
        "Client Drawing"
    );
    let (pages, lists, tab_counts) = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.client_drawing.as_ref())
            .expect("client drawing document");
        let rows = drawing.rows.borrow();
        (
            drawing.pages,
            drawing.lists,
            [rows[0].len(), rows[1].len(), rows[2].len()],
        )
    };
    assert_eq!(tab_counts, [8, 28, 5]);
    let _ = pages;
    assert_eq!(h.ui()[lists[0]].len(), 8);
    assert_eq!(h.ui()[lists[1]].len(), 28);
    assert_eq!(h.ui()[lists[2]].len(), 5);

    // Character Poses first row: edit and undo one step.
    let pose_before = project.client_tables.poses[0].offsets.hair.x;
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetDocumentField {
        doc: doc.clone(),
        row: 1,
        axis: 0,
        value: FieldValue::Int(i64::from(pose_before + 12)),
    }));
    h.paint();
    h.paint();
    assert_eq!(
        h.app().open.as_ref().unwrap().project.client_tables.poses[0]
            .offsets
            .hair
            .x,
        pose_before + 12
    );
    let (label0, spin0) = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.client_drawing.as_ref())
            .unwrap();
        (
            drawing.panels[0].rows[1].label,
            drawing.panels[0].rows[1].spin,
        )
    };
    assert!(h.ui()[label0].caption().ends_with('*'));
    assert_eq!(h.ui()[spin0].get_value(), pose_before + 12);
    assert_eq!(doc_undo_len(&h, &doc), 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    h.paint();
    assert_eq!(
        h.app().open.as_ref().unwrap().project.client_tables.poses[0]
            .offsets
            .hair
            .x,
        pose_before
    );
    assert_eq!(h.ui()[label0].caption(), "Hair");

    // Labels tab: select NPC Name Tag and edit its X (marker + preview).
    let (place_row, constant_row) = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.client_drawing.as_ref())
            .unwrap();
        let rows = drawing.rows.borrow();
        let place_row = rows[1]
            .iter()
            .position(|row| row.group == ClientGroup::Place && row.key == PlaceId::NpcName.key())
            .expect("npc name row");
        let constant_row = rows[1]
            .iter()
            .position(|row| {
                row.group == ClientGroup::Constant
                    && row.key == ClientConstant::DamageDigitStep.key()
            })
            .expect("damage digit step row");
        (place_row, constant_row)
    };
    h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
        doc: doc.clone(),
        tab: 1,
    }));
    h.paint();
    h.paint();
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: place_row,
    }));
    h.paint();
    h.paint();
    let old_place_x = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .place(PlaceId::NpcName)
        .x;
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
        doc: doc.clone(),
        row: 0,
        value: FieldValue::Int(i64::from(old_place_x + 8)),
    }));
    h.paint();
    h.paint();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .place(PlaceId::NpcName)
            .x,
        old_place_x + 8
    );
    let label_place = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.client_drawing.as_ref())
            .unwrap();
        drawing.panels[1].rows[0].label
    };
    assert!(h.ui()[label_place].caption().ends_with('*'));
    // Constants live in the same tab and edit through the same panel.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: constant_row,
    }));
    h.paint();
    h.paint();
    let old_step = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .constant(ClientConstant::DamageDigitStep);
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
        doc: doc.clone(),
        row: 0,
        value: FieldValue::Int(old_step + 2),
    }));
    h.paint();
    h.paint();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .constant(ClientConstant::DamageDigitStep),
        old_step + 2
    );

    // Gold tab: edit the second pile's picture.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
        doc: doc.clone(),
        tab: 2,
    }));
    h.paint();
    h.paint();
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 2,
        row: 1,
    }));
    h.paint();
    h.paint();
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
        doc: doc.clone(),
        row: 1,
        value: FieldValue::Int(142),
    }));
    h.paint();
    h.paint();
    assert_eq!(
        h.app().open.as_ref().unwrap().project.client_tables.gold[1].graphic,
        142
    );
    let gold_label = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.client_drawing.as_ref())
            .unwrap();
        drawing.panels[2].rows[1].label
    };
    assert!(h.ui()[gold_label].caption().ends_with('*'));

    // Resizing reflows the document and keeps the panel inside the page.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::Resize {
        doc: doc.clone(),
        width: 1600,
        height: 900,
    }));
    h.paint();
    h.paint();
    let drawing = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.client_drawing.as_ref())
        .unwrap();
    let width = drawing.width.get();
    assert_eq!(width, 1600, "document received resize width");
    let pages_rect = h.widget_rect(drawing.pages).expect("pages visible");
    let panel_rect = h
        .widget_rect(drawing.panels[2].group)
        .expect("gold panel visible");
    assert!(
        panel_rect.x >= pages_rect.x && panel_rect.right() <= pages_rect.right(),
        "panel fits inside tabs: {panel_rect:?} vs {pages_rect:?}"
    );
}

#[test]
fn r7_drag_point1_library_documents_show_live_client_view_and_toolbar() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r7-drag-point1-lib", 1024, 768)
    else {
        eprintln!("skipping r7_drag_point1: test data is missing");
        return;
    };
    if !project.graphics.files.contains_key("gfx021")
        || !project.graphics.files.contains_key("gfx024")
    {
        eprintln!("skipping r7_drag_point1: graphics test data is missing");
        return;
    }
    let Some((_, npc_graphic)) = find_target_for_table(&project, "npcs", Some("gfx021")) else {
        eprintln!("skipping r7_drag_point1: no NPC graphic");
        return;
    };
    let npc_id = npc_graphic.parse::<u32>().expect("npc id");
    let doc = open_gfx_document(&mut h, "gfx021", npc_id);
    let (preview, panel_group) = {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("graphics document");
        (
            gfx.preview,
            gfx.client_drawing.as_ref().expect("panel").group,
        )
    };
    // The Client View with its toolbar replaces the old small preview.
    for name in [
        "Client View Zoom",
        "Client Zoom In",
        "Client Zoom Out",
        "Client Fit",
        "Client Grid",
        "Client Play",
        "Client Direction Down",
        "Client Direction Left",
        "Client Direction Up",
        "Client Direction Right",
        "Map and Coordinates",
        "Random Place",
    ] {
        let button = h
            .find::<bevel::Button<Msg>>(name)
            .unwrap_or_else(|| panic!("library Client View toolbar button {name}"));
        assert!(h.widget_rect(button).is_some(), "{name} visible");
    }
    let scene = h.ui()[preview].renderer().scene().clone();
    assert!(
        scene.sprites.iter().any(|sprite| sprite.src.gfx == 3),
        "the Client View draws the real map background"
    );
    let before: Vec<(i32, i32)> = scene
        .sprites
        .iter()
        .filter(|sprite| sprite.src.gfx == 21)
        .map(|sprite| sprite.dst)
        .collect();
    assert!(
        !before.is_empty(),
        "the NPC frame is drawn in the Client View"
    );
    let old_x = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == npc_id as u16)
        .copied()
        .unwrap()
        .x;
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
        doc: doc.clone(),
        row: 0,
        value: FieldValue::Int(i64::from(old_x + 12)),
    }));
    h.paint();
    h.paint();
    let after: Vec<(i32, i32)> = h.ui()[preview]
        .renderer()
        .scene()
        .sprites
        .iter()
        .filter(|sprite| sprite.src.gfx == 21)
        .map(|sprite| sprite.dst)
        .collect();
    assert_ne!(before, after, "changing the number moves the view at once");
    let preview_rect = h.widget_rect(preview).expect("Client View visible");
    let panel_rect = h
        .widget_rect(panel_group)
        .expect("Client Drawing panel visible");
    assert!(
        preview_rect.bottom() <= panel_rect.y,
        "view above the Client Drawing fields: {preview_rect:?} / {panel_rect:?}"
    );
    assert!(
        panel_rect.right() <= 1024 && panel_rect.bottom() <= 768,
        "fields fit 1024x768: {panel_rect:?}"
    );

    // Effects get the same Client View plus the On Character / On NPC choice
    // and a frame grid tall enough for at least six rows.
    let effect_id = gfx_lib::group_entries("gfx024", &project.gfx_ids("gfx024"))
        .into_iter()
        .find(|entry| {
            project
                .client_tables
                .effect(entry.id.saturating_sub(1) as u8)
                .is_some_and(|row| row.frames >= 6)
        })
        .map(|entry| entry.id)
        .unwrap_or(1);
    let effect_doc = open_gfx_document(&mut h, "gfx024", effect_id);
    {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == effect_doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("effect document");
        let panel = gfx.client_drawing.as_ref().expect("effect panel");
        let grid = panel.grid.expect("frame grid");
        let grid_rect = h.widget_rect(grid).expect("frame grid visible");
        assert!(
            grid_rect.height >= 6 * 16 + 16,
            "the effect frame grid shows at least six rows: {grid_rect:?}"
        );
    }
    let target = h
        .find::<bevel::ComboBox<Msg>>("Effect Target")
        .expect("On Character / On NPC choice");
    assert_eq!(h.ui()[target].len(), 2);
}

fn find_offset_point(
    h: &mut Harness<App>,
    doc: &DocKey,
    view: bevel::Handle<bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>>,
    want: impl Fn(&crate::client_view::OffsetHit) -> bool,
) -> Option<Point> {
    h.paint();
    let rect = h.widget_rect(view)?;
    let project = h.app().open.as_ref()?.project.clone();
    let source = h.app().bitmaps.clone()?;
    let tables = source.client_tables();
    let outfit = source.project_outfit();
    let document = h.app().documents.iter().find(|d| &d.key == doc)?;
    let (state, subject) = if let Some(gfx) = document.gfx.as_ref() {
        (
            &gfx.client_state,
            crate::gfx_doc::client_subject_for(gfx, &tables),
        )
    } else if let Some(paint) = document.paint.as_ref() {
        (
            &paint.client_state,
            crate::gfx_paint_doc::client_subject(paint, &project),
        )
    } else {
        let drawing = document.client_drawing.as_ref()?;
        (
            &drawing.client_state,
            crate::client_drawing::client_subject_for(drawing, &project, &source),
        )
    };
    let subject = subject?;
    for y in (4..(rect.height - 4)).step_by(6) {
        for x in (4..(rect.width - 4)).step_by(6) {
            if let Some(hit) = state.offset_hit(&project, &source, &subject, &outfit, (x, y), false)
                && want(&hit)
            {
                return Some(Point::new(rect.x + x, rect.y + y));
            }
        }
    }
    None
}

fn drag_steps(h: &mut Harness<App>, from: Point, dx: i32, dy: i32, shift: bool) -> Point {
    let to = Point::new(from.x + dx, from.y + dy);
    h.pointer_move(from);
    if shift {
        h.hold_shift(true);
    }
    h.mouse_button(bevel::MouseButton::Left, true);
    h.pointer_move(to);
    h.paint();
    h.mouse_button(bevel::MouseButton::Left, false);
    if shift {
        h.hold_shift(false);
    }
    to
}

#[test]
fn r7_drag_point2_drag_offsets_snap_status_undo_cancel_mirror_effect_and_labels() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag-point2", 1024, 768)
    else {
        eprintln!("skipping r7_drag_point2: test data is missing");
        return;
    };
    if !project.graphics.files.contains_key("gfx021")
        || !project.graphics.files.contains_key("gfx024")
    {
        eprintln!("skipping r7_drag_point2: graphics test data is missing");
        return;
    }
    let Some((_npc_key, npc_graphic)) = find_target_for_table(&project, "npcs", Some("gfx021"))
    else {
        eprintln!("skipping r7_drag_point2: no NPC graphic");
        return;
    };
    let npc_id = npc_graphic.parse::<u16>().expect("npc id");
    let doc = open_gfx_document(&mut h, "gfx021", npc_id as u32);
    h.send(Msg::Gfx(GfxMsg::DocAnimate {
        doc: doc.clone(),
        animate: false,
    }));
    h.paint();
    let preview = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.gfx.as_ref())
        .expect("gfx doc")
        .preview;
    let from = find_offset_point(&mut h, &doc, preview, |hit| {
        hit.group == ClientGroup::Npc && !hit.label.contains("Name Tag")
    })
    .expect("the NPC figure is draggable");
    let hint = |h: &mut Harness<App>| -> String {
        h.paint();
        h.app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.gfx.as_ref())
            .unwrap()
            .client_state
            .hovered_offset()
            .map(|hit| hit.label.clone())
            .unwrap_or_default()
    };
    let label = hint(&mut h);
    // Hover shows a hand cursor and a thin outline.
    h.pointer_move(from);
    h.paint();
    assert_eq!(h.cursor(), bevel::Cursor::Grab);
    assert!(
        !h.ui()[preview].renderer().scene().lines.is_empty(),
        "hovering draws an outline"
    );
    let old = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == npc_id)
        .copied()
        .unwrap();
    let undo_before = doc_undo_len(&h, &doc);
    // At 100% a 20x10 screen drag moves 20x10 game pixels.
    drag_steps(&mut h, from, 20, 10, false);
    let row = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == npc_id)
        .copied()
        .unwrap();
    assert_eq!((row.x, row.y), (old.x + 20, old.y + 10));
    let status = status_message_text(&mut h);
    assert!(
        status.contains(&label)
            && status.contains(&format!("X {}", old.x + 20))
            && status.contains(&format!("Y {}", old.y + 10)),
        "status during/after drag: {status:?} (label {label:?})"
    );
    assert_eq!(
        doc_undo_len(&h, &doc),
        undo_before + 1,
        "one drag is one undo step"
    );
    // The number fields follow the drag.
    let spin0 = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.gfx.as_ref())
        .and_then(|g| g.client_drawing.as_ref())
        .unwrap()
        .rows[0]
        .spin;
    assert_eq!(h.ui()[spin0].get_value(), old.x + 20);
    // A click without movement changes nothing.
    h.pointer_move(from);
    h.mouse_button(bevel::MouseButton::Left, true);
    h.mouse_button(bevel::MouseButton::Left, false);
    h.paint();
    assert!(!h.app().documents.is_empty());
    assert_eq!(doc_undo_len(&h, &doc), undo_before + 1);
    // Undo restores the original offsets.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    let restored = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == npc_id)
        .copied()
        .unwrap();
    assert_eq!((restored.x, restored.y), (old.x, old.y));

    // Esc cancels a drag and leaves no undo step.
    let from = find_offset_point(&mut h, &doc, preview, |hit| {
        hit.group == ClientGroup::Npc && !hit.label.contains("Name Tag")
    })
    .expect("figure");
    let undo_before = doc_undo_len(&h, &doc);
    h.pointer_move(from);
    h.mouse_button(bevel::MouseButton::Left, true);
    h.pointer_move(Point::new(from.x + 20, from.y));
    h.paint();
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.mouse_button(bevel::MouseButton::Left, false);
    h.paint();
    let after_cancel = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == npc_id)
        .copied()
        .unwrap();
    assert_eq!((after_cancel.x, after_cancel.y), (old.x, old.y));
    assert!(
        doc_undo_len(&h, &doc) <= undo_before,
        "canceling records no extra undo step"
    );

    // Mirrored directions: the figure follows the pointer, stored x flips sign.
    for (direction, x_sign) in [
        (eostudio_render::Direction::Down, 1),
        (eostudio_render::Direction::Left, 1),
        (eostudio_render::Direction::Up, -1),
        (eostudio_render::Direction::Right, -1),
    ] {
        h.send(Msg::Gfx(GfxMsg::DocDirection {
            doc: doc.clone(),
            direction,
        }));
        h.paint();
        let before = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .npc
            .iter()
            .find(|row| row.id == npc_id)
            .copied()
            .unwrap();
        let point = find_offset_point(&mut h, &doc, preview, |hit| {
            hit.group == ClientGroup::Npc && !hit.label.contains("Name Tag")
        })
        .unwrap_or_else(|| panic!("figure in {direction:?}"));
        drag_steps(&mut h, point, 12, 8, false);
        let after = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .npc
            .iter()
            .find(|row| row.id == npc_id)
            .copied()
            .unwrap();
        assert_eq!(
            (after.x - before.x, after.y - before.y),
            (12 * x_sign, 8),
            "direction {direction:?}"
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        h.paint();
    }
    h.send(Msg::Gfx(GfxMsg::DocDirection {
        doc: doc.clone(),
        direction: eostudio_render::Direction::Down,
    }));

    // Name tag drag edits name_height (up/down only).
    let tag_point = find_offset_point(&mut h, &doc, preview, |hit| hit.label.contains("Name Tag"))
        .expect("name tag handle");
    let before = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == npc_id)
        .copied()
        .unwrap();
    drag_steps(&mut h, tag_point, 12, -10, false);
    let after = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == npc_id)
        .copied()
        .unwrap();
    assert_eq!(after.x, before.x);
    assert_eq!(after.name_height, before.name_height + 10);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

    // Effects: drag one frame, Shift drags every frame, and On NPC uses npc offsets.
    let effect_id = gfx_lib::group_entries("gfx024", &project.gfx_ids("gfx024"))
        .into_iter()
        .map(|entry| entry.id)
        .find(|id| {
            project
                .client_tables
                .effect(id.saturating_sub(1) as u8)
                .is_some_and(|row| row.frames >= 2)
        })
        .unwrap_or(1);
    let effect_doc = open_gfx_document(&mut h, "gfx024", effect_id);
    h.send(Msg::Gfx(GfxMsg::DocPlay {
        doc: effect_doc.clone(),
        playing: false,
    }));
    h.paint();
    let effect_view = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == effect_doc)
        .and_then(|d| d.gfx.as_ref())
        .unwrap()
        .preview;
    let effect_point = find_offset_point(&mut h, &effect_doc, effect_view, |hit| {
        hit.group == ClientGroup::Effect
    })
    .expect("effect handle");
    let before = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .effects
        .iter()
        .find(|row| row.id == effect_id as u16)
        .unwrap()
        .clone();
    drag_steps(&mut h, effect_point, 8, 4, false);
    let after = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .effects
        .iter()
        .find(|row| row.id == effect_id as u16)
        .unwrap()
        .clone();
    assert_eq!(
        after.character_offsets[0].x,
        before.character_offsets[0].x + 8
    );
    assert_eq!(
        after.character_offsets[0].y,
        before.character_offsets[0].y + 4
    );
    if after.character_offsets.len() > 1 {
        assert_eq!(after.character_offsets[1], before.character_offsets[1]);
    }
    h.send(Msg::ClientDrawing(ClientDrawingMsg::ResetAll {
        doc: effect_doc.clone(),
    }));
    h.paint();
    let effect_point = find_offset_point(&mut h, &effect_doc, effect_view, |hit| {
        hit.group == ClientGroup::Effect
    })
    .expect("effect handle after reset");
    let before = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .effects
        .iter()
        .find(|row| row.id == effect_id as u16)
        .unwrap()
        .clone();
    drag_steps(&mut h, effect_point, 8, 4, true);
    let after = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .effects
        .iter()
        .find(|row| row.id == effect_id as u16)
        .unwrap()
        .clone();
    for (frame, (old, new)) in before
        .character_offsets
        .iter()
        .zip(after.character_offsets.iter())
        .enumerate()
    {
        assert_eq!(
            (new.x - old.x, new.y - old.y),
            (8, 4),
            "Shift drags all frames: frame {frame}"
        );
    }
    // Reset to Client Default through the reset command restores the table.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::ResetOffset {
        doc: effect_doc.clone(),
        group: ClientGroup::Effect,
        key: effect_id.to_string(),
        fields: vec!["character_0_x".to_owned(), "character_0_y".to_owned()],
    }));
    h.paint();
    let reset = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .effects
        .iter()
        .find(|row| row.id == effect_id as u16)
        .unwrap()
        .clone();
    assert_eq!(
        reset.character_offsets[0],
        default_value(
            &h.app().open.as_ref().unwrap().project.client_tables,
            ClientGroup::Effect,
            &effect_id.to_string(),
            "character_0_x"
        )
        .as_i64()
        .map(|x| eostudio_core::client_tables::Point::new(x as i32, reset.character_offsets[0].y))
        .unwrap()
    );
    h.send(Msg::Gfx(GfxMsg::DocEffectTarget {
        doc: effect_doc.clone(),
        on_npc: true,
    }));
    h.paint();
    let on_npc = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == effect_doc)
        .and_then(|d| d.gfx.as_ref())
        .unwrap();
    assert_eq!(on_npc.effect_target, crate::client_view::EffectTarget::Npc);
}

#[test]
fn r7_drag_point3_client_drawing_dressed_pose_layers_labels_gold_and_plain_words() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag-point3", 1024, 768)
    else {
        eprintln!("skipping r7_drag_point3: test data is missing");
        return;
    };
    let doc = DocKey::ClientDrawing;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let (preview, lists, row_count, panel_hint, side_combo, gender_combo) = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .expect("drawing doc");
        (
            drawing.preview,
            drawing.lists,
            drawing.rows.borrow()[0].len(),
            drawing.panels[0].hint,
            drawing.pose_side_combo.expect("side choice"),
            drawing.pose_gender_combo.expect("gender choice"),
        )
    };
    assert_eq!(row_count, 8, "one row per action");
    assert_eq!(h.ui()[lists[0]].len(), 8);
    assert!(h.widget_rect(side_combo).is_some());
    assert!(h.widget_rect(gender_combo).is_some());
    let labels: Vec<String> = (0..8).map(|row| h.ui()[lists[0]].text(row)).collect();
    assert_eq!(
        labels,
        [
            "Stand", "Walk", "Attack 1", "Attack 2", "Ranged", "Cast", "Chair", "Floor"
        ]
    );
    assert!(
        !h.ui()[panel_hint]
            .caption()
            .contains("Shared by both genders"),
        "pose hint: {}",
        h.ui()[panel_hint].caption()
    );
    assert!(
        h.find::<bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>>("Client View")
            .is_some(),
        "the poses tab shows the Client View"
    );
    // The dressed figure has a composed character cell that differs from a
    // naked, bald figure.
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let scene = h.ui()[preview].renderer().scene().clone();
    let cell_src = scene
        .sprites
        .iter()
        .find(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
        .expect("dressed figure cell")
        .src;
    let dressed = source
        .pixels(cell_src)
        .expect("dressed pixels")
        .pixels
        .clone();
    let naked = eostudio_render::character_sprites(
        eostudio_render::Appearance::new(eostudio_render::Gender::Female),
        eostudio_render::Equipment::none(),
        eostudio_render::Direction::Down,
        eostudio_render::CharacterAction::Stand,
        0,
        (0, 0),
        &source,
    );
    let naked_src = naked[0].src;
    let naked_pixels = source
        .pixels(naked_src)
        .expect("naked pixels")
        .pixels
        .clone();
    assert_ne!(
        dressed, naked_pixels,
        "the Character Poses figure is dressed"
    );

    // Side, gender and action follow the picked pose.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 0,
        row: 1,
    }));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::PoseSide {
        doc: doc.clone(),
        row: 1,
    }));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::PoseGender {
        doc: doc.clone(),
        row: 1,
    }));
    h.paint();
    let target = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        crate::client_drawing::current_target(drawing, &project).expect("pose target")
    };
    assert_eq!(target.key, "walk.back.male");
    let subject = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        crate::client_drawing::client_subject_for(drawing, &project, &source).expect("pose subject")
    };
    match subject {
        crate::client_view::ClientSubject::Pose {
            pose,
            side,
            gender,
            direction,
            ..
        } => {
            assert_eq!(pose, eostudio_core::client_tables::PoseAction::Walk);
            assert_eq!(side, eostudio_core::client_tables::PoseSide::Back);
            assert_eq!(gender, eostudio_core::client_tables::PoseGender::Male);
            assert_eq!(direction, eostudio_render::Direction::Left);
        }
        _ => panic!("expected pose subject"),
    }

    // Click a non-whole row first so layer hits are active.
    let hair_row_label = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        drawing.panels[0].rows[2].label
    };
    h.click_widget(hair_row_label);
    h.paint();

    // Click a layer: it becomes the outlined layer and its numbers are picked.
    let doc_for_click = doc.clone();
    let search = |h: &mut Harness<App>| -> Option<Point> {
        let rect = h.widget_rect(preview)?;
        let project = h.app().open.as_ref()?.project.clone();
        let source = h.app().bitmaps.clone()?;
        let outfit = source.project_outfit();
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc_for_click)
            .and_then(|d| d.client_drawing.as_ref())?;
        let subject = crate::client_drawing::client_subject_for(drawing, &project, &source)?;
        for y in (4..(rect.height - 4)).step_by(2) {
            for x in (4..(rect.width - 4)).step_by(2) {
                if let Some(hit) = drawing.client_state.offset_hit(
                    &project,
                    &source,
                    &subject,
                    &outfit,
                    (x, y),
                    false,
                ) && hit.label == "Armor"
                {
                    return Some(Point::new(rect.x + x, rect.y + y));
                }
            }
        }
        None
    };
    let armor_point = search(&mut h).expect("armor layer in the view");
    h.pointer_move(armor_point);
    h.paint();
    h.mouse_button(bevel::MouseButton::Left, true);
    h.mouse_button(bevel::MouseButton::Left, false);
    h.paint();
    let (armor_spin, selected_layer) = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        let selected = drawing.selected_pose_layer.borrow().clone();
        (drawing.panels[0].rows[5].spin, selected)
    };
    let lines = h.ui()[preview].renderer().scene().lines.len();
    assert_eq!(selected_layer.as_deref(), Some("armor"));
    assert!(h.widget_rect(armor_spin).is_some());
    assert!(h.has_focus(armor_spin), "clicking a layer picks its fields");
    assert!(lines > 0, "the picked layer is outlined");
    // Editing the outlined layer's number keeps it outlined live.
    let pose_index = |h: &Harness<App>| {
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .poses
            .iter()
            .position(|row| {
                row.action == eostudio_core::client_tables::PoseAction::Walk
                    && row.side == eostudio_core::client_tables::PoseSide::Back
                    && row.gender == eostudio_core::client_tables::PoseGender::Male
            })
            .expect("walk back male pose")
    };
    let index = pose_index(&h);
    let armor_before = h.app().open.as_ref().unwrap().project.client_tables.poses[index]
        .offsets
        .armor
        .x;
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
        doc: doc.clone(),
        row: 6,
        value: FieldValue::Int(i64::from(armor_before + 4)),
    }));
    h.paint();
    h.paint();
    let armor_after = h.app().open.as_ref().unwrap().project.client_tables.poses[index]
        .offsets
        .armor
        .x;
    let drawing_sprites = h.ui()[preview].renderer().scene().lines.len();
    assert_eq!(armor_after, armor_before + 4);
    assert!(drawing_sprites > 0);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

    // Labels tab shows all four label kinds and dragging edits the focused one.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
        doc: doc.clone(),
        tab: 1,
    }));
    h.paint();
    let (health_row, player_name_row, npc_name_row) = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        let rows = drawing.rows.borrow();
        (
            rows[1]
                .iter()
                .position(|row| row.key == PlaceId::NpcHealth.key())
                .unwrap(),
            rows[1]
                .iter()
                .position(|row| row.key == PlaceId::PlayerName.key())
                .unwrap(),
            rows[1]
                .iter()
                .position(|row| row.key == PlaceId::NpcName.key())
                .unwrap(),
        )
    };
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: npc_name_row,
    }));
    h.paint();
    let label_scene = h.ui()[preview].renderer().scene().clone();
    let label_pictures = label_scene
        .sprites
        .iter()
        .filter(|sprite| {
            sprite.src.gfx == eostudio_render::map::EDITOR_MARKER_GFX && sprite.src.id >= 1_000_000
        })
        .count();
    assert!(
        label_pictures >= 1,
        "the picked name tag is drawn as text: {label_pictures} pictures"
    );
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: health_row,
    }));
    h.paint();
    let health_point = find_offset_point(&mut h, &doc, preview, |hit| {
        hit.group == ClientGroup::Place && hit.key == PlaceId::NpcHealth.key()
    })
    .expect("health bar handle");
    let old_health = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .place(PlaceId::NpcHealth);
    drag_steps(&mut h, health_point, 12, 8, false);
    let new_health = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .place(PlaceId::NpcHealth);
    assert_ne!((new_health.x, new_health.y), (old_health.x, old_health.y));
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    // Player labels switch the sample actor.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: player_name_row,
    }));
    h.paint();
    let player_subject = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        crate::client_drawing::client_subject_for(drawing, &project, &source).unwrap()
    };
    assert!(matches!(
        player_subject,
        crate::client_view::ClientSubject::Labels {
            actor: crate::client_view::LabelActor::Player,
            ..
        }
    ));

    // Gold tab: the piles lie side by side on the ground.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
        doc: doc.clone(),
        tab: 2,
    }));
    h.paint();
    let scene = h.ui()[preview].renderer().scene().clone();
    let mut piles: Vec<(i32, i32)> = scene
        .sprites
        .iter()
        .filter(|sprite| sprite.src.gfx == 23)
        .map(|sprite| sprite.dst)
        .collect();
    piles.sort();
    piles.dedup();
    assert!(
        piles.len() >= 3,
        "the gold piles are drawn side by side: {piles:?}"
    );
    assert!(
        piles.windows(2).any(|pair| pair[0].0 != pair[1].0),
        "gold piles differ horizontally: {piles:?}"
    );
}

#[test]
fn r7_drag_point4_swing_effect_and_deterministic_character_flicker() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag-point4", 1024, 768)
    else {
        eprintln!("skipping r7_drag_point4: test data is missing");
        return;
    };
    if !project.graphics.files.contains_key("gfx017")
        || !project.graphics.files.contains_key("gfx024")
    {
        eprintln!("skipping r7_drag_point4: graphics test data is missing");
        return;
    }
    // Weapon library preview: the Attack action shows the weapon's swing.
    let weapon = gfx_lib::group_entries("gfx017", &project.gfx_ids("gfx017"))
        .into_iter()
        .find(|entry| {
            project
                .client_tables
                .weapon(i64::from(entry.id))
                .is_some_and(|row| !row.ranged && row.swing_effect > 0)
        });
    if let Some(entry) = weapon {
        let doc = open_gfx_document(&mut h, "gfx017", entry.id);
        h.send(Msg::Gfx(GfxMsg::DocAction {
            doc: doc.clone(),
            row: 2,
        }));
        h.send(Msg::Gfx(GfxMsg::DocDirection {
            doc: doc.clone(),
            direction: eostudio_render::Direction::Left,
        }));
        let view = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.gfx.as_ref())
            .unwrap()
            .preview;
        let mut saw_swing = false;
        for _ in 0..24 {
            h.send(Msg::Gfx(GfxMsg::DocFrame {
                doc: doc.clone(),
                since: Duration::from_millis(120),
            }));
            h.paint();
            if h.ui()[view]
                .renderer()
                .scene()
                .sprites
                .iter()
                .any(|sprite| sprite.src == eostudio_render::BitmapRef::new(2, 140))
            {
                saw_swing = true;
                break;
            }
        }
        assert!(
            saw_swing,
            "the weapon Attack preview draws the swing effect"
        );
    }

    // Item equipment preview: Attack shows the weapon swing too.
    let weapon_item = project.tables.get("items").and_then(|items| {
        items.iter().find_map(|(key, record)| {
            let kind = project.item_paperdoll(record)?;
            if kind != gfx_lib::SheetKind::Weapon {
                return None;
            }
            let value = project.item_doll_graphic(record)?;
            project
                .client_tables
                .weapon(value)
                .is_some_and(|row| !row.ranged && row.swing_effect > 0)
                .then(|| key.clone())
        })
    });
    if let Some(key) = weapon_item {
        let doc = DocKey::Record {
            table: "items".to_owned(),
            key,
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        h.paint();
        h.send(Msg::Preview(PreviewMsg::ItemDirection {
            doc: doc.clone(),
            direction: eostudio_render::Direction::Left,
        }));
        h.send(Msg::Preview(PreviewMsg::ItemAction {
            doc: doc.clone(),
            action: eostudio_render::CharacterAction::Attack,
        }));
        h.paint();
        let view = {
            let editor = w2_editor(&h, &doc);
            let RecordPreview::Item(item) = editor.preview.as_ref().expect("item preview") else {
                panic!("item preview");
            };
            item.character_viewport
        };
        assert!(
            h.ui()[view]
                .renderer()
                .scene()
                .sprites
                .iter()
                .any(|sprite| sprite.src == eostudio_render::BitmapRef::new(2, 140)),
            "the item Attack preview draws the weapon swing"
        );
    }

    // Flicker of the three player-only effects uses the clock passed from
    // outside: same clock, same picture; a later pass changes it on a
    // character but not on an NPC.
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let outfit = source.project_outfit();
    for graphic in [20i64, 22, 24] {
        let subject = crate::client_view::ClientSubject::Effect {
            graphic,
            frame: 0,
            direction: eostudio_render::Direction::Down,
            target: crate::client_view::EffectTarget::Character,
        };
        let mut view = crate::client_view::ClientView::new();
        let place = view.resolved_place(&project);
        view.place = place;
        view.clock = eostudio_render::Clock::from_ticks(0);
        let even_a = view.build_scene(&project, &source, &subject, &outfit);
        let even_b = view.build_scene(&project, &source, &subject, &outfit);
        assert_eq!(even_a.scene.sprites, even_b.scene.sprites);
        view.clock = eostudio_render::Clock::from_ticks(20);
        let odd = view.build_scene(&project, &source, &subject, &outfit);
        assert_ne!(
            even_a.scene.sprites, odd.scene.sprites,
            "effect graphic {graphic} flickers on a character with the outside clock"
        );
        let npc_subject = crate::client_view::ClientSubject::Effect {
            graphic,
            frame: 0,
            direction: eostudio_render::Direction::Down,
            target: crate::client_view::EffectTarget::Npc,
        };
        view.clock = eostudio_render::Clock::from_ticks(0);
        let npc_even = view.build_scene(&project, &source, &npc_subject, &outfit);
        view.clock = eostudio_render::Clock::from_ticks(20);
        let npc_odd = view.build_scene(&project, &source, &npc_subject, &outfit);
        assert_eq!(
            npc_even.scene.sprites, npc_odd.scene.sprites,
            "effect graphic {graphic} does not flicker on an NPC"
        );
    }
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_client_view_drag_step_keeps_map_cached() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag-perf", 1024, 768)
    else {
        eprintln!("skipping perf_client_view_drag_step: test data is missing");
        return;
    };
    let Some((_, npc_graphic)) = find_target_for_table(&project, "npcs", Some("gfx021")) else {
        eprintln!("skipping perf_client_view_drag_step: no NPC graphic");
        return;
    };
    let npc_id = npc_graphic.parse::<u16>().expect("npc id");
    let doc = open_gfx_document(&mut h, "gfx021", npc_id as u32);
    h.paint();
    let preview = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.gfx.as_ref())
        .unwrap()
        .preview;
    let point = find_offset_point(&mut h, &doc, preview, |hit| {
        hit.group == ClientGroup::Npc && !hit.label.contains("Name Tag")
    })
    .expect("figure");
    let stats = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.gfx.as_ref())
        .unwrap()
        .client_state
        .stats();
    h.pointer_move(point);
    h.mouse_button(bevel::MouseButton::Left, true);
    const WARMUP: usize = 3;
    const MOVES: usize = 20;
    let mut steps = Vec::with_capacity(MOVES);
    let mut move_steps = Vec::with_capacity(MOVES);
    let mut render_steps = Vec::with_capacity(MOVES);
    for index in 0..(WARMUP + MOVES) {
        let target = Point::new(point.x + index as i32 + 1, point.y + index as i32 / 2);
        let started = Instant::now();
        h.pointer_move(target);
        let moved = started.elapsed().as_secs_f64() * 1000.0;
        let started_render = Instant::now();
        h.paint();
        let rendered = started_render.elapsed().as_secs_f64() * 1000.0;
        let elapsed = moved + rendered;
        if index >= WARMUP {
            steps.push(elapsed);
            move_steps.push(moved);
            render_steps.push(rendered);
        }
    }
    h.mouse_button(bevel::MouseButton::Left, false);
    h.paint();
    let avg = steps.iter().sum::<f64>() / steps.len().max(1) as f64;
    let max = steps.iter().copied().fold(0.0, f64::max);
    let after = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.gfx.as_ref())
        .unwrap()
        .client_state
        .stats();
    let move_avg = move_steps.iter().sum::<f64>() / move_steps.len().max(1) as f64;
    let render_avg = render_steps.iter().sum::<f64>() / render_steps.len().max(1) as f64;
    eprintln!(
        "perf client view drag step: avg {avg:.3} ms max {max:.3} ms (move {move_avg:.3}, render {render_avg:.3}); map builds {} -> {}",
        stats.map_builds, after.map_builds
    );
    assert_eq!(
        after.map_builds, stats.map_builds,
        "a drag step reuses the cached map scene"
    );
    assert_eq!(after.scene_builds, stats.scene_builds);
    perf_budget("client view drag step", avg, 8.0, true);
}

#[test]
fn r7_drag2_point1_client_drawing_layout_view_export_compact_fields_and_wide_library() {
    for (width, height, size) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("r7-drag2-point1-{size}"), width, height)
        else {
            eprintln!("skipping r7_drag2_point1: test data is missing");
            return;
        };
        let doc = DocKey::ClientDrawing;
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        h.paint();
        let (
            pages,
            preview,
            export,
            side_label,
            side_combo,
            gender_label,
            gender_combo,
            panel,
            list,
        ) = {
            let drawing = h
                .app()
                .documents
                .iter()
                .find(|d| d.key == doc)
                .and_then(|d| d.client_drawing.as_ref())
                .expect("drawing doc");
            (
                drawing.pages,
                drawing.preview,
                drawing.export_button,
                drawing.pose_side_label.expect("side label"),
                drawing.pose_side_combo.expect("side combo"),
                drawing.pose_gender_label.expect("gender label"),
                drawing.pose_gender_combo.expect("gender combo"),
                drawing.panels[0].group,
                drawing.lists[0],
            )
        };
        let pages_rect = h.widget_rect(pages).expect("pages");
        let preview_rect = h.widget_rect(preview).expect("view");
        let export_rect = h.widget_rect(export).expect("export");
        let panel_rect = h.widget_rect(panel).expect("panel");
        let list_rect = h.widget_rect(list).expect("list");
        assert!(
            (300..=345).contains(&pages_rect.width),
            "left column is 300-340 px at {size}: {pages_rect:?}"
        );
        assert!(
            preview_rect.height >= pages_rect.height - 40,
            "the view fills the document height at {size}: {preview_rect:?} / {pages_rect:?}"
        );
        assert!(
            preview_rect.width >= 330,
            "the view is at least 330 px wide at {size}: {preview_rect:?}"
        );
        assert!(
            preview_rect.x >= pages_rect.right(),
            "view next to the left column at {size}: {preview_rect:?} / {pages_rect:?}"
        );
        assert!(
            export_rect.right() <= pages_rect.right() + 2
                && export_rect.y >= list_rect.bottom() - 2
                && export_rect.width <= 220,
            "Export sits under the list in the left column, not a bar under the view: {export_rect:?} list {list_rect:?} view {preview_rect:?}"
        );
        assert!(
            panel_rect.right() <= pages_rect.right() + 2,
            "numbers sit in the left column: {panel_rect:?} / {pages_rect:?}"
        );
        let side_label_rect = h.widget_rect(side_label).expect("side label");
        let side_combo_rect = h.widget_rect(side_combo).expect("side combo");
        let gender_label_rect = h.widget_rect(gender_label).expect("gender label");
        let gender_combo_rect = h.widget_rect(gender_combo).expect("gender combo");
        assert!(
            side_label_rect.right() + 2 <= side_combo_rect.x
                && gender_label_rect.right() + 2 <= gender_combo_rect.x,
            "choice labels clear their boxes at {size}: side {side_label_rect:?}/{side_combo_rect:?} gender {gender_label_rect:?}/{gender_combo_rect:?}"
        );
        assert_eq!(side_combo_rect.x, gender_combo_rect.x, "choices align");

        // Compact numbers: one row per part, name once.
        let first_label_handle = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap()
            .panels[0]
            .rows[0]
            .label;
        let first_label = h.ui()[first_label_handle].caption().to_owned();
        assert_eq!(first_label, "Whole Figure");
        let labels: Vec<String> = {
            let handles: Vec<_> = h
                .app()
                .documents
                .iter()
                .find(|d| d.key == doc)
                .and_then(|d| d.client_drawing.as_ref())
                .unwrap()
                .panels[0]
                .rows
                .iter()
                .map(|row| row.label)
                .collect();
            handles
                .into_iter()
                .map(|handle| h.ui()[handle].caption().to_owned())
                .filter(|caption| !caption.is_empty())
                .collect()
        };
        assert!(labels.iter().any(|label| label == "Hair"), "{labels:?}");
        let reset_handle = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap()
            .panels[0]
            .rows[0]
            .reset;
        let reset_rect = h.widget_rect(reset_handle).expect("row reset");
        assert!(
            reset_rect.width <= 48,
            "one small reset per row at {size}: {reset_rect:?}"
        );

        // Library document right column grows to about 40% at 1920.
        let Some((_, npc_graphic)) = find_target_for_table(&project, "npcs", Some("gfx021")) else {
            continue;
        };
        let npc_id = npc_graphic.parse::<u32>().expect("npc id");
        let _npc_doc = open_gfx_document(&mut h, "gfx021", npc_id);
        let (lib_preview, lib_list) = {
            let gfx = h
                .app()
                .documents
                .iter()
                .find(|d| d.key == DocKey::Gfx("gfx021".to_owned()))
                .and_then(|d| d.gfx.as_ref())
                .expect("npc library");
            (gfx.preview, gfx.list)
        };
        let lib_preview_rect = h.widget_rect(lib_preview).expect("lib preview");
        let lib_list_rect = h.widget_rect(lib_list).expect("lib list");
        let body_width = (lib_preview_rect.x + lib_preview_rect.width - lib_list_rect.x).max(1);
        if width >= 1920 {
            assert!(
                lib_preview_rect.width >= 520,
                "library right column grows at 1920: {lib_preview_rect:?} body {body_width}"
            );
        } else {
            assert!(
                lib_preview_rect.width >= 400,
                "library right column keeps its width at 1024: {lib_preview_rect:?}"
            );
        }
    }
}

#[test]
fn r7_drag2_point2_screen_positions_whole_figure_walk_step_and_shift_drag() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r7-drag2-point2", 1024, 768)
    else {
        eprintln!("skipping r7_drag2_point2: test data is missing");
        return;
    };
    let doc = DocKey::ClientDrawing;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let preview = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .unwrap()
        .preview;
    let row_labels = |h: &mut Harness<App>| -> Vec<String> {
        let handles: Vec<_> = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap()
            .panels[0]
            .rows
            .iter()
            .map(|row| row.label)
            .collect();
        let mut labels = Vec::new();
        for handle in handles {
            let label = h.ui()[handle].caption().to_owned();
            if !label.is_empty() {
                labels.push(label);
            }
        }
        labels
    };
    let labels = row_labels(&mut h);
    assert_eq!(labels[0], "Whole Figure");
    assert!(labels.iter().any(|label| label == "Hair"));

    // Pick the Whole Figure row and drag the figure: its screen offset changes.
    let first_row_label = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .unwrap()
        .panels[0]
        .rows[0]
        .label;
    h.click_widget(first_row_label);
    h.paint();
    let point = find_offset_point(&mut h, &doc, preview, |hit| {
        hit.group == ClientGroup::Screen
    })
    .expect("whole figure handle when Whole Figure is picked");
    let zoom = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .unwrap()
        .client_state
        .zoom;
    let screen_x = i32::from(zoom.max(1));
    let drag_x = screen_x / 2 + screen_x / 4;
    let drag_y = screen_x / 4;
    let dx = (f64::from(drag_x) * 100.0 / f64::from(screen_x)).round() as i32;
    let dy = (f64::from(drag_y) * 100.0 / f64::from(screen_x)).round() as i32;
    let before = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .screen_offset(eostudio_core::client_tables::ScreenAction::Stand, 0);
    drag_steps(&mut h, point, drag_x, drag_y, false);
    let after = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .screen_offset(eostudio_core::client_tables::ScreenAction::Stand, 0);
    assert_eq!((after.x - before.x, after.y - before.y), (dx, dy));
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

    // Walk has Whole Figure and Per Walk Step rows, following the direction
    // chosen with the view's direction buttons.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 0,
        row: 1,
    }));
    let left_button = h
        .find::<Button<Msg>>("Client Direction Left")
        .expect("Client View direction Left");
    h.click_widget(left_button);
    h.paint();
    let labels = row_labels(&mut h);
    assert_eq!(labels[0], "Whole Figure");
    assert_eq!(labels[1], "Per Walk Step");
    let before_base = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .screen_offset(eostudio_core::client_tables::ScreenAction::WalkBase, 1);
    let before_step = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .screen_offset(eostudio_core::client_tables::ScreenAction::WalkStep, 1);
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetDocumentField {
        doc: doc.clone(),
        row: 0,
        axis: 0,
        value: FieldValue::Int(i64::from(before_base.x) + 3),
    }));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetDocumentField {
        doc: doc.clone(),
        row: 1,
        axis: 1,
        value: FieldValue::Int(i64::from(before_step.y) - 2),
    }));
    h.paint();
    let tables = &h.app().open.as_ref().unwrap().project.client_tables;
    assert_eq!(
        tables
            .screen_offset(eostudio_core::client_tables::ScreenAction::WalkBase, 1)
            .x,
        before_base.x + 3
    );
    assert_eq!(
        tables
            .screen_offset(eostudio_core::client_tables::ScreenAction::WalkStep, 1)
            .y,
        before_step.y - 2
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

    // Picking another row (Hair) and Shift-dragging the figure still moves
    // the Whole Figure screen offset, not the pose layer.
    let labels = row_labels(&mut h);
    let hair_row = labels.iter().position(|label| label == "Hair").unwrap();
    let hair_label = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .unwrap()
        .panels[0]
        .rows[hair_row]
        .label;
    h.click_widget(hair_label);
    h.paint();
    eprintln!(
        "DBG selected_row={} layer={:?}",
        h.app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap()
            .selected_document_row
            .get(),
        h.app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap()
            .selected_pose_layer
            .borrow()
            .clone()
    );
    let point = find_offset_point(&mut h, &doc, preview, |hit| hit.group == ClientGroup::Pose)
        .expect("pose layer point");
    let pos_key = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        crate::client_drawing::current_target(drawing, &h.app().open.as_ref().unwrap().project)
            .unwrap()
            .key
    };
    let before_pos = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .field_value(ClientGroup::Pose, &pos_key, "hair_x")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let before_base = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .screen_offset(eostudio_core::client_tables::ScreenAction::WalkBase, 1);
    drag_steps(&mut h, point, screen_x / 2, 0, true);
    let tables = &h.app().open.as_ref().unwrap().project.client_tables;
    let after_base = tables.screen_offset(eostudio_core::client_tables::ScreenAction::WalkBase, 1);
    let after_pos = tables
        .field_value(ClientGroup::Pose, &pos_key, "hair_x")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    assert_eq!(
        after_base.x - before_base.x,
        ((screen_x / 2) * 100 / screen_x).max(1),
        "Shift-drag moves the Whole Figure offset"
    );
    assert_eq!(
        after_pos, before_pos,
        "Shift-drag leaves the pose layer alone"
    );
}

#[test]
fn r7_drag2_point3_labels_draw_text_balloon_damage_and_health_at_places() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag2-point3", 1024, 768)
    else {
        eprintln!("skipping r7_drag2_point3: test data is missing");
        return;
    };
    let doc = DocKey::ClientDrawing;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let preview = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .unwrap()
        .preview;
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let select = |h: &mut Harness<App>, key: &str| {
        let row = {
            let drawing = h
                .app()
                .documents
                .iter()
                .find(|d| d.key == doc)
                .and_then(|d| d.client_drawing.as_ref())
                .unwrap();
            let rows = drawing.rows.borrow();
            rows[1]
                .iter()
                .position(|row| !row.heading && row.key == key)
                .unwrap_or_else(|| panic!("row {key}"))
        };
        h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
            doc: doc.clone(),
            tab: 1,
        }));
        h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
            doc: doc.clone(),
            tab: 1,
            row,
        }));
        h.paint();
        h.paint();
    };
    let is_label_art = |src: eostudio_render::BitmapRef| {
        src.gfx == eostudio_render::map::EDITOR_MARKER_GFX && src.id >= 1_000_000
    };
    let anchor_of = |h: &Harness<App>| -> (i32, i32) {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        let place = drawing
            .client_state
            .resolved_place(&project)
            .expect("sample place");
        eostudio_render::map::tile_to_view((0, 0), place.tile())
    };
    let hud = eostudio_render::BitmapRef::new(2, 158);

    // NPC name tag: white text with a dark outline, above the NPC.
    select(&mut h, PlaceId::NpcName.key());
    let scene = h.ui()[preview].renderer().scene().clone();
    let npc_sprite = scene
        .sprites
        .iter()
        .find(|sprite| sprite.src.gfx == 21)
        .expect("sample NPC");
    let label_sprites: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| is_label_art(sprite.src))
        .collect();
    assert_eq!(label_sprites.len(), 1, "only the name tag is drawn");
    let npc_name = label_sprites[0];
    assert!(
        npc_name.dst.1 < anchor_of(&h).1,
        "name tag sits above the ground tile"
    );
    assert!(npc_name.dst.1 < npc_sprite.dst.1 + 20);
    let name_pixels = source.pixels(npc_name.src).expect("name pixels");
    assert!(
        name_pixels
            .pixels
            .chunks(4)
            .any(|p| p[0] > 240 && p[1] > 240 && p[2] > 240),
        "the name is white text"
    );
    assert!(
        name_pixels.pixels.chunks(4).any(|p| p[0] > 0
            && p[0] < 40
            && p[1] > 0
            && p[1] < 40
            && p[2] > 0
            && p[2] < 40),
        "the name has a dark outline"
    );
    assert!(
        scene.lines.is_empty(),
        "boxes are only hit areas: {:?}",
        scene.lines
    );

    // Speech balloon: translucent white bubble with text.
    select(&mut h, PlaceId::NpcBalloon.key());
    let scene = h.ui()[preview].renderer().scene().clone();
    let balloon_sprites: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| is_label_art(sprite.src))
        .collect();
    assert_eq!(balloon_sprites.len(), 2);
    assert!(
        balloon_sprites
            .iter()
            .any(|sprite| sprite.blend == eostudio_render::Blend::Alpha(160)),
        "the balloon has a translucent fill"
    );

    // Health bar frame and fill come from the HUD sheet at the NPC health place.
    select(&mut h, PlaceId::NpcHealth.key());
    let scene = h.ui()[preview].renderer().scene().clone();
    assert!(
        scene.sprites.iter().any(|sprite| {
            sprite.src == hud && sprite.src_rect == Some(eostudio_render::IRect::new(0, 28, 40, 7))
        }),
        "the NPC health bar frame is drawn from the HUD sheet"
    );

    // Damage digits and miss are HUD sheet graphics.
    select(&mut h, PlaceId::NpcDamageMiss.key());
    let scene = h.ui()[preview].renderer().scene().clone();
    assert!(
        scene.sprites.iter().any(|sprite| {
            sprite.src == hud
                && sprite.src_rect == Some(eostudio_render::IRect::new(132, 28, 29, 10))
        }),
        "the miss label is drawn from the HUD sheet"
    );
    // Select the digits panel row under the Damage list row.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectDocumentRow {
        doc: doc.clone(),
        row: 1,
    }));
    h.paint();
    let scene = h.ui()[preview].renderer().scene().clone();
    assert!(
        scene.sprites.iter().any(|sprite| {
            sprite.src == hud
                && sprite.src_rect.is_some_and(|rect| {
                    rect.x >= 40 && rect.x <= 121 && rect.y == 28 && rect.width == 9
                })
        }),
        "damage digits are drawn from the HUD sheet"
    );

    // The character side: name, text label, balloon, health, digits and miss.
    select(&mut h, PlaceId::PlayerName.key());
    let scene = h.ui()[preview].renderer().scene().clone();
    let player_cell = scene
        .sprites
        .iter()
        .find(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
        .expect("sample character");
    let player_label_sprites: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| is_label_art(sprite.src))
        .collect();
    assert_eq!(player_label_sprites.len(), 1);
    let player_name = player_label_sprites[0];
    assert!(
        player_name.dst.1 < anchor_of(&h).1,
        "player name sits above the ground tile"
    );
    assert!(
        player_name.dst.1 < player_cell.dst.1 + 20,
        "player name is above the character"
    );
    select(&mut h, PlaceId::PlayerText.key());
    let scene = h.ui()[preview].renderer().scene().clone();
    assert_eq!(
        scene
            .sprites
            .iter()
            .filter(|sprite| is_label_art(sprite.src))
            .count(),
        1,
        "player text label"
    );
    select(&mut h, PlaceId::PlayerBalloon.key());
    let scene = h.ui()[preview].renderer().scene().clone();
    assert_eq!(
        scene
            .sprites
            .iter()
            .filter(|sprite| is_label_art(sprite.src))
            .count(),
        2,
        "player speech balloon"
    );
    select(&mut h, PlaceId::PlayerHealth.key());
    let scene = h.ui()[preview].renderer().scene().clone();
    assert!(
        scene.sprites.iter().any(|sprite| {
            sprite.src == hud && sprite.src_rect == Some(eostudio_render::IRect::new(0, 28, 40, 7))
        }),
        "player health bar frame uses the HUD sheet"
    );
    select(&mut h, PlaceId::PlayerDamageMiss.key());
    let scene = h.ui()[preview].renderer().scene().clone();
    assert!(
        scene.sprites.iter().any(|sprite| {
            sprite.src == hud
                && sprite.src_rect == Some(eostudio_render::IRect::new(132, 28, 29, 10))
        }),
        "player miss label uses the HUD sheet"
    );
    let _ = project;
}

#[test]
fn r7_drag3_point5_emote_row_draws_the_client_emote_bubble() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag3-point5", 1024, 768)
    else {
        eprintln!("skipping r7_drag3_point5: test data is missing");
        return;
    };
    let doc = DocKey::ClientDrawing;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
        doc: doc.clone(),
        tab: 1,
    }));
    let emote_row = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        drawing.rows.borrow()[1]
            .iter()
            .position(|row| !row.heading && row.key == PlaceId::EmoteAnchor.key())
            .expect("Emote row")
    };
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: emote_row,
    }));
    h.paint();
    h.paint();
    let preview = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .unwrap()
        .preview;
    let anchor = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        let place = drawing
            .client_state
            .resolved_place(&project)
            .expect("sample place");
        eostudio_render::map::tile_to_view((0, 0), place.tile())
    };
    let place = project.client_tables.place(PlaceId::EmoteAnchor);
    let expected_dst = (anchor.0 + place.x, anchor.1 + place.y);
    let expected_rect = eostudio_render::effects::emote_bubble_rect(1, 0).expect("emote frame");
    let scene = h.ui()[preview].renderer().scene().clone();
    let emote = scene.sprites.iter().find(|sprite| {
        sprite.src == eostudio_render::BitmapRef::new(2, 138)
            && sprite.src_rect == Some(expected_rect)
    });
    let emote = emote.unwrap_or_else(|| {
        panic!(
            "the Emote row draws the client emote sheet frame {expected_rect:?}; sprites: {:?}",
            scene
                .sprites
                .iter()
                .filter(|sprite| sprite.src.gfx == 2)
                .collect::<Vec<_>>()
        )
    });
    assert_eq!(emote.dst, expected_dst, "emote uses the Emote place");
    assert_eq!(
        emote.blend,
        eostudio_render::Blend::Alpha(170),
        "first emote step alpha"
    );
    let point = find_offset_point(&mut h, &doc, preview, |hit| {
        hit.group == ClientGroup::Place && hit.key == PlaceId::EmoteAnchor.key()
    });
    assert!(
        point.is_some(),
        "the emote bubble is a draggable Emote place handle too"
    );
}
#[test]
fn r7_drag2_point4_positions_page_headings_groups_poses_and_clean_words() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag2-point4", 1024, 768)
    else {
        eprintln!("skipping r7_drag2_point4: test data is missing");
        return;
    };
    assert_eq!(crate::client_drawing::DRAWING_TABS[1], "Positions");
    let doc = DocKey::ClientDrawing;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let rows: Vec<(String, String, bool)> = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        drawing.rows.borrow()[1]
            .iter()
            .map(|row| (row.label.clone(), row.key.clone(), row.heading))
            .collect()
    };
    let labels: Vec<&str> = rows.iter().map(|row| row.0.as_str()).collect();
    for heading in ["NPCs", "Characters", "Items and Effects", "Sizes"] {
        assert!(
            labels.contains(&heading),
            "missing heading {heading}: {labels:?}"
        );
    }
    let pos = |name: &str| labels.iter().position(|label| *label == name).unwrap();
    assert!(pos("NPCs") < pos("Characters"));
    assert!(pos("Characters") < pos("Items and Effects"));
    assert!(pos("Items and Effects") < pos("Sizes"));
    assert!(pos("Position") < pos("Name Tag"));
    assert!(pos("Name Tag") < pos("Speech Balloon"));
    assert!(pos("Speech Balloon") < pos("Health Bar"));
    assert!(pos("Health Bar") < pos("Damage"));
    assert!(pos("Damage") < pos("Characters"));
    assert!(
        rows.iter().filter(|row| !row.2).count() < 38,
        "related values share rows instead of listing raw entries"
    );
    for label in &labels {
        let lower = label.to_ascii_lowercase();
        for word in ["anchor", "bias", "index"] {
            assert!(
                !lower.contains(word),
                "raw word {word} in Positions row {label:?}"
            );
        }
    }

    // Selecting a group shows its compact panel rows together.
    let row_by_label = |h: &mut Harness<App>, label: &str, from: usize| -> usize {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        drawing.rows.borrow()[1]
            .iter()
            .enumerate()
            .skip(from)
            .find(|(_, row)| !row.heading && row.label == label)
            .map(|(index, _)| index)
            .unwrap_or_else(|| panic!("row {label} after {from}"))
    };
    let panel_labels = |h: &mut Harness<App>| -> Vec<String> {
        let handles: Vec<_> = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap()
            .panels[1]
            .rows
            .iter()
            .map(|row| row.label)
            .collect();
        handles
            .into_iter()
            .map(|handle| h.ui()[handle].caption().to_owned())
            .filter(|caption| !caption.is_empty())
            .collect()
    };
    let npc_health_row = row_by_label(&mut h, "Health Bar", pos("NPCs"));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
        doc: doc.clone(),
        tab: 1,
    }));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: npc_health_row,
    }));
    h.paint();
    let panel = panel_labels(&mut h);
    assert_eq!(&panel[..2], ["Health Bar", "Fill"]);
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let subject = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        crate::client_drawing::client_subject_for(drawing, &project, &source).unwrap()
    };
    assert!(matches!(
        subject,
        crate::client_view::ClientSubject::Labels {
            actor: crate::client_view::LabelActor::Npc,
            focus: Some(PlaceId::NpcHealth),
            ..
        }
    ));
    let before = project.client_tables.place(PlaceId::NpcHealth);
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetDocumentField {
        doc: doc.clone(),
        row: 0,
        axis: 0,
        value: FieldValue::Int(i64::from(before.x) + 5),
    }));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetDocumentField {
        doc: doc.clone(),
        row: 1,
        axis: 1,
        value: FieldValue::Int(i64::from(before.y) + 6),
    }));
    h.paint();
    let tables = &h.app().open.as_ref().unwrap().project.client_tables;
    assert_eq!(tables.place(PlaceId::NpcHealth).x, before.x + 5);
    assert_eq!(tables.place(PlaceId::NpcHealthFill).y, before.y + 6);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

    // Character health bar: pose choice switches Standing/Floor/Chair and the
    // view shows the character sitting for floor and chair.
    let character_health_row = row_by_label(&mut h, "Health Bar", pos("Characters"));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: character_health_row,
    }));
    h.paint();
    let pose_combo = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        drawing
            .position_pose_combo
            .expect("Pose choice on character health")
    };
    assert!(h.widget_rect(pose_combo).is_some());
    assert_eq!(panel_labels(&mut h)[..2], ["Health Bar", "Fill"]);
    let subject = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        crate::client_drawing::client_subject_for(drawing, &project, &source).unwrap()
    };
    assert!(matches!(
        subject,
        crate::client_view::ClientSubject::Labels {
            actor: crate::client_view::LabelActor::Player,
            focus: Some(PlaceId::PlayerHealth),
            pose: eostudio_render::effects::HealthBarPose::Normal,
            ..
        }
    ));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::PositionPose {
        doc: doc.clone(),
        row: 1,
    }));
    h.paint();
    let subject = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        crate::client_drawing::client_subject_for(drawing, &project, &source).unwrap()
    };
    assert!(matches!(
        subject,
        crate::client_view::ClientSubject::Labels {
            actor: crate::client_view::LabelActor::Player,
            focus: Some(PlaceId::PlayerHealthFloor),
            pose: eostudio_render::effects::HealthBarPose::Floor,
            ..
        }
    ));
    let preview = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .unwrap()
        .preview;
    let scene = h.ui()[preview].renderer().scene().clone();
    let anchor = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        let place = drawing.client_state.resolved_place(&project).unwrap();
        eostudio_render::map::tile_to_view((0, 0), place.tile())
    };
    let tables = &h.app().open.as_ref().unwrap().project.client_tables;
    let char_anchor = tables.place(PlaceId::CharacterAnchor);
    let floor_place = tables.place(PlaceId::PlayerHealthFloor);
    let expected = (
        anchor.0 + char_anchor.x + floor_place.x,
        anchor.1 + char_anchor.y + floor_place.y,
    );
    let hud = eostudio_render::BitmapRef::new(2, 158);
    assert!(
        scene.sprites.iter().any(|sprite| {
            sprite.src == hud
                && sprite.src_rect == Some(eostudio_render::IRect::new(0, 28, 40, 7))
                && sprite.dst == expected
        }),
        "the floor health bar sits at the floor place: expected {expected:?}"
    );
    h.send(Msg::ClientDrawing(ClientDrawingMsg::PositionPose {
        doc: doc.clone(),
        row: 2,
    }));
    h.paint();
    let subject = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        crate::client_drawing::client_subject_for(drawing, &project, &source).unwrap()
    };
    assert!(matches!(
        subject,
        crate::client_view::ClientSubject::Labels {
            focus: Some(PlaceId::PlayerHealthChair),
            pose: eostudio_render::effects::HealthBarPose::Chair,
            ..
        }
    ));

    // Damage row shares Miss and Digits in one list row and follows the pose.
    let character_damage_row = row_by_label(&mut h, "Damage", pos("Characters"));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: character_damage_row,
    }));
    h.paint();
    assert_eq!(&panel_labels(&mut h)[..2], ["Miss", "Damage Digits"]);
    h.send(Msg::ClientDrawing(ClientDrawingMsg::PositionPose {
        doc: doc.clone(),
        row: 1,
    }));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectDocumentRow {
        doc: doc.clone(),
        row: 1,
    }));
    h.paint();
    let subject = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        crate::client_drawing::client_subject_for(drawing, &project, &source).unwrap()
    };
    assert!(matches!(
        subject,
        crate::client_view::ClientSubject::Labels {
            focus: Some(PlaceId::PlayerDamageFloorDigits),
            pose: eostudio_render::effects::HealthBarPose::Floor,
            ..
        }
    ));

    // The Pose choice only applies to character health/damage rows.
    let npc_name_row = row_by_label(&mut h, "Name Tag", pos("NPCs"));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: npc_name_row,
    }));
    h.paint();
    assert!(h.widget_rect(pose_combo).is_none());
    let player_name_row = row_by_label(&mut h, "Name Tag", pos("Characters"));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 1,
        row: player_name_row,
    }));
    h.paint();
    assert!(h.widget_rect(pose_combo).is_none());
    let subject = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        crate::client_drawing::client_subject_for(drawing, &project, &source).unwrap()
    };
    assert!(matches!(
        subject,
        crate::client_view::ClientSubject::Labels {
            actor: crate::client_view::LabelActor::Player,
            focus: Some(PlaceId::PlayerName),
            pose: eostudio_render::effects::HealthBarPose::Normal,
            ..
        }
    ));
    let _ = project;
}

fn panel_control_rects(
    h: &Harness<App>,
    panel: &crate::client_drawing::ClientDrawingPanel,
) -> Vec<(String, bevel::Rect)> {
    let mut out = Vec::new();
    let mut push = |name: String, rect: Option<bevel::Rect>| {
        if let Some(rect) = rect {
            out.push((name, rect));
        }
    };
    push("Reset All".to_owned(), h.widget_rect(panel.reset_all));
    for (index, row) in panel.rows.iter().enumerate() {
        push(format!("label {index}"), h.widget_rect(row.label));
        push(format!("spin {index}"), h.widget_rect(row.spin));
        if let Some(spin_y) = row.spin_y {
            push(format!("spin_y {index}"), h.widget_rect(spin_y));
        }
        if let Some(axis_x) = row.axis_x {
            push(format!("axis_x {index}"), h.widget_rect(axis_x));
        }
        if let Some(axis_y) = row.axis_y {
            push(format!("axis_y {index}"), h.widget_rect(axis_y));
        }
        push(format!("check {index}"), h.widget_rect(row.check));
        push(format!("combo {index}"), h.widget_rect(row.combo));
        push(format!("reset {index}"), h.widget_rect(row.reset));
    }
    if let Some(grid) = panel.grid {
        push("grid".to_owned(), h.widget_rect(grid));
    }
    out
}

fn assert_panel_controls_do_not_overlap(
    h: &Harness<App>,
    panel: &crate::client_drawing::ClientDrawingPanel,
    where_: &str,
) {
    let rects = panel_control_rects(h, panel);
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            let (name_a, a) = &rects[i];
            let (name_b, b) = &rects[j];
            let overlap =
                a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
            assert!(!overlap, "{where_}: {name_a} {a:?} overlaps {name_b} {b:?}");
        }
    }
}

#[test]
fn r7_drag3_point3_left_column_fits_without_horizontal_bar_and_fixed_export() {
    for (width, height, size) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks, _project)) =
            open_review_project(&format!("r7-drag3-point3-{size}"), width, height)
        else {
            eprintln!("skipping r7_drag3_point3: test data is missing");
            return;
        };
        let doc = DocKey::ClientDrawing;
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        h.paint();
        let pages = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap()
            .pages;
        let pages_rect = h.widget_rect(pages).expect("pages");
        let mut export_y = None;
        for tab in 0..3 {
            h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
                doc: doc.clone(),
                tab,
            }));
            h.paint();
            h.paint();
            let (list, scroll, export) = {
                let drawing = h
                    .app()
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.client_drawing.as_ref())
                    .unwrap();
                (
                    drawing.lists[tab],
                    drawing.panel_scrolls[tab],
                    drawing.export_buttons[tab],
                )
            };
            let list_rect = h.widget_rect(list).expect("list visible");
            let scroll_rect = h.widget_rect(scroll).expect("numbers scroll visible");
            let export_rect = h.widget_rect(export).expect("export visible");
            assert!(
                export_rect.x >= pages_rect.x && export_rect.right() <= pages_rect.right() + 2,
                "{size} tab {tab}: export stays in the left column: {export_rect:?} / {pages_rect:?}"
            );
            assert!(
                export_rect.width <= 220,
                "{size} tab {tab}: export is a compact button: {export_rect:?}"
            );
            if let Some(y) = export_y {
                assert_eq!(
                    export_rect.y, y,
                    "{size}: Export Client Drawing sits at the same place on all three pages"
                );
            } else {
                export_y = Some(export_rect.y);
            }
            assert!(
                export_rect.y >= list_rect.bottom() - 1,
                "{size} tab {tab}: export below the list: {export_rect:?} list {list_rect:?}"
            );
            assert!(
                export_rect.y >= scroll_rect.bottom() - 1,
                "{size} tab {tab}: export below the numbers: {export_rect:?} numbers {scroll_rect:?}"
            );
            assert!(
                (export_rect.y - scroll_rect.bottom()).abs() <= 12,
                "{size} tab {tab}: free height goes to the numbers above the export row: numbers {scroll_rect:?} export {export_rect:?}"
            );
            let bars = h.ui()[scroll].scroll_bars();
            assert!(
                !bars.1,
                "{size} tab {tab}: the numbers have no horizontal scroll bar: {bars:?}, scroll {scroll_rect:?}"
            );
            if tab == 0 {
                assert!(
                    list_rect.height <= 8 * 13 + 6,
                    "{size}: the eight pose rows fill the list without spare height: {list_rect:?}"
                );
                assert!(
                    scroll_rect.height >= 240,
                    "{size}: the numbers take the free height: {scroll_rect:?}"
                );
            }
        }
    }
}
#[test]
fn r7_drag3_point2_reset_all_has_its_own_row_without_overlaps_everywhere() {
    for (width, height, size) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("r7-drag3-point2-{size}"), width, height)
        else {
            eprintln!("skipping r7_drag3_point2: test data is missing");
            return;
        };
        let doc = DocKey::ClientDrawing;
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        h.paint();
        let tables = &project.client_tables;
        for tab in 0..3 {
            h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
                doc: doc.clone(),
                tab,
            }));
            let row_count = {
                let drawing = h
                    .app()
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.client_drawing.as_ref())
                    .unwrap();
                drawing.rows.borrow()[tab].len()
            };
            let mut tested = 0;
            for row in 0..row_count {
                let heading = {
                    let drawing = h
                        .app()
                        .documents
                        .iter()
                        .find(|d| d.key == doc)
                        .and_then(|d| d.client_drawing.as_ref())
                        .unwrap();
                    drawing.rows.borrow()[tab][row].heading
                };
                if heading {
                    continue;
                }
                // One representative row per page plus the grouped rows on Positions.
                let include = (tab == 0 && row == 0)
                    || (tab == 2 && row == 0)
                    || (tab == 1 && {
                        let drawing = h
                            .app()
                            .documents
                            .iter()
                            .find(|d| d.key == doc)
                            .and_then(|d| d.client_drawing.as_ref())
                            .unwrap();
                        matches!(
                            drawing.rows.borrow()[tab][row].position,
                            crate::client_drawing::PositionRowKind::NpcHealth
                                | crate::client_drawing::PositionRowKind::PlayerHealth
                                | crate::client_drawing::PositionRowKind::PlayerDamage
                                | crate::client_drawing::PositionRowKind::Swing
                                | crate::client_drawing::PositionRowKind::None
                        ) && drawing.rows.borrow()[tab][row].group
                            == eostudio_core::client_tables::ClientGroup::Constant
                            || row == 1
                    });
                if !include {
                    continue;
                }
                h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
                    doc: doc.clone(),
                    tab,
                    row,
                }));
                h.paint();
                h.paint();
                let drawing = h
                    .app()
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.client_drawing.as_ref())
                    .unwrap();
                let panel = drawing.panels[tab].clone();
                let label = format!("{size} tab {tab} row {row}");
                assert_panel_controls_do_not_overlap(&h, &panel, &label);
                let reset_all = h.widget_rect(panel.reset_all).expect("Reset All visible");
                let rows: Vec<bevel::Rect> = panel
                    .rows
                    .iter()
                    .filter_map(|r| h.widget_rect(r.label))
                    .collect();
                assert!(!rows.is_empty());
                let last_bottom = rows.iter().map(|r| r.bottom()).max().unwrap();
                let first_top = rows.iter().map(|r| r.y).min().unwrap();
                assert!(
                    reset_all.y >= last_bottom - 2 || reset_all.bottom() <= first_top + 2,
                    "{label}: Reset All sits on its own line: {reset_all:?} rows {first_top}..{last_bottom}"
                );
                tested += 1;
            }
            assert!(tested > 0, "{size} tab {tab} has tested rows");
        }
        let _ = tables;

        // Every editable library document uses the same non-overlapping panel.
        for (file, group) in [
            ("gfx021", eostudio_core::client_tables::ClientGroup::Npc),
            ("gfx024", eostudio_core::client_tables::ClientGroup::Effect),
            ("gfx017", eostudio_core::client_tables::ClientGroup::Weapon),
            ("gfx015", eostudio_core::client_tables::ClientGroup::Hat),
            ("gfx019", eostudio_core::client_tables::ClientGroup::Shield),
            ("gfx008", eostudio_core::client_tables::ClientGroup::Skin),
        ] {
            if !project.graphics.files.contains_key(file) {
                continue;
            }
            let Some(entry) = gfx_lib::group_entries(file, &project.gfx_ids(file))
                .into_iter()
                .next()
            else {
                continue;
            };
            let lib = open_gfx_document(&mut h, file, entry.id);
            h.paint();
            h.paint();
            let panel = h
                .app()
                .documents
                .iter()
                .find(|d| d.key == lib)
                .and_then(|d| d.gfx.as_ref())
                .and_then(|gfx| gfx.client_drawing.clone());
            if let Some(panel) = panel {
                let _ = group;
                assert_panel_controls_do_not_overlap(&h, &panel, &format!("{size} {file}"));
                let reset_all = h.widget_rect(panel.reset_all).expect("library Reset All");
                let rows: Vec<bevel::Rect> = panel
                    .rows
                    .iter()
                    .filter_map(|r| h.widget_rect(r.label))
                    .collect();
                let last_bottom = rows.iter().map(|r| r.bottom()).max().unwrap_or(reset_all.y);
                let first_top = rows.iter().map(|r| r.y).min().unwrap_or(reset_all.bottom());
                assert!(
                    reset_all.y >= last_bottom - 2 || reset_all.bottom() <= first_top + 2,
                    "{size} {file}: Reset All on its own line: {reset_all:?} rows {first_top}..{last_bottom}"
                );
            }
        }
    }
}

#[test]
fn r7_drag3_point1_positions_headings_are_bold_indented_and_skipped() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r7-drag3-point1", 1024, 768)
    else {
        eprintln!("skipping r7_drag3_point1: test data is missing");
        return;
    };
    let doc = DocKey::ClientDrawing;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
        doc: doc.clone(),
        tab: 1,
    }));
    h.paint();
    h.paint();
    let (list, selected, first_entry, heading_rows) = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .expect("Client Drawing");
        let rows = drawing.rows.borrow();
        let heading_rows: Vec<usize> = rows[1]
            .iter()
            .enumerate()
            .filter(|(_, row)| row.heading)
            .map(|(index, _)| index)
            .collect();
        let first_entry = rows[1]
            .iter()
            .position(|row| !row.heading)
            .expect("first entry");
        (
            drawing.lists[1],
            drawing.selected[1].get(),
            first_entry,
            heading_rows,
        )
    };
    assert!(!heading_rows.is_empty());
    assert!(
        !heading_rows.contains(&selected),
        "Positions opens on an entry, not a heading: selected {selected}, headings {heading_rows:?}"
    );
    assert_eq!(selected, first_entry);
    assert!(h.ui()[list].is_heading(heading_rows[0]));
    assert!(!h.ui()[list].is_heading(first_entry));
    assert!(
        h.ui()[list].row_indent(first_entry) > h.ui()[list].row_indent(heading_rows[0]),
        "entries are indented in from the headings"
    );

    // Clicking a heading does nothing.
    let rect = h.widget_rect(list).expect("Positions list");
    let before = h.ui()[list].selection();
    let heading_y = rect.y + 2 + heading_rows[0] as i32 * 13 + 6;
    h.click(Point::new(rect.x + 20, heading_y));
    h.paint();
    assert_eq!(
        h.ui()[list].selection(),
        before,
        "clicking a heading leaves the selection alone"
    );

    // Arrow keys skip the heading between the NPC and Character groups.
    let row_before_heading = heading_rows[1] - 1;
    let row_after_heading = heading_rows[1] + 1;
    h.click(Point::new(
        rect.x + 20,
        rect.y + 2 + row_before_heading as i32 * 13 + 6,
    ));
    h.paint();
    assert_eq!(h.ui()[list].selection(), Some(row_before_heading));
    h.press_key(InputKey::Down, Modifiers::NONE);
    h.paint();
    assert_eq!(
        h.ui()[list].selection(),
        Some(row_after_heading),
        "Down skips the heading row"
    );
    h.press_key(InputKey::Up, Modifiers::NONE);
    h.paint();
    assert_eq!(
        h.ui()[list].selection(),
        Some(row_before_heading),
        "Up skips the heading row"
    );
}

#[test]
fn r7_drag3_point6_gold_piles_use_the_graphic_picker_and_show_picture_and_amount() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag3-point6", 1024, 768)
    else {
        eprintln!("skipping r7_drag3_point6: test data is missing");
        return;
    };
    let doc = DocKey::ClientDrawing;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
        doc: doc.clone(),
        tab: 2,
    }));
    h.paint();
    h.paint();
    let drawing = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .unwrap();
    let list = drawing.lists[2];
    let pile_1 = drawing.rows.borrow()[2][1].label.clone();
    assert_eq!(
        pile_1, "From 2",
        "gold rows show the amount, not Gold Pile 2"
    );
    assert_eq!(
        h.ui()[list].text(1),
        "From 2",
        "the gold list shows the amount from the table"
    );
    assert!(
        h.ui()[list].row_image(1).is_some(),
        "the gold list shows a small picture for each pile"
    );
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 2,
        row: 1,
    }));
    h.paint();
    h.paint();
    let (reset_button, reset_row_label) = {
        let drawing = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap();
        let panel = &drawing.panels[2];
        (panel.rows[1].reset, panel.rows[1].label)
    };
    assert_eq!(h.ui()[reset_row_label].caption(), "Picture");
    let picture_button = h
        .find::<Button<Msg>>("Picture")
        .expect("the Picture field is a graphic picker button");
    assert!(
        h.ui()[picture_button].caption().is_empty(),
        "the graphic field shows a picture rather than a number"
    );
    let button_rect = h
        .widget_rect(picture_button)
        .expect("Picture button visible");
    let reset_rect = h.widget_rect(reset_button).expect("Reset button visible");
    assert!(
        button_rect.y <= reset_rect.y && button_rect.bottom() >= reset_rect.bottom(),
        "Picture button replaces the spinner on its row: {button_rect:?} vs {reset_rect:?}"
    );

    let preview = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .unwrap()
        .preview;
    let resource_of = |graphic: i32| u32::try_from(2 * graphic + 101).unwrap_or(0);
    let before_scene = h.ui()[preview].renderer().scene().clone();
    let old_graphic = h.app().open.as_ref().unwrap().project.client_tables.gold[1].graphic;
    let old_resource = resource_of(old_graphic);
    assert!(
        before_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == eostudio_render::BitmapRef::new(23, old_resource)),
        "before picking, the pile uses its client picture"
    );

    // Open the existing graphic picker through the field button.
    h.click_widget(picture_button);
    h.paint();
    let picker = h.app().gfx_picker.as_ref().expect("graphic picker opened");
    let entries = picker.entry_files();
    assert!(
        entries
            .iter()
            .any(|(value, file, _)| *value == (old_graphic + 1) as u32 && file == "gfx023"),
        "the picker is the gfx023 picker and pre-selects the pile's entry: {entries:?}"
    );
    assert_eq!(
        entries.iter().map(|(value, _, _)| *value).min(),
        Some(1),
        "entries are the gfx023 graphic numbers"
    );
    let target_entry = entries
        .iter()
        .map(|(value, _, _)| *value)
        .find(|value| *value == 135 && *value != (old_graphic + 1) as u32)
        .or_else(|| {
            entries
                .iter()
                .map(|(value, _, _)| *value)
                .find(|value| *value != (old_graphic + 1) as u32)
        })
        .expect("another gfx023 picture");
    let target_stored = i32::try_from(target_entry).expect("entry fits") - 1;
    let filter = format!("#{target_entry}");
    h.send(Msg::Gfx(GfxMsg::PickerFilter(filter)));
    h.paint();
    let list_handle = h.app().gfx_picker.as_ref().expect("picker open").list;
    assert_eq!(
        h.ui()[list_handle].len(),
        1,
        "the real picker filters to the chosen picture"
    );
    let list_rect = h.widget_rect(list_handle).expect("picker list");
    h.click(Point::new(list_rect.x + 10, list_rect.y + 10));
    h.paint();
    let ok_button = h.app().gfx_picker.as_ref().expect("picker open").ok_button;
    let _ = ok_button;
    let ok_rect = h.widget_rect(ok_button).expect("picker OK");
    h.click(Point::new(
        ok_rect.x + ok_rect.width / 2,
        ok_rect.y + ok_rect.height / 2,
    ));
    h.paint();
    h.paint();
    assert!(h.app().gfx_picker.is_none(), "OK closes the picker");
    let tables = &h.app().open.as_ref().unwrap().project.client_tables;
    assert_eq!(
        tables.gold[1].graphic, target_stored,
        "ClientTables stores the zero-based gold graphic, one less than the gfx023 entry number"
    );
    assert_ne!(target_stored, old_graphic);
    let after_scene = h.ui()[preview].renderer().scene().clone();
    let new_resource = resource_of(target_stored);
    assert!(
        after_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == eostudio_render::BitmapRef::new(23, new_resource)),
        "the pile changes to the picked ground picture in the view"
    );
    if old_resource != new_resource {
        assert!(
            !after_scene
                .sprites
                .iter()
                .any(|sprite| sprite.src == eostudio_render::BitmapRef::new(23, old_resource)),
            "the old pile picture is replaced"
        );
    }
    let undo_before = doc_undo_len(&h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    assert_eq!(
        h.app().open.as_ref().unwrap().project.client_tables.gold[1].graphic,
        old_graphic,
        "Undo restores the old gold picture"
    );
    assert_eq!(
        doc_undo_len(&h, &doc) + 1,
        undo_before + 1,
        "the picker change is on the undo stack"
    );

    // Reset brings the client's picture back through the same undoable path.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 2,
        row: 1,
    }));
    h.paint();
    // Pick again and reset through the visible Reset button.
    h.click_widget(picture_button);
    h.paint();
    h.send(Msg::Gfx(GfxMsg::PickerFilter(format!("#{target_entry}"))));
    h.paint();
    let list_handle = h.app().gfx_picker.as_ref().expect("picker open").list;
    let list_rect = h.widget_rect(list_handle).expect("picker list");
    h.click(Point::new(list_rect.x + 10, list_rect.y + 10));
    h.paint();
    let ok_button = h.app().gfx_picker.as_ref().expect("picker open").ok_button;
    let ok_rect = h.widget_rect(ok_button).expect("picker OK");
    h.click(Point::new(
        ok_rect.x + ok_rect.width / 2,
        ok_rect.y + ok_rect.height / 2,
    ));
    h.paint();
    assert_eq!(
        h.app().open.as_ref().unwrap().project.client_tables.gold[1].graphic,
        target_stored
    );
    h.click_widget(reset_button);
    h.paint();
    let default_graphic = ClientTables::defaults_03x().gold[1].graphic;
    assert_eq!(
        h.app().open.as_ref().unwrap().project.client_tables.gold[1].graphic,
        default_graphic,
        "Reset brings the client's gold picture back"
    );
    assert_eq!(default_graphic, old_graphic);
    let _ = project;
}

#[test]
fn r7_drag4_point4_gold_pictures_use_a_fixed_column_real_size_and_grouped_amounts() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r7-drag4-point4", 1024, 768)
    else {
        eprintln!("skipping r7_drag4_point4: test data is missing");
        return;
    };
    let doc = DocKey::ClientDrawing;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
        doc: doc.clone(),
        tab: 2,
    }));
    h.paint();
    h.paint();
    let drawing = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .unwrap();
    let list = drawing.lists[2];
    for (index, expected) in [
        "From 0",
        "From 2",
        "From 100",
        "From 10,000",
        "From 100,000",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            h.ui()[list].text(index),
            expected,
            "gold row {index} has grouped amount text"
        );
    }
    for index in 0..5 {
        assert!(
            h.ui()[list].row_image(index).is_some(),
            "gold row {index} has a picture"
        );
    }
    assert_eq!(
        h.ui()[list]
            .row_image(0)
            .map(|image| (image.width(), image.height())),
        Some((12, 12)),
        "the smallest pile is cropped to its visible pixels at real size"
    );
    assert_eq!(
        h.ui()[list].row_image(3).map(|image| image.height()),
        Some(24),
        "larger piles fit the 24 px picture row without blurring"
    );
    assert_eq!(
        h.ui()[list].fixed_row_height(),
        Some(24),
        "gold picture rows are 24 px high"
    );
    assert!(
        h.ui()[list].image_column_width() >= 32,
        "row pictures share a fixed image column"
    );
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
        doc: doc.clone(),
        tab: 2,
        row: 2,
    }));
    h.paint();
    h.paint();
    let button = h
        .find::<Button<Msg>>("Picture")
        .expect("Picture graphic button");
    let button_rect = h.widget_rect(button).expect("Picture button visible");
    assert!(
        (50..=64).contains(&button_rect.width) && (36..=46).contains(&button_rect.height),
        "the Picture button shows the pile at graphic-button size: {button_rect:?}"
    );
}

#[test]
fn r7_drag4_point5_swing_effect_is_a_picture_choice_with_one_undo_and_reset() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag4-point5", 1024, 768)
    else {
        eprintln!("skipping r7_drag4_point5: test data is missing");
        return;
    };
    if !project.graphics.files.contains_key("gfx017") {
        eprintln!("skipping r7_drag4_point5: gfx017 is missing");
        return;
    }
    let entries = gfx_lib::group_entries("gfx017", &project.gfx_ids("gfx017"));
    let entry = entries
        .iter()
        .find(|entry| entry.id == 24)
        .or_else(|| {
            entries.iter().find(|entry| {
                project
                    .client_tables
                    .weapon(i64::from(entry.id))
                    .is_some_and(|row| row.swing_effect != 6)
            })
        })
        .expect("a gfx017 weapon");
    let entry_id = entry.id;
    let default_swing = project
        .client_tables
        .weapon(i64::from(entry_id))
        .expect("weapon table row")
        .swing_effect;
    let target_swing = if default_swing == 6 { 7 } else { 6 };
    let doc = open_gfx_document(&mut h, "gfx017", entry_id);
    h.paint();
    h.paint();
    let panel = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.gfx.as_ref())
        .and_then(|gfx| gfx.client_drawing.clone())
        .expect("weapon panel");
    let row = panel.rows[0].clone();
    assert_eq!(h.ui()[row.label].caption(), "Swing Effect");
    assert!(
        !h.ui()[row.spin].is_visible(),
        "Swing Effect is a picture choice, not a spinner"
    );
    let button = row
        .picture_choice
        .expect("Swing Effect has a picture choice button");
    let pick = row.picture_pick.expect("Swing Effect has a picture list");
    assert!(
        h.ui()[button].is_visible(),
        "the picture choice button replaces the spinner"
    );
    assert!(
        h.ui()[button].caption().is_empty(),
        "the picture choice shows a picture instead of a number"
    );
    assert!(
        h.ui()[button].hint_text().contains("Swing Effect"),
        "the button hint names the swing effect: {:?}",
        h.ui()[button].hint_text()
    );

    // Real click path: open the picture choices from the panel button, then
    // click the last picture row. The client draws row 0 too, so all 9 rows are
    // pictures (there is no None option).
    let undo_before = doc_undo_len(&h, &doc);
    h.click_widget(button);
    h.paint();
    assert!(
        h.ui()[pick].is_open(),
        "clicking the picture opens the choices"
    );
    assert_eq!(
        h.ui()[pick].len(),
        9,
        "all nine gfx002 swing effect rows are picture choices"
    );
    let origin = h
        .form_client_rect(h.app().form)
        .expect("main form")
        .origin();
    let popup = h.ui().popup_rect(0).expect("picture choice popup");
    assert!(
        popup.height > 220,
        "the choices use picture rows: {popup:?}"
    );
    h.click(Point::new(
        origin.x + popup.x + 30,
        origin.y + popup.bottom() - 4,
    ));
    h.paint();
    h.paint();
    assert!(!h.ui()[pick].is_open(), "picking a picture closes the list");
    let tables = &h.app().open.as_ref().unwrap().project.client_tables;
    assert_eq!(
        tables.weapon(i64::from(entry_id)).unwrap().swing_effect as usize,
        target_swing,
        "clicking the picture sets the weapon's Swing Effect"
    );
    assert_eq!(
        doc_undo_len(&h, &doc),
        undo_before + 1,
        "one picture pick is one undo step"
    );
    assert!(
        h.ui()[button]
            .hint_text()
            .contains(&format!("Swing Effect {target_swing}")),
        "the button shows the picked picture: {:?}",
        h.ui()[button].hint_text()
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    h.paint();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .weapon(i64::from(entry_id))
            .unwrap()
            .swing_effect,
        default_swing,
        "Undo restores the old swing effect"
    );
    assert_eq!(
        doc_undo_len(&h, &doc),
        undo_before + 1,
        "the picture pick is one undo step on the stack"
    );

    // Pick again, then Reset through the visible Reset button.
    h.click_widget(button);
    h.paint();
    let popup = h.ui().popup_rect(0).expect("picture choice popup");
    h.click(Point::new(
        origin.x + popup.x + 30,
        origin.y + popup.bottom() - 4,
    ));
    h.paint();
    h.paint();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .weapon(i64::from(entry_id))
            .unwrap()
            .swing_effect as usize,
        target_swing
    );
    h.click_widget(row.reset);
    h.paint();
    h.paint();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .weapon(i64::from(entry_id))
            .unwrap()
            .swing_effect,
        default_swing,
        "Reset brings the client's swing effect picture back"
    );
}

#[test]
fn r7_client_drawing_screenshots_both_sizes() {
    for (width, height, size) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("r7-client-drawing-shots-{size}"), width, height)
        else {
            eprintln!("skipping r7_client_drawing_screenshots: test data is missing");
            return;
        };
        if !project.graphics.files.contains_key("gfx021")
            || !project.graphics.files.contains_key("gfx024")
        {
            eprintln!("skipping r7_client_drawing_screenshots: graphics missing");
            return;
        }
        let (_, npc_graphic) =
            find_target_for_table(&project, "npcs", Some("gfx021")).expect("npc target");
        let npc_id = npc_graphic.parse::<u32>().expect("npc id");
        let npc_doc = open_gfx_document(&mut h, "gfx021", npc_id);
        save_app_screenshot(&mut h, &format!("r7-npc-panel-{size}.png"));
        let preview = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == npc_doc)
            .and_then(|d| d.gfx.as_ref())
            .expect("npc doc")
            .preview;
        if let Some(point) = find_offset_point(&mut h, &npc_doc, preview, |hit| {
            hit.group == ClientGroup::Npc && !hit.label.contains("Name Tag")
        }) {
            h.pointer_move(point);
            h.paint();
            h.mouse_button(bevel::MouseButton::Left, true);
            h.pointer_move(Point::new(point.x + 24, point.y + 12));
            h.paint();
            save_app_screenshot(&mut h, &format!("r7-drag-npc-dragging-{size}.png"));
            h.mouse_button(bevel::MouseButton::Left, false);
            h.paint();
            h.send(Msg::Menu(MenuMsg::Undo));
            h.paint();
        }
        if let Some(tag) = find_offset_point(&mut h, &npc_doc, preview, |hit| {
            hit.label.contains("Name Tag")
        }) {
            h.pointer_move(tag);
            h.paint();
            save_app_screenshot(&mut h, &format!("r7-drag-name-tag-{size}.png"));
        }

        // Change one value so the screenshot shows the changed mark.
        let old_x = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_tables
            .npc
            .iter()
            .find(|row| row.id == npc_id as u16)
            .copied()
            .unwrap()
            .x;
        h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
            doc: npc_doc.clone(),
            row: 0,
            value: FieldValue::Int(i64::from(old_x + 7)),
        }));
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("r7-changed-value-{size}.png"));

        let effect_id = gfx_lib::group_entries("gfx024", &project.gfx_ids("gfx024"))
            .first()
            .map(|entry| entry.id)
            .unwrap_or(1);
        let _effect_doc = open_gfx_document(&mut h, "gfx024", effect_id);
        save_app_screenshot(&mut h, &format!("r7-effect-grid-{size}.png"));

        h.send(Msg::Document(DocumentMsg::Open(DocKey::ClientDrawing)));
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("r7-client-drawing-{size}.png"));
        let row_for_key = |h: &Harness<App>, key: &str| -> usize {
            let drawing = h
                .app()
                .documents
                .iter()
                .find(|d| d.key == DocKey::ClientDrawing)
                .and_then(|d| d.client_drawing.as_ref())
                .unwrap();
            let rows = drawing.rows.borrow();
            rows[1]
                .iter()
                .position(|row| !row.heading && row.key == key)
                .unwrap_or_else(|| panic!("Positions row {key}"))
        };
        h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
            doc: DocKey::ClientDrawing,
            tab: 1,
        }));
        let name_row = row_for_key(&h, eostudio_core::client_tables::PlaceId::NpcName.key());
        h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
            doc: DocKey::ClientDrawing,
            tab: 1,
            row: name_row,
        }));
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("r7-position-name-npc-{size}.png"));
        let balloon_row = row_for_key(
            &h,
            eostudio_core::client_tables::PlaceId::PlayerBalloon.key(),
        );
        h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
            doc: DocKey::ClientDrawing,
            tab: 1,
            row: balloon_row,
        }));
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("r7-position-balloon-character-{size}.png"));
        let health_row = row_for_key(
            &h,
            eostudio_core::client_tables::PlaceId::PlayerHealth.key(),
        );
        h.send(Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
            doc: DocKey::ClientDrawing,
            tab: 1,
            row: health_row,
        }));
        h.send(Msg::ClientDrawing(ClientDrawingMsg::PositionPose {
            doc: DocKey::ClientDrawing,
            row: 1,
        }));
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("r7-position-health-floor-{size}.png"));
        h.send(Msg::ClientDrawing(ClientDrawingMsg::Tab {
            doc: DocKey::ClientDrawing,
            tab: 2,
        }));
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("r7-drag-gold-{size}.png"));

        // Weapon panel with its Swing Effect picture choice open.
        if project.graphics.files.contains_key("gfx017") {
            let entries = gfx_lib::group_entries("gfx017", &project.gfx_ids("gfx017"));
            if let Some(entry) = entries
                .iter()
                .find(|entry| entry.id == 24)
                .or_else(|| entries.first())
            {
                let weapon_doc = open_gfx_document(&mut h, "gfx017", entry.id);
                let panel = h
                    .app()
                    .documents
                    .iter()
                    .find(|d| d.key == weapon_doc)
                    .and_then(|d| d.gfx.as_ref())
                    .and_then(|gfx| gfx.client_drawing.clone())
                    .expect("weapon panel");
                let row = panel.rows[0].clone();
                let button = row
                    .picture_choice
                    .expect("Swing Effect picture choice button");
                let pick = row.picture_pick.expect("Swing Effect picture list");
                h.click_widget(button);
                h.paint();
                h.paint();
                assert!(h.ui()[pick].is_open(), "swing picture choice is open");
                save_app_screenshot(&mut h, &format!("r7-drag4-swing-choice-{size}.png"));
                h.press_key(InputKey::Escape, Modifiers::NONE);
                h.paint();
            }
        }
    }
}

#[test]
fn client_drawing_export_dialog_writes_every_format_and_remembers_choices() {
    let Some((mut h, temp, _hooks, project)) =
        open_review_project("r7-client-drawing-export", 1024, 768)
    else {
        eprintln!("skipping client_drawing_export_dialog: test data is missing");
        return;
    };
    let doc = DocKey::ClientDrawing;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();

    // Edit one value so the changed-only export has content.
    let old_x = h.app().open.as_ref().unwrap().project.client_tables.npc[10].x;
    h.send(Msg::ClientDrawing(ClientDrawingMsg::SetField {
        doc: doc.clone(),
        row: 0,
        value: FieldValue::Int(-33),
    }));
    h.paint();
    h.paint();
    assert_ne!(old_x, -33);

    let output_dir = temp.path.join("drawing-out");
    let output_text = output_dir.to_string_lossy().into_owned();

    // Open from the document's Export button.
    let export_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.client_drawing.as_ref())
        .map(|drawing| drawing.export_button)
        .expect("export button");
    h.click_widget(export_button);
    h.paint();
    assert!(h.app().client_drawing_export_dialog.is_some());
    let (dialog_form, export_button, format_combo, category0, changed_check) = {
        let dialog = h
            .app()
            .client_drawing_export_dialog
            .as_ref()
            .expect("export dialog");
        (
            dialog.form,
            dialog.export_button,
            dialog.format_combo,
            dialog.category_checks[0],
            dialog.changed_check,
        )
    };
    let form_rect = h.form_rect(dialog_form).expect("dialog form rect");
    assert!(
        form_rect.width <= 1024 && form_rect.height <= 768,
        "dialog fits 1024x768: {form_rect:?}"
    );
    assert!(h.ui()[export_button].is_enabled());
    assert_eq!(h.ui()[format_combo].selection(), Some(0));
    assert!(h.ui()[category0].is_checked());
    assert!(!h.ui()[changed_check].is_checked());
    // Close it, then use the Project > Export > Client Drawing menu action.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::ExportResult(
        bevel::ModalResult::Cancel,
    )));
    h.paint();
    assert!(h.app().client_drawing_export_dialog.is_none());
    h.send(Msg::Menu(MenuMsg::ExportClientDrawing));
    h.paint();
    assert!(h.app().client_drawing_export_dialog.is_some());

    // Toggle changed-only and write TOML from the dialog.
    h.send(Msg::ClientDrawing(ClientDrawingMsg::ExportFormat(2)));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::ExportChangedOnly(
        true,
    )));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::ExportOutput(
        output_text.clone(),
    )));
    h.paint();
    let (export_button, status_label, format_combo, changed_check) = {
        let dialog = h
            .app()
            .client_drawing_export_dialog
            .as_ref()
            .expect("export dialog");
        (
            dialog.export_button,
            dialog.status_label,
            dialog.format_combo,
            dialog.changed_check,
        )
    };
    assert_eq!(h.ui()[format_combo].selection(), Some(2));
    assert!(h.ui()[changed_check].is_checked());
    assert!(
        h.ui()[status_label]
            .caption()
            .contains("client_drawing.toml")
    );
    h.click_widget(export_button);
    h.paint();
    assert!(h.app().client_drawing_export_dialog.is_none());
    let toml_path = output_dir.join("client_drawing.toml");
    assert!(toml_path.exists(), "TOML export written");
    let text = fs::read_to_string(&toml_path).expect("read TOML export");
    let parsed = eostudio_formats::client_drawing::read_toml(&text).expect("parse exported TOML");
    assert_eq!(
        parsed,
        h.app().open.as_ref().unwrap().project.client_tables,
        "changed-only TOML merges back to the project's tables"
    );
    assert!(text.contains("x = -33"));
    let output_handle = h.app().output;
    let output_log = h.ui()[output_handle].text().to_owned();
    assert!(
        output_log.contains("Exported Client Drawing to")
            && output_log.contains("client_drawing.toml"),
        "output log: {output_log}"
    );
    let project_key = crate::settings::Settings::project_key(&h.app().open.as_ref().unwrap().path);
    let saved = h.app().settings.client_drawing_export_for(&project_key);
    assert_eq!(saved.format, 2);
    assert!(saved.changed_only);
    assert_eq!(saved.output, output_text);
    assert_eq!(saved.categories.as_ref().map(Vec::len), Some(8));

    // Reopen: the dialog remembers the same choices.
    h.send(Msg::Menu(MenuMsg::ExportClientDrawing));
    h.paint();
    let (reopened_format, reopened_changed, reopened_output) = {
        let dialog = h
            .app()
            .client_drawing_export_dialog
            .as_ref()
            .expect("reopened dialog");
        (
            dialog.format_combo,
            dialog.changed_check,
            dialog.output.clone(),
        )
    };
    assert_eq!(h.ui()[reopened_format].selection(), Some(2));
    assert!(h.ui()[reopened_changed].is_checked());
    assert_eq!(reopened_output, output_text);
    // Unchecking every group disables Export; rechecking restores it.
    for index in 0..8 {
        h.send(Msg::ClientDrawing(ClientDrawingMsg::ExportCategory {
            index,
            checked: false,
        }));
    }
    h.paint();
    let disabled_button = h
        .app()
        .client_drawing_export_dialog
        .as_ref()
        .unwrap()
        .export_button;
    assert!(!h.ui()[disabled_button].is_enabled());
    for index in 0..8 {
        h.send(Msg::ClientDrawing(ClientDrawingMsg::ExportCategory {
            index,
            checked: true,
        }));
    }
    // Export the other four formats from the dialog and check the files.
    for (index, file, marker) in [
        (0usize, "client_drawing.json", "\"hair_x\": -33"),
        (1, "client_drawing.ini", "x=-33"),
        (3, "client_drawing.h", "EoNpcDrawing"),
        (4, "client_drawing.rs", "NpcDrawing"),
    ] {
        h.send(Msg::ClientDrawing(ClientDrawingMsg::ExportChangedOnly(
            false,
        )));
        h.send(Msg::ClientDrawing(ClientDrawingMsg::ExportFormat(index)));
        h.paint();
        let button = h
            .app()
            .client_drawing_export_dialog
            .as_ref()
            .unwrap()
            .export_button;
        h.click_widget(button);
        h.paint();
        let path = output_dir.join(file);
        assert!(path.exists(), "{file} written");
        let content = fs::read_to_string(&path).expect("read export");
        assert!(content.contains(marker), "{file} contains {marker}");
        if index != 4 {
            h.send(Msg::Menu(MenuMsg::ExportClientDrawing));
            h.paint();
        }
    }
    let _ = project;
}

#[test]
fn r12_combo_client_drawing_pose_gender_picks_with_mouse_while_playing() {
    let Some((mut h, _temp, _hooks, _project)) =
        open_review_project("r12-combo-client-drawing", 1024, 768)
    else {
        eprintln!("skipping r12_combo_client_drawing: test data is missing");
        return;
    };
    let doc = DocKey::ClientDrawing;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    h.send(Msg::ClientDrawing(ClientDrawingMsg::ClientAction {
        doc: doc.clone(),
        action: crate::msg::ClientViewAction::Play(true),
    }));
    h.send(Msg::ClientDrawing(ClientDrawingMsg::PoseGender {
        doc: doc.clone(),
        row: 0,
    }));
    h.paint();
    let combo = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.client_drawing.as_ref())
        .and_then(|d| d.pose_gender_combo)
        .expect("pose gender list");
    let tick = |h: &mut Harness<App>| {
        h.send(Msg::ClientDrawing(ClientDrawingMsg::ClientEvent {
            doc: doc.clone(),
            event: crate::client_view::ClientViewEvent::Frame {
                since: Duration::from_millis(120),
            },
        }));
    };
    open_combo_with_mouse(&mut h, combo);
    for _ in 0..3 {
        tick(&mut h);
    }
    let male = combo_popup_row_point(&mut h, combo, 1);
    h.pointer_move(male);
    for _ in 0..3 {
        tick(&mut h);
    }
    h.pointer_down();
    for _ in 0..3 {
        tick(&mut h);
    }
    h.pointer_up();
    h.paint();
    assert!(!h.ui()[combo].is_dropped_down());
    for tick_index in 0..5 {
        tick(&mut h);
        let gender = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
            .unwrap()
            .pose_gender
            .get();
        assert_eq!(
            gender,
            eostudio_core::client_tables::PoseGender::Male,
            "tick {tick_index} keeps the mouse pick"
        );
        assert_eq!(h.ui()[combo].selection(), Some(1));
    }
}
