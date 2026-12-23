use crate::model::AccentColor;
use crate::theme::M3Palette;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

#[derive(Clone, Copy)]
pub enum Icon {
    Edit,
    Trash,
    Sun,
    Moon,
    Settings,
    Search,
    Close,
    Calendar,
    ArrowLeft,
    ArrowRight,
}

pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    size: f32,
    fg: Color32,
    hover_bg: Color32,
    rest_bg: Color32,
    tooltip: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if response.hovered() {
            painter.circle_filled(rect.center(), size * 0.5, hover_bg);
        }
        paint_icon(painter, icon, rect.center(), fg, if response.hovered() { hover_bg } else { rest_bg });
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

pub fn paint_icon(painter: &egui::Painter, icon: Icon, c: Pos2, fg: Color32, bg: Color32) {
    let s = Stroke::new(1.55_f32, fg);
    match icon {
        Icon::Edit => {
            painter.line_segment(
                [Pos2::new(c.x - 4.8, c.y + 4.8), Pos2::new(c.x + 3.8, c.y - 3.8)],
                Stroke::new(1.8_f32, fg),
            );
            painter.line_segment(
                [Pos2::new(c.x + 1.5, c.y - 5.0), Pos2::new(c.x + 5.0, c.y - 1.5)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x - 5.8, c.y + 5.8), Pos2::new(c.x + 5.2, c.y + 5.8)],
                Stroke::new(1.3_f32, fg),
            );
        }
        Icon::Trash => {
            painter.line_segment(
                [Pos2::new(c.x - 5.5, c.y - 3.5), Pos2::new(c.x + 5.5, c.y - 3.5)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x - 2.2, c.y - 5.8), Pos2::new(c.x + 2.2, c.y - 5.8)],
                s,
            );
            let body = Rect::from_min_max(
                Pos2::new(c.x - 4.1, c.y - 2.8),
                Pos2::new(c.x + 4.1, c.y + 5.5),
            );
            painter.rect_stroke(body, CornerRadius::same(2), s, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - 1.4, c.y - 0.5), Pos2::new(c.x - 1.4, c.y + 3.2)],
                Stroke::new(1.2_f32, fg),
            );
            painter.line_segment(
                [Pos2::new(c.x + 1.4, c.y - 0.5), Pos2::new(c.x + 1.4, c.y + 3.2)],
                Stroke::new(1.2_f32, fg),
            );
        }
        Icon::Sun => {
            painter.circle_stroke(c, 4.0, s);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let d = Vec2::new(a.cos(), a.sin());
                painter.line_segment([c + d * 6.0, c + d * 8.0], Stroke::new(1.5_f32, fg));
            }
        }
        Icon::Moon => {
            painter.circle_filled(c, 6.4, fg);
            painter.circle_filled(Pos2::new(c.x + 2.9, c.y - 2.1), 5.4, bg);
        }
        Icon::Settings => {
            painter.circle_stroke(c, 4.4, Stroke::new(1.8_f32, fg));
            painter.circle_stroke(c, 1.9, Stroke::new(1.4_f32, fg));
            for i in 0..6 {
                let a = (i as f32) * (std::f32::consts::TAU / 6.0);
                let d = Vec2::new(a.cos(), a.sin());
                painter.line_segment([c + d * 5.2, c + d * 7.4], Stroke::new(2.0_f32, fg));
            }
        }
        Icon::Search => {
            let sc = Pos2::new(c.x - 1.2, c.y - 1.2);
            painter.circle_stroke(sc, 4.8, s);
            painter.line_segment(
                [sc + Vec2::new(3.5, 3.5), sc + Vec2::new(6.8, 6.8)],
                Stroke::new(1.8_f32, fg),
            );
        }
        Icon::Close => {
            let d = 4.2_f32;
            painter.line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], s);
            painter.line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)], s);
        }
        Icon::Calendar => {
            let r = Rect::from_min_max(Pos2::new(c.x - 6.0, c.y - 5.0), Pos2::new(c.x + 6.0, c.y + 6.0));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Inside);
            painter.line_segment([Pos2::new(c.x - 6.0, c.y - 1.5), Pos2::new(c.x + 6.0, c.y - 1.5)], s);
            painter.line_segment([Pos2::new(c.x - 3.0, c.y - 7.0), Pos2::new(c.x - 3.0, c.y - 3.6)], s);
            painter.line_segment([Pos2::new(c.x + 3.0, c.y - 7.0), Pos2::new(c.x + 3.0, c.y - 3.6)], s);
        }
        Icon::ArrowLeft => {
            painter.line_segment([Pos2::new(c.x + 2.5, c.y - 4.0), Pos2::new(c.x - 2.0, c.y)], s);
            painter.line_segment([Pos2::new(c.x - 2.0, c.y), Pos2::new(c.x + 2.5, c.y + 4.0)], s);
        }
        Icon::ArrowRight => {
            painter.line_segment([Pos2::new(c.x - 2.5, c.y - 4.0), Pos2::new(c.x + 2.0, c.y)], s);
            painter.line_segment([Pos2::new(c.x + 2.0, c.y), Pos2::new(c.x - 2.5, c.y + 4.0)], s);
        }
    }
}

