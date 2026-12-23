use crate::model::AccentColor;
use crate::theme::M3Palette;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CatMood {
    Happy,
    Sleep,
    #[allow(dead_code)]
    Active,
    Hurry,
}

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
    Pin,
    Expand,
    Checklist,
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
        paint_icon(
            painter,
            icon,
            rect.center(),
            fg,
            if response.hovered() { hover_bg } else { rest_bg },
        );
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
            let r = Rect::from_min_max(
                Pos2::new(c.x - 6.0, c.y - 5.0),
                Pos2::new(c.x + 6.0, c.y + 6.0),
            );
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Inside);
            painter.line_segment([Pos2::new(c.x - 6.0, c.y - 1.5), Pos2::new(c.x + 6.0, c.y - 1.5)], s);
            painter.line_segment([Pos2::new(c.x - 3.0, c.y - 7.0), Pos2::new(c.x - 3.0, c.y - 3.6)], s);
            painter.line_segment([Pos2::new(c.x + 3.0, c.y - 7.0), Pos2::new(c.x + 3.0, c.y - 3.6)], s);
        }
        Icon::Pin => {
            let box_r = Rect::from_min_max(
                Pos2::new(c.x - 6.0, c.y - 5.5),
                Pos2::new(c.x + 6.0, c.y + 5.5),
            );
            painter.rect_stroke(box_r, CornerRadius::same(2), s, StrokeKind::Inside);
            let inner = Rect::from_min_max(
                Pos2::new(c.x - 0.5, c.y - 0.5),
                Pos2::new(c.x + 4.0, c.y + 3.5),
            );
            painter.rect_filled(inner, CornerRadius::same(1), fg);
        }
        Icon::Expand => {
            painter.line_segment([Pos2::new(c.x - 5.0, c.y + 5.0), Pos2::new(c.x + 5.0, c.y - 5.0)], s);
            painter.line_segment([Pos2::new(c.x + 1.0, c.y - 5.0), Pos2::new(c.x + 5.0, c.y - 5.0)], s);
            painter.line_segment([Pos2::new(c.x + 5.0, c.y - 1.0), Pos2::new(c.x + 5.0, c.y - 5.0)], s);
            painter.line_segment([Pos2::new(c.x - 5.0, c.y + 1.0), Pos2::new(c.x - 5.0, c.y + 5.0)], s);
            painter.line_segment([Pos2::new(c.x - 1.0, c.y + 5.0), Pos2::new(c.x - 5.0, c.y + 5.0)], s);
        }
        Icon::Checklist => {
            for dy in [-4.0_f32, 0.0, 4.0] {
                painter.circle_filled(Pos2::new(c.x - 4.8, c.y + dy), 1.3, fg);
                painter.line_segment(
                    [Pos2::new(c.x - 1.6, c.y + dy), Pos2::new(c.x + 5.4, c.y + dy)],
                    Stroke::new(1.4_f32, fg),
                );
            }
        }
    }
}

pub fn paint_grip_dots(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    for dy in [-4.0_f32, 0.0, 4.0] {
        for dx in [-2.0_f32, 2.0] {
            painter.circle_filled(Pos2::new(c.x + dx, c.y + dy), 1.2_f32, color);
        }
    }
}

