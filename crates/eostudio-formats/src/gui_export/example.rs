//! Example viewer page files: `example/index.html`, `example/viewer.js` and
//! `example/gui.js` (the model as a script global so `file://` works).

use std::collections::BTreeMap;

use super::GuiExportError;
use super::model::GuiExport;

const INDEX_HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>EO Studio Interface Export</title>
<style>
  :root { color-scheme: light; --scale: 1; }
  * { box-sizing: border-box; }
  html, body { height: 100%; }
  body { margin: 0; background: #3a3a3a; color: #e6e6e6;
         font: 13px "MS Sans Serif", Tahoma, sans-serif;
         display: flex; flex-direction: column; overflow: hidden; }
  header { flex: 0 0 auto; display: flex; flex-wrap: wrap; gap: 8px;
           align-items: center; padding: 5px 10px; background: #c8c8c8;
           color: #000; border-bottom: 2px solid #808080; }
  header .title { font-weight: bold; margin-right: 6px; }
  header label { display: flex; gap: 4px; align-items: center; }
  select, button { font: inherit; }
  button { padding: 1px 8px; }
  .workspace { flex: 1 1 auto; min-height: 0; display: flex; }
  .screens { width: 230px; flex: 0 0 230px; background: #2c2c2c;
             border-right: 1px solid #555; overflow-y: auto;
             padding: 4px 0 6px; scrollbar-width: thin;
             scrollbar-color: #5a5a5a #242424; }
  .screens::-webkit-scrollbar { width: 10px; height: 10px; }
  .screens::-webkit-scrollbar-track { background: #242424; }
  .screens::-webkit-scrollbar-thumb { background: #5a5a5a;
             border: 2px solid #242424; }
  .screens::-webkit-scrollbar-thumb:hover { background: #737373; }
  .screens-title { padding: 1px 10px 4px; font-weight: bold; color: #d0d0d0; }
  .screen-group-title { padding: 7px 10px 2px; font-size: 11px;
                        font-weight: bold; color: #9e9e9e; }
  .screen-item { display: block; width: 100%; text-align: left; border: 0;
                 background: transparent; color: #e0e0e0; padding: 3px 10px 3px 16px;
                 cursor: pointer; white-space: nowrap; overflow: hidden;
                 text-overflow: ellipsis; }
  .screen-item:hover { background: #454545; }
  .screen-item.active { background: #295a9a; color: #fff; }
  main { flex: 1; min-width: 0; min-height: 0; display: flex;
         padding: 8px; overflow: auto; }
  .stage { flex: 0 0 auto; margin: auto; display: flex; flex-direction: column;
           align-items: center; gap: 4px; }
  canvas { flex: 0 0 auto; width: calc(640px * var(--scale));
           height: calc(480px * var(--scale)); background: #080808;
           image-rendering: pixelated; border: 2px solid #202020;
           box-shadow: 0 2px 10px rgba(0,0,0,.45); outline: none; }
  #info-line { flex: 0 0 auto; width: min(calc(640px * var(--scale) + 4px), 100%);
               height: 20px; color: #e6e6e6; font-size: 12px; line-height: 20px;
               white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .license { flex: 0 0 auto; padding: 2px 10px 4px; font-size: 10px;
             color: #b8b8b8; text-align: center; }
</style>
</head>
<body>
<header>
  <span class="title">EO Studio Interface</span>
  <label>Preview <select id="preview-select"></select></label>
  <label>Zoom <select id="zoom-select">
    <option value="1">1x</option>
    <option value="2">2x</option>
  </select></label>
  <button id="reset-button" type="button">Start Screen</button>
</header>
<div class="workspace">
  <aside class="screens">
    <div class="screens-title">Screens</div>
    <div id="screen-list"></div>
  </aside>
  <main>
    <div class="stage">
      <canvas id="screen-canvas" width="640" height="480"></canvas>
      <div id="info-line"></div>
    </div>
  </main>
</div>
<div class="license">Pictures come from the user's own Endless Online game files.</div>
<script src="gui.js"></script>
<script src="viewer.js"></script>
</body>
</html>
"#;

const VIEWER_JS: &str = include_str!("viewer.js");

/// Writes the example page files for one resolved export.
pub fn example_files(model: &GuiExport) -> Result<BTreeMap<String, Vec<u8>>, GuiExportError> {
    let mut files = BTreeMap::new();
    files.insert(
        "example/index.html".to_owned(),
        INDEX_HTML.as_bytes().to_vec(),
    );
    files.insert(
        "example/viewer.js".to_owned(),
        VIEWER_JS.as_bytes().to_vec(),
    );
    let mut script = String::from("window.GUI_EXPORT = ");
    script.push_str(
        &serde_json::to_string(model).map_err(|error| GuiExportError::Json(error.to_string()))?,
    );
    script.push_str(";\n");
    files.insert("example/gui.js".to_owned(), script.into_bytes());
    Ok(files)
}
