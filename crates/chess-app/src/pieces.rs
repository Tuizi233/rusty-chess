//! Vector chess piece silhouettes rendered directly with [`Painter`].
//!
//! Drawing pieces with geometric primitives avoids relying on external image
//! assets or OS-specific Unicode chess fonts.

use chess_core::{Color, Role};
use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

struct Palette {
    fill: Color32,
    outline: Color32,
    detail: Color32,
}

fn palette_for(color: Color) -> Palette {
    match color {
        Color::White => Palette {
            fill: Color32::from_rgb(250, 247, 240),
            outline: Color32::from_rgb(30, 30, 30),
            detail: Color32::from_rgb(55, 55, 55),
        },
        Color::Black => Palette {
            fill: Color32::from_rgb(38, 38, 38),
            outline: Color32::from_rgb(16, 16, 16),
            detail: Color32::from_rgb(230, 224, 212),
        },
    }
}

#[inline]
fn pt(rect: Rect, x: f32, y: f32) -> Pos2 {
    Pos2::new(
        rect.left() + x * rect.width(),
        rect.top() + y * rect.height(),
    )
}

fn draw_poly(painter: &Painter, rect: Rect, coords: &[(f32, f32)], pal: &Palette, stroke_w: f32) {
    let points: Vec<Pos2> = coords.iter().map(|&(x, y)| pt(rect, x, y)).collect();
    painter.add(Shape::convex_polygon(
        points,
        pal.fill,
        Stroke::new(stroke_w, pal.outline),
    ));
}

fn draw_base(painter: &Painter, rect: Rect, pal: &Palette, stroke_w: f32) {
    draw_poly(
        painter,
        rect,
        &[(0.20, 0.88), (0.80, 0.88), (0.75, 0.78), (0.25, 0.78)],
        pal,
        stroke_w,
    );
    painter.line_segment(
        [pt(rect, 0.25, 0.83), pt(rect, 0.75, 0.83)],
        Stroke::new((stroke_w * 0.85).max(1.0), pal.detail),
    );
}

