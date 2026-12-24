use crate::model::{
    get_attachments_dir, get_cache_dir, is_allowed_image_filename, is_valid_yt_id, url_domain,
};
use crate::theme::{semibold_text, M3Palette};
use crate::win_util;
use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, CursorIcon, Frame, Layout, Margin, Pos2, Rect,
    RichText, Sense, Shape, Stroke, TextureHandle, TextureOptions, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

pub struct NotepadAssets {
    textures: HashMap<String, Option<TextureHandle>>,
    yt_pending: HashSet<String>,
    yt_results: Arc<Mutex<Vec<(String, bool)>>>,
}

impl NotepadAssets {
    pub fn new() -> Self {
        Self {
            textures: HashMap::new(),
            yt_pending: HashSet::new(),
            yt_results: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn poll_yt_results(&mut self, ctx: &egui::Context) {
        let mut drained = Vec::new();
        if let Ok(mut q) = self.yt_results.lock() {
            drained.append(&mut *q);
        }
        for (video_id, ok) in drained {
            self.yt_pending.remove(&video_id);
            let key = format!("yt:{video_id}");
            if ok {
                // Force reload from newly downloaded cache file on next draw.
                self.textures.remove(&key);
                ctx.request_repaint();
            } else {
                // Remember failure for this session so we don't retry in a loop.
                self.textures.insert(key, None);
            }
        }
    }

    pub fn evict_image(&mut self, file: &str) {
        self.textures.remove(&format!("img:{file}"));
    }

    pub fn get_image_texture(&mut self, ctx: &egui::Context, file: &str) -> Option<TextureHandle> {
        if !is_allowed_image_filename(file) {
            return None;
        }
        let key = format!("img:{file}");
        if let Some(entry) = self.textures.get(&key) {
            return entry.clone();
        }
        let path = get_attachments_dir().join(file);
        let tex = load_texture_from_path(ctx, &key, &path);
        self.textures.insert(key, tex.clone());
        tex
    }

    pub fn get_youtube_texture(
        &mut self,
        ctx: &egui::Context,
        video_id: &str,
    ) -> Option<TextureHandle> {
        if !is_valid_yt_id(video_id) {
            return None;
        }
        let key = format!("yt:{video_id}");
        if let Some(entry) = self.textures.get(&key) {
            return entry.clone();
        }
        let cache_path = get_cache_dir().join(format!("yt_{video_id}.jpg"));
        if cache_path.exists() {
            let tex = load_texture_from_path(ctx, &key, &cache_path);
            self.textures.insert(key, tex.clone());
            return tex;
        }
        if !self.yt_pending.contains(video_id) {
            self.yt_pending.insert(video_id.to_string());
            let vid = video_id.to_string();
            let results = Arc::clone(&self.yt_results);
            let ctx_clone = ctx.clone();
            thread::spawn(move || {
                let url = format!("https://img.youtube.com/vi/{vid}/hqdefault.jpg");
                let ok = win_util::download_file_quiet(&url, &cache_path);
                if let Ok(mut q) = results.lock() {
                    q.push((vid, ok));
                }
                ctx_clone.request_repaint();
            });
        }
        None
    }
}

fn load_texture_from_path(
    ctx: &egui::Context,
    name: &str,
    path: &Path,
) -> Option<TextureHandle> {
    let mut img = image::open(path).ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    if w > 1200 {
        let new_h = ((h as f64) * (1200.0 / w as f64)).round().max(1.0) as u32;
        img = img.resize(1200, new_h, image::imageops::FilterType::Triangle);
    }
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color_img = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Some(ctx.load_texture(name.to_string(), color_img, TextureOptions::LINEAR))
}

/// Renders a crisp 16:9 YouTube embed card. Returns `(open_clicked, copy_clicked, remove_clicked)`.
pub fn render_youtube_embed_card(
    ui: &mut egui::Ui,
    video_id: &str,
    url: &str,
    title: &str,
    is_saved: bool,
    tex: Option<&TextureHandle>,
    p: &M3Palette,
) -> (bool, bool, bool) {
    let mut open_clicked = false;
    let mut copy_clicked = false;
    let mut remove_clicked = false;

    Frame::NONE
        .fill(p.surface_container_low)
        .corner_radius(CornerRadius::same(14))
        .stroke(Stroke::new(1.0_f32, p.outline_variant))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            let max_w = ui.available_width().min(440.0).max(180.0);
            let thumb_h = (max_w * 9.0 / 16.0).clamp(110.0, 240.0);
            let (thumb_rect, thumb_resp) =
                ui.allocate_exact_size(Vec2::new(max_w, thumb_h), Sense::click());

            let painter = ui.painter();
            let radius = CornerRadius::same(10);
            if let Some(handle) = tex {
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                painter.image(handle.id(), thumb_rect, uv, Color32::WHITE);
                let scrim_alpha = if thumb_resp.hovered() { 38 } else { 68 };
                painter.rect_filled(
                    thumb_rect,
                    radius,
                    Color32::from_rgba_unmultiplied(0, 0, 0, scrim_alpha),
                );
            } else {
                painter.rect_filled(thumb_rect, radius, Color32::from_rgb(20, 22, 30));
                painter.text(
                    Pos2::new(thumb_rect.center().x, thumb_rect.bottom() - 22.0),
                    egui::Align2::CENTER_CENTER,
                    format!("youtube.com · {video_id}"),
                    egui::FontId::new(11.0, egui::FontFamily::Monospace),
                    Color32::from_rgb(165, 172, 190),
                );
            }

            // Centered red YouTube play button overlay
            let c = thumb_rect.center();
            let btn_size = if thumb_resp.hovered() {
                Vec2::new(58.0, 40.0)
            } else {
                Vec2::new(54.0, 37.0)
            };
            let play_bg = if thumb_resp.hovered() {
                Color32::from_rgb(255, 24, 56)
            } else {
                Color32::from_rgba_unmultiplied(235, 0, 40, 236)
            };
            painter.rect_filled(
                Rect::from_center_size(c, btn_size),
                CornerRadius::same(10),
                play_bg,
            );
            let tri = vec![
                Pos2::new(c.x - 6.5, c.y - 9.0),
                Pos2::new(c.x - 6.5, c.y + 9.0),
                Pos2::new(c.x + 10.0, c.y),
            ];
            painter.add(Shape::convex_polygon(tri, Color32::WHITE, Stroke::NONE));

            if thumb_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Click to watch on YouTube")
                .clicked()
            {
                open_clicked = true;
            }

            ui.add_space(7.0);
            ui.horizontal(|ui| {
                Frame::NONE
                    .fill(Color32::from_rgb(220, 28, 46))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(semibold_text("YouTube", 10.5, Color32::WHITE));
                    });
                let label = if !title.trim().is_empty() {
                    title.trim()
                } else if !is_saved {
                    "YouTube link (from note)"
                } else {
                    "YouTube video"
                };
                ui.add(
                    egui::Label::new(semibold_text(label, 12.2, p.on_surface)).truncate(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if is_saved && mini_action_btn(ui, "×", p.error, p).on_hover_text("Remove link").clicked() {
                        remove_clicked = true;
                    }
                    if mini_action_btn(ui, "Copy", p.on_surface_variant, p).clicked() {
                        copy_clicked = true;
                    }
                    if mini_action_btn(ui, "Watch", p.primary, p).clicked() {
                        open_clicked = true;
                    }
                });
            });
            ui.label(
                RichText::new(url)
                    .size(10.8)
                    .color(p.muted),
            );
        });

    (open_clicked, copy_clicked, remove_clicked)
}

