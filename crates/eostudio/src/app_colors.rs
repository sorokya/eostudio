//! Named colors for the app's own drawings, derived from the active color
//! scheme. Colors the scheme already names (code token colors, warnings,
//! secondary text and field colors) are taken straight from it; only colors
//! that are the app's own have a light and a dark variant, chosen by
//! `Scheme::is_dark`.

use bevel::{Color, Scheme};

/// One contrast check: a foreground color on the background it is drawn on.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq)]
pub struct ColorContrast {
    pub name: String,
    pub foreground: Color,
    pub background: Color,
    pub minimum: f32,
}

/// The app's own interface colors for the active scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppColors {
    /// Field and canvas background.
    pub surface: Color,
    /// Dialog and toolbar face.
    pub panel: Color,

    pub code_keyword: Color,
    pub code_state: Color,
    pub code_action: Color,
    pub code_rule: Color,
    pub code_string: Color,
    pub code_number: Color,
    pub code_comment: Color,
    pub code_reference: Color,

    pub warning: Color,
    pub error: Color,
    pub info: Color,

    pub chip_background: Color,
    pub chip_border: Color,
    pub chip_text: Color,

    pub graph_background: Color,
    pub node_fill: Color,
    pub node_hover: Color,
    pub node_selected: Color,
    pub node_border: Color,
    pub node_title: Color,
    pub node_desc: Color,
    pub unreachable_fill: Color,
    pub unreachable_hover: Color,
    pub unreachable_border: Color,
    pub unreachable_text: Color,
    pub edge: Color,
    pub edge_label: Color,
    pub edge_hover: Color,
    pub edge_label_hover_background: Color,
    pub edge_label_hover_text: Color,

    pub curve_damage: Color,
    pub curve_accuracy: Color,
    pub curve_evade: Color,
    pub curve_armor: Color,
    pub curve_hp: Color,
    pub curve_tp: Color,
    pub curve_sp: Color,
    pub curve_axis: Color,
    pub curve_grid: Color,
    pub curve_label: Color,
    pub curve_title: Color,
    pub curve_hover: Color,
    pub curve_error: Color,
    pub curve_background: Color,

    pub diff_changed: Color,
    pub diff_before: Color,
    pub diff_after: Color,
    pub diff_line: Color,

    pub chosen_background: Color,
    pub chosen_text: Color,
}

fn rgb(value: u32) -> Color {
    Color::rgb(value)
}

