// ============================================================================
//  ARAYÜZ ÇİZİM YARDIMCILARI (yazı hattı üzerinden, CPU'da üretilen köşeler)
// ----------------------------------------------------------------------------
//  Yuvarlatılmış paneller, yumuşak gölgeler, düz ve izometrik eşya ikonları.
//  Tüm çizimler tek bir yazı/arayüz çizim çağrısında, köşe sırasıyla üst üste
//  biner (panel → yuva → ikon → sayı → ipucu).
// ============================================================================

use crate::blocks::{def, RenderType};
use crate::vulkan::types::TextVertex;

/// Blok atlası: 16 x 16 hücre.
const ATLAS_CELLS: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(self.x + d, self.y + d, (self.w - 2.0 * d).max(0.0), (self.h - 2.0 * d).max(0.0))
    }
}

fn quad(verts: &mut Vec<TextVertex>, corners: [[f32; 2]; 4], uvs: [[f32; 2]; 4], colors: [[f32; 4]; 4], params: [f32; 4]) {
    // köşe sırası: sol-üst, sağ-üst, sol-alt, sağ-alt
    let v = |i: usize| TextVertex {
        pos_uv: [corners[i][0], corners[i][1], uvs[i][0], uvs[i][1]],
        color: colors[i],
        params,
    };
    verts.extend_from_slice(&[v(0), v(1), v(2), v(2), v(1), v(3)]);
}

/// Dikey gradyanlı, yuvarlatılmış dolu dikdörtgen.
pub(crate) fn rounded_rect(verts: &mut Vec<TextVertex>, r: Rect, radius: f32, top: [f32; 4], bottom: [f32; 4]) {
    let hw = r.w / 2.0;
    let hh = r.h / 2.0;
    quad(
        verts,
        [[r.x, r.y], [r.right(), r.y], [r.x, r.bottom()], [r.right(), r.bottom()]],
        [[-hw, -hh], [hw, -hh], [-hw, hh], [hw, hh]],
        [top, top, bottom, bottom],
        [3.0, hw, hh, radius.max(0.0).min(999.0)],
    );
}

/// Yuvarlatılmış kenar çizgisi (yalnızca halka).
pub(crate) fn rounded_outline(verts: &mut Vec<TextVertex>, r: Rect, radius: f32, thickness: f32, color: [f32; 4]) {
    let hw = r.w / 2.0;
    let hh = r.h / 2.0;
    let t = thickness.round().max(1.0);
    quad(
        verts,
        [[r.x, r.y], [r.right(), r.y], [r.x, r.bottom()], [r.right(), r.bottom()]],
        [[-hw, -hh], [hw, -hh], [-hw, hh], [hw, hh]],
        [color; 4],
        [3.0, hw, hh, radius.max(0.0).min(999.0) + 1000.0 * t],
    );
}

/// Yumuşak gölge (panelin arkasına).
pub(crate) fn soft_shadow(verts: &mut Vec<TextVertex>, r: Rect, softness: f32, color: [f32; 4]) {
    let s = softness.max(1.0);
    let hw = r.w / 2.0;
    let hh = r.h / 2.0;
    let o = Rect::new(r.x - s, r.y - s, r.w + 2.0 * s, r.h + 2.0 * s);
    quad(
        verts,
        [[o.x, o.y], [o.right(), o.y], [o.x, o.bottom()], [o.right(), o.bottom()]],
        [[-hw - s, -hh - s], [hw + s, -hh - s], [-hw - s, hh + s], [hw + s, hh + s]],
        [color; 4],
        [4.0, hw, hh, s],
    );
}

/// Atlas hücresinin uv başlangıcı.
fn cell_uv(tex: u16) -> (f32, f32) {
    let t = tex as f32;
    ((t % ATLAS_CELLS) / ATLAS_CELLS, (t / ATLAS_CELLS).floor() / ATLAS_CELLS)
}

/// Atlas hücresini düz kare ikon olarak çizer.
pub(crate) fn flat_icon(verts: &mut Vec<TextVertex>, tex: u16, r: Rect, tint: [f32; 4]) {
    let (u0, v0) = cell_uv(tex);
    let s = 1.0 / ATLAS_CELLS;
    quad(
        verts,
        [[r.x, r.y], [r.right(), r.y], [r.x, r.bottom()], [r.right(), r.bottom()]],
        [[u0, v0], [u0 + s, v0], [u0, v0 + s], [u0 + s, v0 + s]],
        [tint; 4],
        [1.0, u0, v0, s],
    );
}