/// Renders a clean clickable link card for non-YouTube URLs.
/// Returns `(open_clicked, copy_clicked, remove_clicked)`.
pub fn render_link_card(
    ui: &mut egui::Ui,
    url: &str,
    title: &str,
    is_saved: bool,
    p: &M3Palette,
) -> (bool, bool, bool) {
    let mut open_clicked = false;
    let mut copy_clicked = false;
    let mut remove_clicked = false;
    let domain = url_domain(url);

    Frame::NONE
        .fill(p.surface_container_low)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, p.outline_variant))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                Frame::NONE
                    .fill(p.primary_container)
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(semibold_text(&domain, 10.5, p.on_primary_container));
                    });
                let display = if !title.trim().is_empty() {
                    title.trim()
                } else {
                    url
                };
                if ui
                    .add(
                        egui::Label::new(semibold_text(display, 12.2, p.on_surface))
                            .truncate()
                            .sense(Sense::click()),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(url)
                    .clicked()
                {
                    open_clicked = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if is_saved && mini_action_btn(ui, "×", p.error, p).on_hover_text("Remove link").clicked() {
                        remove_clicked = true;
                    }
                    if mini_action_btn(ui, "Copy", p.on_surface_variant, p).clicked() {
                        copy_clicked = true;
                    }
                    if mini_action_btn(ui, "Open", p.primary, p).clicked() {
                        open_clicked = true;
                    }
                });
            });
            if !title.trim().is_empty() {
                ui.label(RichText::new(url).size(10.8).color(p.muted));
            }
        });

    (open_clicked, copy_clicked, remove_clicked)
}