/// Paints an animated flat 2D cat face for Happy, Sleep, Active, or Hurry moods.
pub fn paint_cat_face(
    painter: &egui::Painter,
    rect: Rect,
    mood: CatMood,
    body_color: Color32,
    ear_inner_color: Color32,
    ink_color: Color32,
    accent_color: Color32,
    time: f64,
) {
    let u = rect.width().min(rect.height()) / 32.0;
    // Gentle wiggle on Hurry cat
    let wiggle_x = if mood == CatMood::Hurry {
        ((time * 10.0).sin() as f32) * 0.9 * u
    } else {
        0.0
    };
    let breathe_y = match mood {
        CatMood::Sleep => ((time * 2.0).sin() as f32) * 0.55 * u,
        CatMood::Happy => -((time * 3.6).sin().abs() as f32) * 0.7 * u,
        _ => 0.0,
    };
    let c = Pos2::new(rect.center().x + wiggle_x, rect.center().y + breathe_y);
    let pt = |dx: f32, dy: f32| Pos2::new(c.x + dx * u, c.y + dy * u);

    let ear_tilt = if mood == CatMood::Hurry { 1.3 } else { 0.0 };

    let left_ear = vec![pt(-10.5, 1.0), pt(-9.6 - ear_tilt, -10.8), pt(-1.8, -3.6)];
    let right_ear = vec![pt(10.5, 1.0), pt(9.6 + ear_tilt, -10.8), pt(1.8, -3.6)];
    painter.add(Shape::convex_polygon(left_ear, body_color, Stroke::NONE));
    painter.add(Shape::convex_polygon(right_ear, body_color, Stroke::NONE));

    let left_in = vec![
        pt(-8.2, -1.6),
        pt(-7.8 - ear_tilt * 0.7, -7.8),
        pt(-3.8, -4.0),
    ];
    let right_in = vec![
        pt(8.2, -1.6),
        pt(7.8 + ear_tilt * 0.7, -7.8),
        pt(3.8, -4.0),
    ];
    painter.add(Shape::convex_polygon(left_in, ear_inner_color, Stroke::NONE));
    painter.add(Shape::convex_polygon(right_in, ear_inner_color, Stroke::NONE));

    let head = Rect::from_center_size(pt(0.0, 2.2), Vec2::new(22.4 * u, 17.6 * u));
    painter.rect_filled(
        head,
        CornerRadius::same((8.8 * u).round().clamp(2.0, 255.0) as u8),
        body_color,
    );

    let line_w = (1.5 * u).max(1.0);
    let ink_stroke = Stroke::new(line_w, ink_color);

    match mood {
        CatMood::Happy => {
            // Joyful ^ ^ smiling eyes
            for sx in [-4.6_f32, 4.6] {
                painter.line_segment([pt(sx - 2.3, 2.2), pt(sx, 0.2)], ink_stroke);
                painter.line_segment([pt(sx, 0.2), pt(sx + 2.3, 2.2)], ink_stroke);
            }
            // Rosy blush cheeks
            painter.circle_filled(pt(-7.1, 3.6), (1.55 * u).max(1.0), ear_inner_color);
            painter.circle_filled(pt(7.1, 3.6), (1.55 * u).max(1.0), ear_inner_color);
            // Tiny pink nose + happy smile
            painter.add(Shape::convex_polygon(
                vec![pt(-1.4, 3.3), pt(1.4, 3.3), pt(0.0, 4.7)],
                ear_inner_color,
                Stroke::NONE,
            ));
            painter.line_segment([pt(0.0, 4.7), pt(-1.6, 6.2)], ink_stroke);
            painter.line_segment([pt(-1.6, 6.2), pt(-3.1, 5.2)], ink_stroke);
            painter.line_segment([pt(0.0, 4.7), pt(1.6, 6.2)], ink_stroke);
            painter.line_segment([pt(1.6, 6.2), pt(3.1, 5.2)], ink_stroke);
            // Twinkling sparkle near ear
            let pulse = 0.75 + 0.25 * ((time * 4.5).sin() as f32);
            let sp = pt(11.0, -8.5);
            let sp_r = 2.6 * u * pulse;
            let sp_stroke = Stroke::new((1.15 * u).max(0.85), accent_color);
            painter.line_segment(
                [Pos2::new(sp.x - sp_r, sp.y), Pos2::new(sp.x + sp_r, sp.y)],
                sp_stroke,
            );
            painter.line_segment(
                [Pos2::new(sp.x, sp.y - sp_r), Pos2::new(sp.x, sp.y + sp_r)],
                sp_stroke,
            );
        }
        CatMood::Sleep => {
            for sx in [-4.5_f32, 4.5] {
                painter.line_segment([pt(sx - 2.2, 0.8), pt(sx, 2.2)], ink_stroke);
                painter.line_segment([pt(sx, 2.2), pt(sx + 2.2, 0.8)], ink_stroke);
            }
            painter.circle_filled(pt(0.0, 4.4), (1.1 * u).max(0.9), ear_inner_color);
            // Gently drifting 'z'
            let drift = ((time * 1.4).rem_euclid(1.0)) as f32;
            let z_alpha = (1.0 - (drift - 0.5).abs() * 1.6).clamp(0.35, 1.0);
            let z_col = accent_color.gamma_multiply(z_alpha);
            let z_stroke = Stroke::new((1.25 * u).max(0.9), z_col);
            let oy = -drift * 3.0;
            let ox = drift * 1.5;
            let z0 = pt(8.0 + ox, -9.8 + oy);
            let z1 = pt(11.8 + ox, -9.8 + oy);
            let z2 = pt(8.0 + ox, -5.8 + oy);
            let z3 = pt(11.8 + ox, -5.8 + oy);
            painter.line_segment([z0, z1], z_stroke);
            painter.line_segment([z1, z2], z_stroke);
            painter.line_segment([z2, z3], z_stroke);
        }
        CatMood::Active => {
            // Natural periodic eye blink every ~4.2 seconds
            let blink = (time.rem_euclid(4.2)) > 4.02;
            if blink {
                for sx in [-4.6_f32, 4.6] {
                    painter.line_segment([pt(sx - 2.0, 1.2), pt(sx + 2.0, 1.2)], ink_stroke);
                }
            } else {
                for sx in [-4.6_f32, 4.6] {
                    painter.circle_filled(pt(sx, 1.2), (1.85 * u).max(1.1), ink_color);
                    painter.circle_filled(pt(sx - 0.55, 0.55), (0.65 * u).max(0.5), body_color);
                }
            }
            painter.add(Shape::convex_polygon(
                vec![pt(-1.6, 3.6), pt(1.6, 3.6), pt(0.0, 5.2)],
                ear_inner_color,
                Stroke::NONE,
            ));
            painter.line_segment([pt(0.0, 5.2), pt(-2.1, 6.8)], ink_stroke);
            painter.line_segment([pt(0.0, 5.2), pt(2.1, 6.8)], ink_stroke);
            let ws = Stroke::new((0.95 * u).max(0.7), ink_color);
            painter.line_segment([pt(-13.0, 2.8), pt(-8.5, 3.5)], ws);
            painter.line_segment([pt(-12.6, 5.8), pt(-8.5, 5.2)], ws);
            painter.line_segment([pt(13.0, 2.8), pt(8.5, 3.5)], ws);
            painter.line_segment([pt(12.6, 5.8), pt(8.5, 5.2)], ws);
        }
        CatMood::Hurry => {
            for sx in [-4.8_f32, 4.8] {
                painter.circle_filled(pt(sx, 1.0), (2.35 * u).max(1.4), ink_color);
                painter.circle_filled(pt(sx - 0.7, 0.25), (0.85 * u).max(0.6), Color32::WHITE);
            }
            painter.circle_filled(pt(0.0, 5.8), (1.7 * u).max(1.1), ink_color);
            painter.circle_filled(pt(0.0, 6.2), (0.85 * u).max(0.6), ear_inner_color);
            // Pulsing exclamation mark
            let pulse = 0.8 + 0.2 * ((time * 8.0).sin() as f32);
            let bang_stroke = Stroke::new((2.1 * u * pulse).max(1.3), accent_color);
            painter.line_segment([pt(12.2, -12.0), pt(12.2, -6.4)], bang_stroke);
            painter.circle_filled(pt(12.2, -3.6), (1.25 * u * pulse).max(0.9), accent_color);
        }
    }
}

