//! Canonical JSON export and reader.

use super::GuiExportError;
use super::model::GuiExport;

/// Serializes the resolved model as canonical pretty JSON with a final newline.
pub fn write_json(model: &GuiExport) -> Result<String, GuiExportError> {
    let mut text = serde_json::to_string_pretty(model)
        .map_err(|error| GuiExportError::Json(error.to_string()))?;
    text.push('\n');
    Ok(text)
}

/// Reads `gui.json` back into the export model.
pub fn read_json(bytes: &[u8]) -> Result<GuiExport, GuiExportError> {
    serde_json::from_slice(bytes).map_err(|error| GuiExportError::Json(error.to_string()))
}
