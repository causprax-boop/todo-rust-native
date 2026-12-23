use crate::model::{AccentColor, CustomTag, Priority};
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke,
    Vec2,
};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct M3Palette {
    pub surface: Color32,
    pub surface_container_lowest: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub primary: Color32,
    pub primary_hover: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub muted: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    pub divider: Color32,
    pub error: Color32,
    pub error_container: Color32,
    pub on_error_container: Color32,
    pub warning: Color32,
    pub success: Color32,
    pub success_container: Color32,
    pub shadow_soft: Color32,
    pub shadow_hover: Color32,
    pub dark: bool,
}

impl M3Palette {
    pub fn from_config(dark: bool, accent: AccentColor) -> Self {
        let (primary, primary_hover, on_primary, primary_container, on_primary_container) =
            match (dark, accent) {
                (false, AccentColor::Blue) => (
                    Color32::from_rgb(26, 115, 232),
                    Color32::from_rgb(21, 96, 198),
                    Color32::WHITE,
                    Color32::from_rgb(211, 227, 253),
                    Color32::from_rgb(10, 48, 105),
                ),
                (true, AccentColor::Blue) => (
                    Color32::from_rgb(138, 180, 248),
                    Color32::from_rgb(164, 197, 250),
                    Color32::from_rgb(6, 46, 111),
                    Color32::from_rgb(21, 61, 124),
                    Color32::from_rgb(211, 227, 253),
                ),
                (false, AccentColor::Violet) => (
                    Color32::from_rgb(103, 80, 164),
                    Color32::from_rgb(86, 65, 141),
                    Color32::WHITE,
                    Color32::from_rgb(234, 221, 255),
                    Color32::from_rgb(33, 0, 93),
                ),
                (true, AccentColor::Violet) => (
                    Color32::from_rgb(208, 188, 255),
                    Color32::from_rgb(224, 210, 255),
                    Color32::from_rgb(56, 30, 114),
                    Color32::from_rgb(79, 55, 139),
                    Color32::from_rgb(234, 221, 255),
                ),
                (false, AccentColor::Teal) => (
                    Color32::from_rgb(0, 121, 107),
                    Color32::from_rgb(0, 100, 88),
                    Color32::WHITE,
                    Color32::from_rgb(204, 242, 236),
                    Color32::from_rgb(0, 51, 45),
                ),
                (true, AccentColor::Teal) => (
                    Color32::from_rgb(128, 203, 196),
                    Color32::from_rgb(156, 216, 210),
                    Color32::from_rgb(0, 55, 48),
                    Color32::from_rgb(0, 77, 68),
                    Color32::from_rgb(204, 242, 236),
                ),
                (false, AccentColor::Green) => (
                    Color32::from_rgb(24, 128, 56),
                    Color32::from_rgb(19, 107, 46),
                    Color32::WHITE,
                    Color32::from_rgb(212, 240, 219),
                    Color32::from_rgb(10, 68, 27),
                ),
                (true, AccentColor::Green) => (
                    Color32::from_rgb(129, 201, 149),
                    Color32::from_rgb(157, 216, 173),
                    Color32::from_rgb(10, 61, 25),
                    Color32::from_rgb(21, 82, 41),
                    Color32::from_rgb(212, 240, 219),
                ),
                (false, AccentColor::Amber) => (
                    Color32::from_rgb(184, 98, 0),
                    Color32::from_rgb(156, 82, 0),
                    Color32::WHITE,
                    Color32::from_rgb(255, 229, 196),
                    Color32::from_rgb(77, 38, 0),
                ),
                (true, AccentColor::Amber) => (
                    Color32::from_rgb(253, 196, 120),
                    Color32::from_rgb(255, 214, 158),
                    Color32::from_rgb(77, 38, 0),
                    Color32::from_rgb(112, 59, 0),
                    Color32::from_rgb(255, 229, 196),
                ),
            };

        if dark {
            Self {
                surface: Color32::from_rgb(17, 19, 24),
                surface_container_lowest: Color32::from_rgb(26, 29, 36),
                surface_container_low: Color32::from_rgb(33, 37, 46),
                surface_container: Color32::from_rgb(41, 46, 56),
                surface_container_high: Color32::from_rgb(51, 57, 69),
                primary,
                primary_hover,
                on_primary,
                primary_container,
                on_primary_container,
                on_surface: Color32::from_rgb(232, 234, 237),
                on_surface_variant: Color32::from_rgb(174, 181, 191),
                muted: Color32::from_rgb(126, 134, 145),
                outline: Color32::from_rgb(112, 120, 132),
                outline_variant: Color32::from_rgb(48, 54, 65),
                divider: Color32::from_rgb(38, 43, 52),
                error: Color32::from_rgb(242, 139, 130),
                error_container: Color32::from_rgb(84, 26, 24),
                on_error_container: Color32::from_rgb(252, 232, 230),
                warning: Color32::from_rgb(253, 214, 99),
                success: Color32::from_rgb(129, 201, 149),
                success_container: Color32::from_rgb(21, 61, 35),
                shadow_soft: Color32::from_rgba_unmultiplied(0, 0, 0, 72),
                shadow_hover: Color32::from_rgba_unmultiplied(0, 0, 0, 110),
                dark: true,
            }
        } else {
            Self {
                surface: Color32::from_rgb(243, 246, 252),
                surface_container_lowest: Color32::from_rgb(255, 255, 255),
                surface_container_low: Color32::from_rgb(235, 240, 249),
                surface_container: Color32::from_rgb(225, 232, 244),
                surface_container_high: Color32::from_rgb(214, 223, 238),
                primary,
                primary_hover,
                on_primary,
                primary_container,
                on_primary_container,
                on_surface: Color32::from_rgb(26, 28, 30),
                on_surface_variant: Color32::from_rgb(73, 79, 86),
                muted: Color32::from_rgb(122, 130, 140),
                outline: Color32::from_rgb(142, 149, 159),
                outline_variant: Color32::from_rgb(223, 229, 238),
                divider: Color32::from_rgb(234, 239, 246),
                error: Color32::from_rgb(197, 34, 31),
                error_container: Color32::from_rgb(252, 232, 230),
                on_error_container: Color32::from_rgb(122, 21, 18),
                warning: Color32::from_rgb(176, 96, 0),
                success: Color32::from_rgb(24, 128, 56),
                success_container: Color32::from_rgb(230, 244, 234),
                shadow_soft: Color32::from_rgba_unmultiplied(15, 23, 42, 14),
                shadow_hover: Color32::from_rgba_unmultiplied(15, 23, 42, 26),
                dark: false,
            }
        }
    }