/// Draw a recognizable Staunton-style chess piece inside `rect`.
pub fn draw_piece(painter: &Painter, rect: Rect, color: Color, role: Role) {
    let pal = palette_for(color);
    let s = rect.width().min(rect.height());
    let stroke_w = (s * 0.032).clamp(1.2, 2.5);
    let detail_stroke = Stroke::new((stroke_w * 0.9).max(1.0), pal.detail);
    let outline_stroke = Stroke::new(stroke_w, pal.outline);

    match role {
        Role::Pawn => {
            draw_base(painter, rect, &pal, stroke_w);
            draw_poly(
                painter,
                rect,
                &[(0.31, 0.78), (0.69, 0.78), (0.58, 0.45), (0.42, 0.45)],
                &pal,
                stroke_w,
            );
            // Collar
            draw_poly(
                painter,
                rect,
                &[(0.35, 0.48), (0.65, 0.48), (0.62, 0.42), (0.38, 0.42)],
                &pal,
                stroke_w,
            );
            // Head
            let head_c = pt(rect, 0.50, 0.30);
            let head_r = s * 0.145;
            painter.circle_filled(head_c, head_r, pal.fill);
            painter.circle_stroke(head_c, head_r, outline_stroke);
        }
        Role::Rook => {
            draw_base(painter, rect, &pal, stroke_w);
            // Tower body
            draw_poly(
                painter,
                rect,
                &[(0.30, 0.78), (0.70, 0.78), (0.65, 0.36), (0.35, 0.36)],
                &pal,
                stroke_w,
            );
            // Battlement platform
            draw_poly(
                painter,
                rect,
                &[(0.27, 0.36), (0.73, 0.36), (0.73, 0.27), (0.27, 0.27)],
                &pal,
                stroke_w,
            );
            // Three crenelations
            for (x0, x1) in [(0.27, 0.39), (0.44, 0.56), (0.61, 0.73)] {
                draw_poly(
                    painter,
                    rect,
                    &[(x0, 0.28), (x1, 0.28), (x1, 0.16), (x0, 0.16)],
                    &pal,
                    stroke_w,
                );
            }
            painter.line_segment([pt(rect, 0.35, 0.41), pt(rect, 0.65, 0.41)], detail_stroke);
        }
        Role::Knight => {
            draw_base(painter, rect, &pal, stroke_w);
            // Neck & chest
            draw_poly(
                painter,
                rect,
                &[
                    (0.28, 0.78),
                    (0.72, 0.78),
                    (0.70, 0.46),
                    (0.57, 0.23),
                    (0.38, 0.24),
                    (0.32, 0.48),
                ],
                &pal,
                stroke_w,
            );
            // Snout & muzzle
            draw_poly(
                painter,
                rect,
                &[
                    (0.23, 0.44),
                    (0.45, 0.43),
                    (0.55, 0.24),
                    (0.40, 0.20),
                    (0.20, 0.37),
                ],
                &pal,
                stroke_w,
            );
            // Ear
            draw_poly(
                painter,
                rect,
                &[(0.43, 0.23), (0.53, 0.23), (0.47, 0.12)],
                &pal,
                stroke_w,
            );
            // Eye & mane detail
            painter.circle_filled(pt(rect, 0.37, 0.31), (s * 0.028).max(1.5), pal.detail);
            painter.line_segment([pt(rect, 0.55, 0.32), pt(rect, 0.64, 0.66)], detail_stroke);
        }
        Role::Bishop => {
            draw_base(painter, rect, &pal, stroke_w);
            // Skirt
            draw_poly(
                painter,
                rect,
                &[(0.30, 0.78), (0.70, 0.78), (0.60, 0.50), (0.40, 0.50)],
                &pal,
                stroke_w,
            );
            // Collar
            draw_poly(
                painter,
                rect,
                &[(0.34, 0.52), (0.66, 0.52), (0.63, 0.46), (0.37, 0.46)],
                &pal,
                stroke_w,
            );
            // Mitre dome
            draw_poly(
                painter,
                rect,
                &[
                    (0.36, 0.46),
                    (0.64, 0.46),
                    (0.66, 0.32),
                    (0.50, 0.17),
                    (0.34, 0.32),
                ],
                &pal,
                stroke_w,
            );
            // Top finial
            let finial = pt(rect, 0.50, 0.14);
            let finial_r = (s * 0.045).max(2.0);
            painter.circle_filled(finial, finial_r, pal.fill);
            painter.circle_stroke(finial, finial_r, outline_stroke);
            // Diagonal mitre slash
            painter.line_segment([pt(rect, 0.43, 0.29), pt(rect, 0.57, 0.39)], detail_stroke);
        }
        Role::Queen => {
            draw_base(painter, rect, &pal, stroke_w);
            // Body
            draw_poly(
                painter,
                rect,
                &[(0.28, 0.78), (0.72, 0.78), (0.66, 0.46), (0.34, 0.46)],
                &pal,
                stroke_w,
            );
            // Crown spires (5 points)
            let spire_tips = [0.20, 0.35, 0.50, 0.65, 0.80];
            let spire_y = [0.27, 0.22, 0.19, 0.22, 0.27];
            let spire_bases = [0.27, 0.39, 0.50, 0.61, 0.73];
            for i in 0..5 {
                let left_x = if i == 0 {
                    0.29
                } else {
                    (spire_bases[i - 1] + spire_bases[i]) * 0.5
                };
                let right_x = if i == 4 {
                    0.71
                } else {
                    (spire_bases[i] + spire_bases[i + 1]) * 0.5
                };
                draw_poly(
                    painter,
                    rect,
                    &[(left_x, 0.47), (right_x, 0.47), (spire_tips[i], spire_y[i])],
                    &pal,
                    stroke_w,
                );
                let tip = pt(rect, spire_tips[i], spire_y[i]);
                let orb_r = (s * 0.036).max(1.8);
                painter.circle_filled(tip, orb_r, pal.fill);
                painter.circle_stroke(tip, orb_r, outline_stroke);
            }
            painter.line_segment([pt(rect, 0.34, 0.50), pt(rect, 0.66, 0.50)], detail_stroke);
        }
        Role::King => {
            draw_base(painter, rect, &pal, stroke_w);
            // Body
            draw_poly(
                painter,
                rect,
                &[(0.28, 0.78), (0.72, 0.78), (0.67, 0.45), (0.33, 0.45)],
                &pal,
                stroke_w,
            );
            // Crown lobes
            draw_poly(
                painter,
                rect,
                &[
                    (0.32, 0.46),
                    (0.68, 0.46),
                    (0.76, 0.33),
                    (0.60, 0.26),
                    (0.40, 0.26),
                    (0.24, 0.33),
                ],
                &pal,
                stroke_w,
            );
            // Cross at top
            let cross_w = (s * 0.06).max(2.5);
            painter.line_segment(
                [pt(rect, 0.50, 0.11), pt(rect, 0.50, 0.27)],
                Stroke::new(cross_w, pal.outline),
            );
            painter.line_segment(
                [pt(rect, 0.41, 0.17), pt(rect, 0.59, 0.17)],
                Stroke::new(cross_w, pal.outline),
            );
            painter.line_segment(
                [pt(rect, 0.50, 0.12), pt(rect, 0.50, 0.26)],
                Stroke::new((cross_w * 0.55).max(1.2), pal.fill),
            );
            painter.line_segment(
                [pt(rect, 0.42, 0.17), pt(rect, 0.58, 0.17)],
                Stroke::new((cross_w * 0.55).max(1.2), pal.fill),
            );
            painter.line_segment([pt(rect, 0.35, 0.47), pt(rect, 0.65, 0.47)], detail_stroke);
        }
    }
}
