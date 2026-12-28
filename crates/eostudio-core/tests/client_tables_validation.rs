use eostudio_core::client_tables::{ClientConstant, ClientTables};
use eostudio_core::index::RefIndex;
use eostudio_core::project::Project;
use eostudio_core::validate::{
    CLIENT_DRAWING_FRAMES, CLIENT_DRAWING_LAYER, CLIENT_DRAWING_RANGE, validate,
    validate_client_drawing_pictures,
};
use eostudio_egf::bitmap::BitmapFormat;

fn problems_for(tables: ClientTables) -> Vec<eostudio_core::validate::Problem> {
    let mut project = Project::from_preset("0.3.x", "Drawing validation").expect("preset");
    project.set_client_tables(tables);
    let refs = RefIndex::build(&project);
    validate(&project, &refs)
}

#[test]
fn values_outside_the_drawing_range_are_reported() {
    let mut tables = ClientTables::defaults_03x();
    tables.npc[10].x = 513;
    tables.places.iter_mut().next().unwrap().y = -600;
    let problems = problems_for(tables);
    let range: Vec<_> = problems
        .iter()
        .filter(|problem| problem.code == CLIENT_DRAWING_RANGE)
        .collect();
    assert_eq!(range.len(), 2, "{range:?}");
    assert!(
        range
            .iter()
            .any(|problem| problem.message.contains("NPC") && problem.message.contains("513"))
    );
    assert!(problem_contains(&range, "-600"));
}

fn problem_contains(problems: &[&eostudio_core::validate::Problem], needle: &str) -> bool {
    problems
        .iter()
        .any(|problem| problem.message.contains(needle))
}

#[test]
fn a_layer_switched_on_without_its_picture_is_reported() {
    let mut project = Project::from_preset("0.3.x", "Layer validation").expect("preset");
    // gfx024 exists but has no layer bitmaps for effect 1 (resources 101-103).
    for id in 200..=205u32 {
        project.gfx_insert_png("gfx024", id, Vec::new(), BitmapFormat::default_new());
    }
    let mut tables = project.client_tables.clone();
    for effect in &mut tables.effects {
        effect.behind = false;
        effect.blend = false;
        effect.front = false;
    }
    tables.effects[0].behind = true;
    tables.effects[0].blend = true;
    tables.effects[0].front = true;
    project.set_client_tables(tables);
    let refs = RefIndex::build(&project);
    let problems = validate(&project, &refs);
    let layer: Vec<_> = problems
        .iter()
        .filter(|problem| problem.code == CLIENT_DRAWING_LAYER)
        .collect();
    assert_eq!(layer.len(), 3, "{layer:?}");
    assert!(
        layer
            .iter()
            .any(|problem| problem.message.contains("Behind"))
    );
    // Switch off the default effects so only the deliberately broken row is reported.
    assert!(layer.iter().all(|problem| problem.message.contains("1")));
}

#[test]
fn frames_the_picture_does_not_have_are_reported() {
    let mut project = Project::from_preset("0.3.x", "Frame validation").expect("preset");
    for id in 1..=300u32 {
        project.gfx_insert_png("gfx024", id, Vec::new(), BitmapFormat::default_new());
    }
    let mut tables = project.client_tables.clone();
    for effect in &mut tables.effects {
        effect.behind = false;
        effect.blend = false;
        effect.front = false;
    }
    // Effect 1 (graphic 1) uses resources 101 (behind), 102 (blend), 103 (front).
    tables.effects[0].behind = true;
    tables.effects[0].blend = true;
    tables.effects[0].front = true;
    project.set_client_tables(tables);
    // Its default frames are 4; a 60 px sheet only has one frame; a 90 px sheet
    // cannot be split evenly into 4 frames.
    let problems = validate_client_drawing_pictures(&project, |file, id| {
        if file == "gfx024" {
            match id {
                101 => Some((60, 20)),
                102 => Some((90, 20)),
                103 => Some((120, 20)),
                _ => Some((160, 20)),
            }
        } else {
            None
        }
    });
    let frames: Vec<_> = problems
        .iter()
        .filter(|problem| problem.code == CLIENT_DRAWING_FRAMES)
        .collect();
    assert!(
        frames.iter().any(|problem| problem.message.contains("101")),
        "{frames:?}"
    );
    assert!(
        frames.iter().any(|problem| problem.message.contains("102")),
        "{frames:?}"
    );
    // 120 divides by 4 into 30 px frames.
    assert!(
        !frames.iter().any(|problem| problem.message.contains("103")),
        "{frames:?}"
    );
    // The defaults themselves are valid for a 4-frame 160 px sheet.
    assert!(problems.iter().all(|p| p.code != CLIENT_DRAWING_FRAMES
        || p.message.contains("101")
        || p.message.contains("102")
        || !p.message.contains("gfx024 10")));
    let _ = ClientConstant::SwingCellSize;
}