pub fn paint_brand_cat_badge(
    painter: &egui::Painter,
    rect: Rect,
    mood: CatMood,
    p: &M3Palette,
    time: f64,
) {
    let bg = match mood {
        CatMood::Hurry => p.error,
        CatMood::Happy => p.success,
        CatMood::Sleep | CatMood::Active => p.primary,
    };
    painter.rect_filled(rect, CornerRadius::same(12), bg);

    let inner = rect.shrink(rect.width() * 0.14);
    let pink = Color32::from_rgb(244, 143, 177);
    let ink = Color32::from_rgb(22, 38, 68);
    let accent = Color32::from_rgb(255, 240, 138);
    paint_cat_face(painter, inner, mood, Color32::WHITE, pink, ink, accent, time);
}

pub fn paint_clock_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = Stroke::new(1.4_f32, color);
    painter.circle_stroke(c, 6.2, s);
    painter.line_segment([c, Pos2::new(c.x, c.y - 3.6)], s);
    painter.line_segment([c, Pos2::new(c.x + 2.8, c.y + 1.0)], s);
}

/// Builds the 64x64 RGBA window/tray icon matching our upright 2D cat face.
pub fn build_app_icon_rgba(accent: AccentColor) -> (Vec<u8>, u32, u32) {
    let size = 64_u32;
    let mut rgba = vec![0_u8; (size * size * 4) as usize];
    let c = M3Palette::accent_swatch(accent);
    let bg = [c.r() as f32, c.g() as f32, c.b() as f32];
    let white = [255.0_f32, 255.0, 255.0];
    let pink = [244.0_f32, 143.0, 177.0];
    let ink = [22.0_f32, 38.0, 68.0];
    let radius = 14.0_f32;

    let sd_circle = |px: f32, py: f32, cx: f32, cy: f32, r: f32| -> f32 {
        (px - cx).hypot(py - cy) - r
    };
    let sd_ellipse = |px: f32, py: f32, cx: f32, cy: f32, rx: f32, ry: f32| -> f32 {
        let nx = (px - cx) / rx;
        let ny = (py - cy) / ry;
        (nx.hypot(ny) - 1.0) * rx.min(ry)
    };
    let sd_triangle =
        |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32| -> f32 {
            let edge = |x1: f32, y1: f32, x2: f32, y2: f32| -> (f32, f32) {
                let ex = x2 - x1;
                let ey = y2 - y1;
                let wx = px - x1;
                let wy = py - y1;
                let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
                let dx = wx - ex * t;
                let dy = wy - ey * t;
                (dx * dx + dy * dy, ex * wy - ey * wx)
            };
            let (d1, c1) = edge(ax, ay, bx, by);
            let (d2, c2) = edge(bx, by, cx, cy);
            let (d3, c3) = edge(cx, cy, ax, ay);
            let dist = d1.min(d2).min(d3).sqrt();
            let inside = (c1 >= 0.0 && c2 >= 0.0 && c3 >= 0.0)
                || (c1 <= 0.0 && c2 <= 0.0 && c3 <= 0.0);
            if inside { -dist } else { dist }
        };
    let sd_seg = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let abx = bx - ax;
        let aby = by - ay;
        let t = (((px - ax) * abx + (py - ay) * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
        (px - (ax + t * abx)).hypot(py - (ay + t * aby))
    };
    let cov = |sd: f32| -> f32 { (0.5 - sd / 0.85).clamp(0.0, 1.0) };
    let blend = |dst: [f32; 3], src: [f32; 3], a: f32| -> [f32; 3] {
        [
            dst[0] * (1.0 - a) + src[0] * a,
            dst[1] * (1.0 - a) + src[1] * a,
            dst[2] * (1.0 - a) + src[2] * a,
        ]
    };

    for y in 0..size {
        let py = y as f32 + 0.5;
        for x in 0..size {
            let px = x as f32 + 0.5;
            let qx = (px - 32.0).abs() - (30.0 - radius);
            let qy = (py - 32.0).abs() - (30.0 - radius);
            let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            let alpha = (0.5 - outside).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }

            let mut col = bg;

            let d_head = sd_ellipse(px, py, 32.0, 38.0, 18.2, 14.5);
            let d_ear_l = sd_triangle(px, py, 15.2, 35.0, 16.8, 15.0, 29.8, 26.8) - 1.4;
            let d_ear_r = sd_triangle(px, py, 48.8, 35.0, 47.2, 15.0, 34.2, 26.8) - 1.4;
            col = blend(col, white, cov(d_head.min(d_ear_l).min(d_ear_r)));

            let d_in_l = sd_triangle(px, py, 19.0, 30.0, 19.2, 19.8, 26.2, 26.0) - 0.8;
            let d_in_r = sd_triangle(px, py, 45.0, 30.0, 44.8, 19.8, 37.8, 26.0) - 0.8;
            col = blend(col, pink, cov(d_in_l.min(d_in_r)));

            let d_eye_l = sd_circle(px, py, 25.2, 36.2, 2.55);
            let d_eye_r = sd_circle(px, py, 38.8, 36.2, 2.55);
            col = blend(col, ink, cov(d_eye_l.min(d_eye_r)));

            let d_glint_l = sd_circle(px, py, 24.4, 35.3, 0.9);
            let d_glint_r = sd_circle(px, py, 38.0, 35.3, 0.9);
            col = blend(col, white, cov(d_glint_l.min(d_glint_r)));

            let d_blush_l = sd_ellipse(px, py, 20.6, 40.8, 2.6, 1.5);
            let d_blush_r = sd_ellipse(px, py, 43.4, 40.8, 2.6, 1.5);
            col = blend(col, pink, cov(d_blush_l.min(d_blush_r)) * 0.65);

            let d_nose = sd_triangle(px, py, 29.8, 39.2, 34.2, 39.2, 32.0, 41.8) - 0.35;
            col = blend(col, pink, cov(d_nose));

            let d_m1 = sd_seg(px, py, 32.0, 41.8, 29.3, 43.9) - 0.85;
            let d_m2 = sd_seg(px, py, 32.0, 41.8, 34.7, 43.9) - 0.85;
            col = blend(col, ink, cov(d_m1.min(d_m2)));

            let d_w1 = sd_seg(px, py, 10.5, 38.6, 19.6, 39.8) - 0.72;
            let d_w2 = sd_seg(px, py, 11.2, 43.0, 19.6, 42.2) - 0.72;
            let d_w3 = sd_seg(px, py, 53.5, 38.6, 44.4, 39.8) - 0.72;
            let d_w4 = sd_seg(px, py, 52.8, 43.0, 44.4, 42.2) - 0.72;
            col = blend(col, ink, cov(d_w1.min(d_w2).min(d_w3).min(d_w4)) * 0.65);

            let idx = ((y * size + x) * 4) as usize;
            rgba[idx] = col[0].round() as u8;
            rgba[idx + 1] = col[1].round() as u8;
            rgba[idx + 2] = col[2].round() as u8;
            rgba[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }

    (rgba, size, size)
}
