//! Drawing helpers: text elision, gradients, images.

use super::*;

/// One line of text, cut with an ellipsis to fit `max_w`.
pub(crate) fn elide(p: &Painter, text: String, font: FontId, color: Color32, max_w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text, egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(10.0));
    p.layout_job(job)
}

pub(crate) fn vgradient(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(r.left_top(), top);
    m.colored_vertex(r.right_top(), top);
    m.colored_vertex(r.right_bottom(), bottom);
    m.colored_vertex(r.left_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

pub(crate) fn hgradient(p: &Painter, r: Rect, left: Color32, right: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(r.left_top(), left);
    m.colored_vertex(r.right_top(), right);
    m.colored_vertex(r.right_bottom(), right);
    m.colored_vertex(r.left_bottom(), left);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

/// Draw `tex` to fill `r`, cropping (like CSS object-fit: cover).
pub(crate) fn image_cover(p: &Painter, tex: &TextureHandle, r: Rect, tint: Color32) {
    let [w, h] = tex.resolution();
    let (tw, th) = (w as f32, h as f32);
    let (ra, ta) = (r.width() / r.height(), tw / th);
    let uv = if ta > ra {
        let f = ra / ta;
        Rect::from_min_max(Pos2::new((1.0 - f) / 2.0, 0.0), Pos2::new((1.0 + f) / 2.0, 1.0))
    } else {
        let f = ta / ra;
        Rect::from_min_max(Pos2::new(0.0, (1.0 - f) / 2.0), Pos2::new(1.0, (1.0 + f) / 2.0))
    };
    p.image(tex.id(), r, uv, tint);
}

/// Fit `tex` inside a box (keeps aspect), anchored left-bottom.
pub(crate) fn image_fit_left_bottom(p: &Painter, tex: &TextureHandle, max: Rect) -> Rect {
    let [w, h] = tex.resolution();
    let k = (max.width() / w as f32).min(max.height() / h as f32);
    let size = Vec2::new(w as f32 * k, h as f32 * k);
    let r = Rect::from_min_size(Pos2::new(max.left(), max.bottom() - size.y), size);
    p.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    r
}

/// Points per design unit (the layout is drawn for 1920x1080): from the
/// height, but not so large that a near-square or tall window is narrower
/// than `MIN_UNITS` design units (a phone streaming through Moonlight).
pub fn layout_scale(r: Rect, ui_scale: f32) -> f32 {
    (r.height() / 1080.0).min(r.width() / MIN_UNITS) * ui_scale
}

/// The narrowest window width the layout is drawn for, in design units.
pub const MIN_UNITS: f32 = 1000.0;

/// Window width in design units under which the top bar and hints are compact.
pub const COMPACT_UNITS: f32 = 1600.0;