/// İzometrik küp ikon: üst + sağ (ön) + sol (yan) yüz, yüz başına gölgeleme.
pub(crate) fn cube_icon(verts: &mut Vec<TextVertex>, top: u16, front: u16, side: u16, r: Rect, alpha: f32) {
    let (cx, cy) = r.center();
    let w = r.w.min(r.h) * 0.46; // yarı genişlik
    let y0 = cy - w; // üst köşe
    let pt = |x: f32, y: f32| [x, y];
    let top_v = pt(cx, y0);
    let ur = pt(cx + w, y0 + w * 0.5);
    let lr = pt(cx + w, y0 + w * 1.5);
    let bot = pt(cx, y0 + w * 2.0);
    let ll = pt(cx - w, y0 + w * 1.5);
    let ul = pt(cx - w, y0 + w * 0.5);
    let ctr = pt(cx, y0 + w);
    let s = 1.0 / ATLAS_CELLS;
    let face = |verts: &mut Vec<TextVertex>, tex: u16, corners: [[f32; 2]; 4], shade: f32| {
        let (u0, v0) = cell_uv(tex);
        let c = [shade, shade, shade, alpha];
        quad(
            verts,
            corners,
            [[u0, v0], [u0 + s, v0], [u0, v0 + s], [u0 + s, v0 + s]],
            [c; 4],
            [1.0, u0, v0, s],
        );
    };
    // sol-üst, sağ-üst, sol-alt, sağ-alt sırasıyla
    face(verts, top, [top_v, ur, ul, ctr], 1.0);
    face(verts, side, [ul, ctr, ll, bot], 0.64);
    face(verts, front, [ctr, ur, bot, lr], 0.82);
}

/// Bir eşyanın arayüz ikonu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UiIcon {
    Flat(u16),
    Cube { top: u16, front: u16, side: u16 },
}

/// Envanterde düz ikonla gösterilen eşyalar (aletler, yiyecekler, bitkiler...).
fn is_flat_icon(id: u32) -> bool {
    matches!(def(id).render, RenderType::Cross { .. })
        || crate::blocks::is_pure_item(id)
        || matches!(id, 42..=52 | 66..=71 | 113..=120 | 145 | 146)
}

pub(crate) fn ui_icon(id: u32) -> UiIcon {
    let d = def(id);
    match id {
        // Yarım basamak / dikey kalas: özel ikon hücreleri
        115..=120 => return UiIcon::Flat(76 + (id - 115) as u16),
        // Ekinler: olgun evre
        91..=93 => return UiIcon::Flat(crate::blocks::cross_tex(id, 3)),
        _ => {}
    }
    if is_flat_icon(id) {
        UiIcon::Flat(d.faces[0])
    } else {
        UiIcon::Cube { top: d.faces[0], front: d.faces[2], side: d.faces[4] }
    }
}

/// Eşya ikonunu (düz ya da küp) verilen kareye çizer.
pub(crate) fn item_icon(verts: &mut Vec<TextVertex>, id: u32, r: Rect, alpha: f32) {
    if id == 0 {
        return;
    }
    match ui_icon(id) {
        UiIcon::Flat(tex) => flat_icon(verts, tex, r, [1.0, 1.0, 1.0, alpha]),
        UiIcon::Cube { top, front, side } => cube_icon(verts, top, front, side, r, alpha),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_pick_flat_for_items_and_cubes_for_blocks() {
        assert_eq!(ui_icon(72), UiIcon::Flat(96)); // bakır kılıç
        assert_eq!(ui_icon(26), UiIcon::Flat(27)); // uzun çimen (bitki)
        assert_eq!(ui_icon(115), UiIcon::Flat(76)); // yarım basamak ikonu
        assert_eq!(ui_icon(91), UiIcon::Flat(127)); // olgun buğday
        assert_eq!(ui_icon(1), UiIcon::Cube { top: 0, front: 3, side: 3 }); // çimen
        assert_eq!(ui_icon(37), UiIcon::Cube { top: 52, front: 50, side: 51 }); // fırın
        assert!(matches!(ui_icon(crate::blocks::MECHANICAL_SAW_ID), UiIcon::Cube { .. }));
    }

    #[test]
    fn rect_contains_is_half_open() {
        let r = Rect::new(10.0, 10.0, 20.0, 20.0);
        assert!(r.contains(10.0, 10.0));
        assert!(r.contains(29.9, 29.9));
        assert!(!r.contains(30.0, 15.0));
    }

    #[test]
    fn quads_emit_six_vertices_with_mode() {
        let mut v = Vec::new();
        rounded_rect(&mut v, Rect::new(0.0, 0.0, 10.0, 10.0), 2.0, [1.0; 4], [0.5; 4]);
        flat_icon(&mut v, 17, Rect::new(0.0, 0.0, 32.0, 32.0), [1.0; 4]);
        cube_icon(&mut v, 0, 3, 3, Rect::new(0.0, 0.0, 32.0, 32.0), 1.0);
        assert_eq!(v.len(), 6 + 6 + 18);
        assert_eq!(v[0].params[0], 3.0);
        assert_eq!(v[6].params[0], 1.0);
        // hücre 17 → (1, 1)
        assert!((v[6].params[1] - 1.0 / 16.0).abs() < 1e-6);
        assert!((v[6].params[2] - 1.0 / 16.0).abs() < 1e-6);
    }
}