fn mini_action_btn(ui: &mut egui::Ui, label: &str, fg: Color32, p: &M3Palette) -> egui::Response {
    let btn = egui::Button::new(semibold_text(label, 11.0, fg))
        .fill(p.surface_container_lowest)
        .stroke(Stroke::new(1.0_f32, p.outline_variant))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 21.0));
    ui.add(btn).on_hover_cursor(CursorIcon::PointingHand)
}

/// Inserts markdown formatting at the active char-index selection range (or end of text).
/// For `bold == true`, wraps selected text in `**...**` (or inserts `**bold**`).
pub fn apply_format_at_cursor(
    text: &mut String,
    selection: Option<(usize, usize)>,
    token: &str,
    wrap_bold: bool,
) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let (mut s, mut e) = selection.unwrap_or((len, len));
    s = s.min(len);
    e = e.min(len);
    if s > e {
        std::mem::swap(&mut s, &mut e);
    }

    let before: String = chars[..s].iter().collect();
    let selected: String = chars[s..e].iter().collect();
    let after: String = chars[e..].iter().collect();

    if wrap_bold {
        let inner = if selected.is_empty() {
            "bold"
        } else {
            selected.as_str()
        };
        let inserted = format!("**{inner}**");
        let new_text = format!("{before}{inserted}{after}");
        let new_start = s + 2;
        let new_end = new_start + inner.chars().count();
        *text = new_text;
        return (new_start, new_end);
    }

    let need_nl = !before.is_empty() && !before.ends_with('\n');
    let inserted = if need_nl {
        format!("\n{token}")
    } else {
        token.to_string()
    };
    let caret = s + inserted.chars().count();
    *text = format!("{before}{inserted}{after}");
    (caret, caret)
}

