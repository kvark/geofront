//! Painting helpers for the MAGI overlay: cut-corner frames, condensed
//! banner text and hazard stripes. Everything here is plain egui shapes.

use egui::{epaint, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};

pub const AMBER: Color32 = Color32::from_rgb(255, 146, 28);
pub const AMBER_DIM: Color32 = Color32::from_rgb(150, 74, 12);
pub const ORANGE: Color32 = Color32::from_rgb(255, 92, 20);
pub const RED: Color32 = Color32::from_rgb(255, 44, 30);
pub const GREEN: Color32 = Color32::from_rgb(70, 230, 120);
pub const CYAN: Color32 = Color32::from_rgb(90, 220, 255);
pub const INK: Color32 = Color32::from_rgba_premultiplied(4, 3, 2, 215);

/// Octagon (rectangle with the corners cut off by `c`), clockwise.
pub fn octagon(r: Rect, c: f32) -> Vec<Pos2> {
    let c = c.min(r.width() * 0.5).min(r.height() * 0.5);
    vec![
        Pos2::new(r.min.x + c, r.min.y),
        Pos2::new(r.max.x - c, r.min.y),
        Pos2::new(r.max.x, r.min.y + c),
        Pos2::new(r.max.x, r.max.y - c),
        Pos2::new(r.max.x - c, r.max.y),
        Pos2::new(r.min.x + c, r.max.y),
        Pos2::new(r.min.x, r.max.y - c),
        Pos2::new(r.min.x, r.min.y + c),
    ]
}

/// Hexagonal tag: a box whose left and right ends come to a point.
pub fn hex_tag(r: Rect) -> Vec<Pos2> {
    let p = r.height() * 0.5;
    vec![
        Pos2::new(r.min.x + p, r.min.y),
        Pos2::new(r.max.x - p, r.min.y),
        Pos2::new(r.max.x, r.center().y),
        Pos2::new(r.max.x - p, r.max.y),
        Pos2::new(r.min.x + p, r.max.y),
        Pos2::new(r.min.x, r.center().y),
    ]
}

pub fn frame(p: &Painter, pts: Vec<Pos2>, fill: Color32, stroke: Stroke) {
    p.add(Shape::convex_polygon(pts, fill, stroke));
}

/// Text squeezed horizontally by `sx` (the NERV displays use tall condensed
/// type) and thickened by drawing a few offset copies. Returns its rect.
pub fn condensed(
    p: &Painter,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    size: f32,
    sx: f32,
    weight: u8,
    color: Color32,
) -> Rect {
    let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
    let gs = galley.size();
    let extra = weight as f32 * size * 0.018;
    let rect = anchor.anchor_size(pos, Vec2::new(gs.x * sx + extra, gs.y));
    let ctx = p.ctx();
    let tex = ctx.fonts(|f| f.font_image_size());
    let opts = ctx.tessellation_options(|o| *o);
    let mut tess = epaint::Tessellator::new(ctx.pixels_per_point(), opts, tex, Vec::new());
    let mut mesh = epaint::Mesh::default();
    tess.tessellate_text(&epaint::TextShape::new(rect.min, galley, color), &mut mesh);
    let base = mesh.clone();
    mesh.clear();
    for i in 0..=weight {
        let dx = i as f32 * size * 0.018;
        let mut m = base.clone();
        for v in &mut m.vertices {
            v.pos.x = rect.min.x + dx + (v.pos.x - rect.min.x) * sx;
        }
        mesh.append(m);
    }
    p.add(Shape::mesh(mesh));
    rect
}

/// Diagonal amber/black hazard stripes filling `r`.
pub fn hazard(p: &Painter, r: Rect, color: Color32) {
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    let w = r.height();
    let mut x = r.min.x - w;
    while x < r.max.x + w {
        p.add(Shape::convex_polygon(
            vec![
                Pos2::new(x, r.max.y),
                Pos2::new(x + w, r.min.y),
                Pos2::new(x + 1.8 * w, r.min.y),
                Pos2::new(x + 0.8 * w, r.max.y),
            ],
            color,
            Stroke::NONE,
        ));
        x += 1.6 * w;
    }
}

pub fn st(width: f32, color: Color32) -> Stroke {
    Stroke::new(width, color)
}

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}