    pub fn accent_swatch(accent: AccentColor) -> Color32 {
        match accent {
            AccentColor::Blue => Color32::from_rgb(26, 115, 232),
            AccentColor::Violet => Color32::from_rgb(103, 80, 164),
            AccentColor::Teal => Color32::from_rgb(0, 121, 107),
            AccentColor::Green => Color32::from_rgb(24, 128, 56),
            AccentColor::Amber => Color32::from_rgb(184, 98, 0),
        }
    }

    pub fn priority_color(&self, priority: Priority) -> Color32 {
        match priority {
            Priority::High => self.error,
            Priority::Medium => self.warning,
            Priority::Low => self.outline,
        }
    }

    pub fn tag_swatch(color_index: u8) -> Color32 {
        match color_index % 6 {
            0 => Color32::from_rgb(30, 100, 220),
            1 => Color32::from_rgb(132, 68, 204),
            2 => Color32::from_rgb(17, 130, 118),
            3 => Color32::from_rgb(194, 104, 16),
            4 => Color32::from_rgb(212, 58, 92),
            _ => Color32::from_rgb(34, 139, 76),
        }
    }

    pub fn tag_colors_by_index(&self, color_index: u8) -> (Color32, Color32) {
        if self.dark {
            match color_index % 6 {
                0 => (Color32::from_rgb(25, 58, 102), Color32::from_rgb(174, 203, 250)),
                1 => (Color32::from_rgb(70, 42, 98), Color32::from_rgb(220, 191, 255)),
                2 => (Color32::from_rgb(18, 69, 64), Color32::from_rgb(154, 226, 217)),
                3 => (Color32::from_rgb(88, 54, 16), Color32::from_rgb(253, 214, 152)),
                4 => (Color32::from_rgb(92, 29, 48), Color32::from_rgb(255, 186, 205)),
                _ => (Color32::from_rgb(22, 68, 42), Color32::from_rgb(156, 226, 178)),
            }
        } else {
            match color_index % 6 {
                0 => (Color32::from_rgb(219, 234, 254), Color32::from_rgb(30, 64, 175)),
                1 => (Color32::from_rgb(243, 232, 255), Color32::from_rgb(107, 33, 168)),
                2 => (Color32::from_rgb(204, 251, 241), Color32::from_rgb(17, 94, 89)),
                3 => (Color32::from_rgb(254, 243, 199), Color32::from_rgb(146, 64, 14)),
                4 => (Color32::from_rgb(255, 228, 235), Color32::from_rgb(157, 23, 77)),
                _ => (Color32::from_rgb(220, 246, 228), Color32::from_rgb(22, 101, 52)),
            }
        }
    }

    pub fn tag_colors_for_name(&self, name: &str, tags: &[CustomTag]) -> (Color32, Color32) {
        if let Some(tag) = tags.iter().find(|t| t.name.eq_ignore_ascii_case(name)) {
            self.tag_colors_by_index(tag.color_index)
        } else {
            let hash = name.bytes().fold(0u8, |acc, b| acc.wrapping_add(b));
            self.tag_colors_by_index(hash)
        }
    }

