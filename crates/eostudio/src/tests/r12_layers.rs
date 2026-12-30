//! R12: map layers, tile types and map objects in the schema editor.

use super::harness::*;
use crate::msg::SchemaMsg;

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
}

fn schema_state<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::schema_doc::SchemaDoc {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .expect("schema document open")
}

fn send_schema(h: &mut Harness<App>, message: SchemaMsg) {
    h.send(Msg::Schema(message));
    h.paint();
    h.paint();
}

fn tab(h: &mut Harness<App>, doc: &DocKey, index: usize) {
    send_schema(
        h,
        SchemaMsg::TabSelected {
            doc: doc.clone(),
            index,
        },
    );
}

#[test]
fn r12_step0_inspect_maps_schema() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r12-step0", 1024, 768) else {
        eprintln!("skipping r12_step0_inspect_maps_schema: test data is missing");
        return;
    };
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let state = schema_state(&h, &doc);
    eprintln!(
        "maps schema: field_rows={} enums={} layouts={:?} sample_records={} errors={:?}",
        state.field_rows.len(),
        state.enum_names.len(),
        state.layout_names,
        state.sample_record_rows.len(),
        state.schema_errors
    );
    eprintln!("layout rows: {}", state.layout_rows.len());
    for (tab_index, name) in ["fields", "groups", "enums", "layouts", "sample"]
        .iter()
        .enumerate()
    {
        tab(&mut h, &doc, tab_index);
        if tab_index == 2 {
            if let Some(row) = schema_state(&h, &doc)
                .enum_names
                .iter()
                .position(|name| name == "TileSpec")
            {
                send_schema(
                    &mut h,
                    SchemaMsg::SelectEnum {
                        doc: doc.clone(),
                        row,
                    },
                );
            }
        }
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("r12-step0-maps-{name}-1024x768.png"));
    }
    // Classic Dark
    let dark = h
        .ui()
        .theme()
        .expect("theme")
        .schemes()
        .position(|scheme| scheme.name == "Classic Dark")
        .expect("Classic Dark");
    h.send(Msg::Work(
        crate::dialogs::messages::WorkMsg::SettingsScheme(Some(dark)),
    ));
    settle(&mut h);
    tab(&mut h, &doc, 3);
    save_app_screenshot(&mut h, "r12-step0-maps-layouts-dark-1024x768.png");
}