/// WCAG relative luminance of a color (alpha ignored).
#[cfg(test)]
pub fn relative_luminance(color: Color) -> f32 {
    fn channel(value: u8) -> f32 {
        let value = f32::from(value) / 255.0;
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// WCAG contrast ratio between two colors, from 1 (equal) to 21 (black/white).
#[cfg(test)]
pub fn contrast_ratio(a: Color, b: Color) -> f32 {
    let a = relative_luminance(a);
    let b = relative_luminance(b);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl AppColors {
    /// Selects the light or dark set from the scheme's window lightness.
    pub fn from_scheme(scheme: &Scheme) -> Self {
        if scheme.is_dark() {
            Self::dark(scheme)
        } else {
            Self::light(scheme)
        }
    }

    fn light(scheme: &Scheme) -> Self {
        Self {
            surface: scheme.window,
            panel: scheme.button_face,

            code_keyword: scheme.code_keyword,
            code_state: scheme.code_function,
            code_action: scheme.code_template,
            code_rule: scheme.warning_text,
            code_string: scheme.error_text,
            code_number: scheme.code_type,
            code_comment: scheme.secondary_text,
            code_reference: scheme.value_text,

            warning: scheme.warning_text,
            error: rgb(0xa00000),
            info: rgb(0x005080),
            chip_background: rgb(0xe6eef8),
            chip_border: rgb(0x4a6490),
            chip_text: rgb(0x0f2f70),

            graph_background: scheme.window,
            node_fill: rgb(0xf2f6fb),
            node_hover: rgb(0xe4effc),
            node_selected: rgb(0xd8e8ff),
            node_border: rgb(0x35506e),
            node_title: rgb(0x14243a),
            node_desc: rgb(0x44505e),
            unreachable_fill: rgb(0xfdf0f0),
            unreachable_hover: rgb(0xfbe2e2),
            unreachable_border: rgb(0xb02020),
            unreachable_text: rgb(0xa01818),
            edge: rgb(0x3c5068),
            edge_label: rgb(0x20344c),
            edge_hover: rgb(0x1550b0),
            edge_label_hover_background: rgb(0xdce9ff),
            edge_label_hover_text: rgb(0x1550b0),

            curve_damage: rgb(0x1f4f9c),
            curve_accuracy: rgb(0x1f7030),
            curve_evade: rgb(0x8f4a0a),
            curve_armor: rgb(0x702f8a),
            curve_hp: rgb(0xa01818),
            curve_tp: rgb(0x006e6e),
            curve_sp: rgb(0x404040),
            curve_axis: rgb(0x6a6a6a),
            curve_grid: rgb(0x909090),
            curve_label: rgb(0x404040),
            curve_title: rgb(0x505050),
            curve_hover: rgb(0x606060),
            curve_error: rgb(0xa00000),
            curve_background: scheme.window,

            diff_changed: rgb(0xfff4cc),
            diff_before: rgb(0x7a1f1f),
            diff_after: rgb(0x185a20),
            diff_line: rgb(0xa08a40),

            chosen_background: rgb(0xdfe9f7),
            chosen_text: rgb(0x14243a),
        }
    }

    fn dark(scheme: &Scheme) -> Self {
        Self {
            surface: scheme.window,
            panel: scheme.button_face,

            code_keyword: scheme.code_keyword,
            code_state: scheme.code_function,
            code_action: scheme.code_template,
            code_rule: scheme.warning_text,
            code_string: scheme.error_text,
            code_number: scheme.code_type,
            code_comment: scheme.secondary_text,
            code_reference: scheme.value_text,

            warning: scheme.warning_text,
            error: rgb(0xff9a9a),
            info: rgb(0x8fd0ff),
            chip_background: rgb(0x26344c),
            chip_border: rgb(0x7fa3cc),
            chip_text: rgb(0xd8e8ff),

            graph_background: scheme.window,
            node_fill: rgb(0x242a33),
            node_hover: rgb(0x2b3647),
            node_selected: rgb(0x2e3f5a),
            node_border: rgb(0x9dbfe6),
            node_title: rgb(0xe8eef8),
            node_desc: rgb(0xb9c6d6),
            unreachable_fill: rgb(0x3a2222),
            unreachable_hover: rgb(0x4a2626),
            unreachable_border: rgb(0xff8080),
            unreachable_text: rgb(0xffb0b0),
            edge: rgb(0x93b1cf),
            edge_label: rgb(0xc2d4e8),
            edge_hover: rgb(0x7cc0ff),
            edge_label_hover_background: rgb(0x223854),
            edge_label_hover_text: rgb(0x7cc0ff),

            curve_damage: rgb(0x7fb3ff),
            curve_accuracy: rgb(0x7fe69a),
            curve_evade: rgb(0xffb066),
            curve_armor: rgb(0xd99cf0),
            curve_hp: rgb(0xff8f8f),
            curve_tp: rgb(0x70e6e6),
            curve_sp: rgb(0xc8c8c8),
            curve_axis: rgb(0xa0a0a0),
            curve_grid: rgb(0x787878),
            curve_label: rgb(0xd0d0d0),
            curve_title: rgb(0xc0c0c0),
            curve_hover: rgb(0xb0b0b0),
            curve_error: rgb(0xff9a9a),
            curve_background: scheme.window,

            diff_changed: rgb(0x3a3320),
            diff_before: rgb(0xffb0a0),
            diff_after: rgb(0x9ee8a8),
            diff_line: rgb(0x9a8a50),

            chosen_background: rgb(0x35496b),
            chosen_text: rgb(0xf2f6ff),
        }
    }

    /// Every named foreground color with the background it is drawn on.
    #[cfg(test)]
    pub fn contrast_pairs(&self) -> Vec<ColorContrast> {
        let mut pairs = Vec::new();
        let mut add = |name: String, foreground, background, minimum| {
            pairs.push(ColorContrast {
                name,
                foreground,
                background,
                minimum,
            });
        };
        for (name, color) in [
            ("code_keyword", self.code_keyword),
            ("code_state", self.code_state),
            ("code_action", self.code_action),
            ("code_rule", self.code_rule),
            ("code_string", self.code_string),
            ("code_number", self.code_number),
            ("code_comment", self.code_comment),
            ("code_reference", self.code_reference),
            ("warning", self.warning),
            ("error", self.error),
            ("info", self.info),
        ] {
            add(name.to_owned(), color, self.surface, 4.5);
        }
        for (name, color) in [
            ("warning_panel", self.warning),
            ("error_panel", self.error),
            ("info_panel", self.info),
        ] {
            add(name.to_owned(), color, self.panel, 4.5);
        }

        add(
            "chip_text".to_owned(),
            self.chip_text,
            self.chip_background,
            4.5,
        );
        add(
            "chip_border".to_owned(),
            self.chip_border,
            self.chip_background,
            4.5,
        );

        for (bg_name, bg) in [
            ("node_fill", self.node_fill),
            ("node_hover", self.node_hover),
            ("node_selected", self.node_selected),
            ("unreachable_fill", self.unreachable_fill),
            ("unreachable_hover", self.unreachable_hover),
        ] {
            add(format!("node_title/{bg_name}"), self.node_title, bg, 4.5);
            add(format!("node_desc/{bg_name}"), self.node_desc, bg, 4.5);
        }
        for (bg_name, bg) in [
            ("node_fill", self.node_fill),
            ("node_hover", self.node_hover),
            ("node_selected", self.node_selected),
        ] {
            add(format!("node_border/{bg_name}"), self.node_border, bg, 4.5);
        }
        for (bg_name, bg) in [
            ("unreachable_fill", self.unreachable_fill),
            ("unreachable_hover", self.unreachable_hover),
        ] {
            add(
                format!("unreachable_border/{bg_name}"),
                self.unreachable_border,
                bg,
                4.5,
            );
            add(
                format!("unreachable_text/{bg_name}"),
                self.unreachable_text,
                bg,
                4.5,
            );
        }
        for (name, color) in [
            ("edge", self.edge),
            ("edge_label", self.edge_label),
            ("edge_hover", self.edge_hover),
        ] {
            add(name.to_owned(), color, self.graph_background, 4.5);
        }
        add(
            "edge_label_hover_text".to_owned(),
            self.edge_label_hover_text,
            self.edge_label_hover_background,
            4.5,
        );
        add(
            "edge_hover_label_border".to_owned(),
            self.edge_hover,
            self.edge_label_hover_background,
            4.5,
        );

        for (name, color) in [
            ("curve_damage", self.curve_damage),
            ("curve_accuracy", self.curve_accuracy),
            ("curve_evade", self.curve_evade),
            ("curve_armor", self.curve_armor),
            ("curve_hp", self.curve_hp),
            ("curve_tp", self.curve_tp),
            ("curve_sp", self.curve_sp),
            ("curve_axis", self.curve_axis),
            ("curve_label", self.curve_label),
            ("curve_title", self.curve_title),
            ("curve_hover", self.curve_hover),
            ("curve_error", self.curve_error),
        ] {
            add(name.to_owned(), color, self.curve_background, 4.5);
        }
        add(
            "curve_grid".to_owned(),
            self.curve_grid,
            self.curve_background,
            3.0,
        );

        add(
            "diff_before".to_owned(),
            self.diff_before,
            self.diff_changed,
            4.5,
        );
        add(
            "diff_after".to_owned(),
            self.diff_after,
            self.diff_changed,
            4.5,
        );
        add(
            "diff_line".to_owned(),
            self.diff_line,
            self.diff_changed,
            3.0,
        );
        add(
            "chosen_text".to_owned(),
            self.chosen_text,
            self.chosen_background,
            4.5,
        );
        pairs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_ratio_matches_wcag_extremes() {
        let black = Color::rgb(0x000000);
        let white = Color::rgb(0xffffff);
        assert!((contrast_ratio(black, white) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(white, white) - 1.0).abs() < 0.01);
    }

    #[test]
    fn window_lightness_selects_the_color_variant() {
        let light_scheme = Scheme::windows_standard();
        let light = AppColors::from_scheme(&light_scheme);
        assert_eq!(light.surface, light_scheme.window);
        assert_eq!(light.code_keyword, light_scheme.code_keyword);
        assert_eq!(light.warning, light_scheme.warning_text);
        let dark_scheme = Scheme::classic_dark();
        assert!(dark_scheme.is_dark());
        let dark = AppColors::from_scheme(&dark_scheme);
        assert_eq!(dark.surface, dark_scheme.window);
        assert_eq!(dark.code_keyword, dark_scheme.code_keyword);
        assert_eq!(dark.warning, dark_scheme.warning_text);
        assert_ne!(light.surface, dark.surface);
        assert_ne!(light.info, dark.info);
    }
}