    pub fn apply(&self, ctx: &egui::Context, font_scale: f32) {
        let s = font_scale.clamp(0.85, 1.25);
        let mut visuals = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };

        visuals.panel_fill = self.surface;
        visuals.window_fill = self.surface_container_lowest;
        visuals.override_text_color = Some(self.on_surface);
        visuals.extreme_bg_color = self.surface_container_lowest;
        visuals.faint_bg_color = self.surface_container_low;
        visuals.hyperlink_color = self.primary;

        visuals.selection.bg_fill = self.primary_container;
        visuals.selection.stroke = Stroke::new(1.0_f32, self.primary);

        visuals.widgets.noninteractive.bg_fill = self.surface;
        visuals.widgets.noninteractive.weak_bg_fill = self.surface_container_low;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.outline_variant);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.on_surface);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(12);

        visuals.widgets.inactive.bg_fill = self.surface_container_low;
        visuals.widgets.inactive.weak_bg_fill = self.surface_container_low;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.outline_variant);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, self.on_surface);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(12);

        visuals.widgets.hovered.bg_fill = self.surface_container;
        visuals.widgets.hovered.weak_bg_fill = self.surface_container;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, self.primary);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, self.on_surface);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(12);

        visuals.widgets.active.bg_fill = self.surface_container_high;
        visuals.widgets.active.weak_bg_fill = self.surface_container_high;
        visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, self.primary);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, self.on_surface);
        visuals.widgets.active.corner_radius = CornerRadius::same(12);

        visuals.widgets.open.bg_fill = self.surface_container;
        visuals.widgets.open.corner_radius = CornerRadius::same(12);

        visuals.window_shadow = Shadow {
            offset: [0, 8],
            blur: 22,
            spread: 0,
            color: self.shadow_hover,
        };
        visuals.popup_shadow = visuals.window_shadow;

        let mut style = (*ctx.style()).clone();
        style.visuals = visuals;
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size = Vec2::new(30.0, 28.0);
        style.spacing.scroll.floating = true;
        style.spacing.scroll.bar_width = 5.0;
        style.spacing.scroll.bar_outer_margin = 2.0;
        style.text_styles.insert(
            egui::TextStyle::Body,
            FontId::new(14.0 * s, FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            FontId::new(11.5 * s, FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            FontId::new(12.5 * s, FontFamily::Name("semibold".into())),
        );
        style.text_styles.insert(
            egui::TextStyle::Heading,
            FontId::new(24.0 * s, FontFamily::Name("bold".into())),
        );
        ctx.set_style(style);
    }

    pub fn card_shadow(&self, hovered: bool) -> Shadow {
        Shadow {
            offset: [0, if hovered { 4 } else { 2 }],
            blur: if hovered { 14 } else { 8 },
            spread: 0,
            color: if hovered {
                self.shadow_hover
            } else {
                self.shadow_soft
            },
        }
    }
}

pub fn bold_text(text: &str, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(FontId::new(size, FontFamily::Name("bold".into())))
        .color(color)
}

pub fn semibold_text(text: &str, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(FontId::new(size, FontFamily::Name("semibold".into())))
        .color(color)
}

pub fn install_modern_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fonts_dir = std::env::var_os("WINDIR")
        .map(|w| PathBuf::from(w).join("Fonts"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"));

    let default_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let default_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let mut load = |key: &str, file: &str| -> bool {
        let path = fonts_dir.join(file);
        if let Ok(bytes) = fs::read(path) {
            fonts
                .font_data
                .insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
            true
        } else {
            false
        }
    };

    let has_regular = load("segoe_ui", "segoeui.ttf");
    if has_regular {
        let mut prop_family = vec!["segoe_ui".to_owned()];
        prop_family.extend(default_prop.clone());
        fonts
            .families
            .insert(FontFamily::Proportional, prop_family);
    }

    let mut semibold_family = Vec::new();
    if load("segoe_ui_semibold", "seguisb.ttf") {
        semibold_family.push("segoe_ui_semibold".to_owned());
    } else if has_regular {
        semibold_family.push("segoe_ui".to_owned());
    }
    semibold_family.extend(default_prop.clone());
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), semibold_family);

    let mut bold_family = Vec::new();
    if load("segoe_ui_bold", "segoeuib.ttf") {
        bold_family.push("segoe_ui_bold".to_owned());
    } else if has_regular {
        bold_family.push("segoe_ui".to_owned());
    }
    bold_family.extend(default_prop);
    fonts
        .families
        .insert(FontFamily::Name("bold".into()), bold_family);

    if load("cascadia_mono", "CascadiaMono.ttf") {
        let mut mono_family = vec!["cascadia_mono".to_owned()];
        mono_family.extend(default_mono);
        fonts.families.insert(FontFamily::Monospace, mono_family);
    }

    ctx.set_fonts(fonts);
}