pub fn paint_grip_dots(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    for dy in [-4.0_f32, 0.0, 4.0] {
        for dx in [-2.2_f32, 2.2] {
            painter.circle_filled(Pos2::new(c.x + dx, c.y + dy), 1.2_f32, color);
        }
    }
}

pub fn paint_brand_badge(painter: &egui::Painter, rect: Rect, bg: Color32, fg: Color32) {
    painter.rect_filled(rect, CornerRadius::same(12), bg);
    let c = rect.center();
    let s = Stroke::new(2.8_f32, fg);
    let p0 = Pos2::new(c.x - 8.5, c.y + 0.5);
    let p1 = Pos2::new(c.x - 2.3, c.y + 6.8);
    let p2 = Pos2::new(c.x + 8.8, c.y - 6.0);
    painter.line_segment([p0, p1], s);
    painter.line_segment([p1, p2], s);
}

pub fn paint_clock_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = Stroke::new(1.4_f32, color);
    painter.circle_stroke(c, 6.2, s);
    painter.line_segment([c, Pos2::new(c.x, c.y - 3.6)], s);
    painter.line_segment([c, Pos2::new(c.x + 2.8, c.y + 1.0)], s);
}

pub fn paint_check_large(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = Stroke::new(2.4_f32, color);
    let p0 = Pos2::new(c.x - 8.5, c.y + 0.5);
    let p1 = Pos2::new(c.x - 2.5, c.y + 6.5);
    let p2 = Pos2::new(c.x + 9.0, c.y - 5.5);
    painter.line_segment([p0, p1], s);
    painter.line_segment([p1, p2], s);
}

pub fn build_app_icon_rgba(accent: AccentColor) -> (Vec<u8>, u32, u32) {
    let size = 64_u32;
    let mut rgba = vec![0_u8; (size * size * 4) as usize];
    let radius = 14.0_f32;
    let c = M3Palette::accent_swatch(accent);
    let bg = [c.r(), c.g(), c.b()];

    let dist_to_segment = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let abx = bx - ax;
        let aby = by - ay;
        let len_sq = abx * abx + aby * aby;
        let t = (((px - ax) * abx + (py - ay) * aby) / len_sq).clamp(0.0, 1.0);
        let dx = px - (ax + t * abx);
        let dy = py - (ay + t * aby);
        (dx * dx + dy * dy).sqrt()
    };

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            let qx = (px - 32.0).abs() - (30.0 - radius);
            let qy = (py - 32.0).abs() - (30.0 - radius);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt()
                + qx.max(qy).min(0.0)
                - radius;
            let alpha = (0.5 - outside).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }

            let d1 = dist_to_segment(px, py, 19.0, 33.5, 28.5, 43.0);
            let d2 = dist_to_segment(px, py, 28.5, 43.0, 46.5, 23.0);
            let d_check = d1.min(d2);
            let check_mix = (3.8 - d_check).clamp(0.0, 1.0);

            let r = (bg[0] as f32 * (1.0 - check_mix) + 255.0 * check_mix) as u8;
            let g = (bg[1] as f32 * (1.0 - check_mix) + 255.0 * check_mix) as u8;
            let b = (bg[2] as f32 * (1.0 - check_mix) + 255.0 * check_mix) as u8;
            let a = (alpha * 255.0) as u8;

            let idx = ((y * size + x) * 4) as usize;
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = a;
        }
    }

    (rgba, size, size)
}