/// Renders Markdown preview (`# Heading`, `- bullet`, `- [ ]` / `- [x]` clickable checkboxes, `**bold**`).
/// Returns `true` if a checkbox was toggled and `text` was updated.
pub fn render_markdown_preview(
    ui: &mut egui::Ui,
    text: &mut String,
    font_scale: f32,
    p: &M3Palette,
) -> bool {
    if text.trim().is_empty() {
        ui.label(
            RichText::new("Nothing to preview yet — switch to Write to add notes.")
                .size(12.8 * font_scale)
                .color(p.muted),
        );
        return false;
    }

    let mut changed = false;
    let lines: Vec<String> = text.split('\n').map(String::from).collect();
    let mut updated_lines = lines.clone();

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        for (idx, raw_line) in lines.iter().enumerate() {
            let line = raw_line.trim_end_matches('\r');
            let trimmed = line.trim_start();
            let leading = &line[..line.len() - trimmed.len()];

            if trimmed.is_empty() {
                ui.add_space(4.0);
                continue;
            }

            if let Some(rest) = trimmed.strip_prefix("### ") {
                render_rich_inline(ui, rest, 14.2 * font_scale, true, p.on_surface, p);
            } else if let Some(rest) = trimmed.strip_prefix("## ") {
                render_rich_inline(ui, rest, 15.8 * font_scale, true, p.on_surface, p);
            } else if let Some(rest) = trimmed.strip_prefix("# ") {
                render_rich_inline(ui, rest, 17.8 * font_scale, true, p.on_surface, p);
            } else if let Some(rest) = trimmed
                .strip_prefix("- [ ] ")
                .or_else(|| trimmed.strip_prefix("* [ ] "))
            {
                let mut checked = false;
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut checked, "").changed() {
                        updated_lines[idx] = format!("{leading}- [x] {rest}");
                        changed = true;
                    }
                    render_rich_inline(ui, rest, 13.4 * font_scale, false, p.on_surface, p);
                });
            } else if let Some(rest) = trimmed
                .strip_prefix("- [x] ")
                .or_else(|| trimmed.strip_prefix("- [X] "))
                .or_else(|| trimmed.strip_prefix("* [x] "))
                .or_else(|| trimmed.strip_prefix("* [X] "))
            {
                let mut checked = true;
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut checked, "").changed() {
                        updated_lines[idx] = format!("{leading}- [ ] {rest}");
                        changed = true;
                    }
                    render_rich_inline_strike(ui, rest, 13.4 * font_scale, p.muted, p);
                });
            } else if let Some(rest) = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
            {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("•")
                            .size(14.0 * font_scale)
                            .strong()
                            .color(p.primary),
                    );
                    render_rich_inline(ui, rest, 13.4 * font_scale, false, p.on_surface, p);
                });
            } else {
                render_rich_inline(ui, line, 13.4 * font_scale, false, p.on_surface, p);
            }
        }
    });

    if changed {
        *text = updated_lines.join("\n");
    }
    changed
}

fn render_rich_inline(
    ui: &mut egui::Ui,
    line: &str,
    size: f32,
    force_bold: bool,
    color: Color32,
    p: &M3Palette,
) {
    let mut job = egui::text::LayoutJob::default();
    let mut rest = line;
    let mut bold = force_bold;
    let normal_font = egui::FontId::new(size, egui::FontFamily::Proportional);
    let bold_font = egui::FontId::new(size, egui::FontFamily::Name("semibold".into()));

    while let Some(pos) = rest.find("**") {
        let seg = &rest[..pos];
        if !seg.is_empty() {
            append_with_links(&mut job, seg, if bold { &bold_font } else { &normal_font }, color, p.primary, false);
        }
        bold = !bold;
        rest = &rest[pos + 2..];
    }
    if !rest.is_empty() {
        append_with_links(&mut job, rest, if bold { &bold_font } else { &normal_font }, color, p.primary, false);
    }
    ui.add(egui::Label::new(job).wrap());
}

fn render_rich_inline_strike(
    ui: &mut egui::Ui,
    line: &str,
    size: f32,
    color: Color32,
    p: &M3Palette,
) {
    let mut job = egui::text::LayoutJob::default();
    let font = egui::FontId::new(size, egui::FontFamily::Proportional);
    let cleaned = line.replace("**", "");
    append_with_links(&mut job, &cleaned, &font, color, p.primary, true);
    ui.add(egui::Label::new(job).wrap());
}

fn append_with_links(
    job: &mut egui::text::LayoutJob,
    text: &str,
    font: &egui::FontId,
    color: Color32,
    link_color: Color32,
    strike: bool,
) {
    let mut first = true;
    for part in text.split_inclusive(' ') {
        let is_link = part.trim_start().starts_with("https://")
            || part.trim_start().starts_with("http://");
        let _ = first;
        first = false;
        job.append(
            part,
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color: if is_link && !strike { link_color } else { color },
                underline: if is_link && !strike {
                    Stroke::new(1.0_f32, link_color)
                } else {
                    Stroke::NONE
                },
                strikethrough: if strike {
                    Stroke::new(1.2_f32, color)
                } else {
                    Stroke::NONE
                },
                ..Default::default()
            },
        );
    }
}
