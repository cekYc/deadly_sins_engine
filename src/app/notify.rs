// ============================================================================
//  OYUN İÇİ BİLDİRİMLER
// ----------------------------------------------------------------------------
//  Oyuncuya yönelik mesajlar (yemek yedin, alet kırıldı, onarım için malzeme
//  gerekli, co-op bağlantısı koptu...) eskiden yalnızca konsola yazılıyordu ve
//  oyunda hiç görünmüyordu. Artık ekranın üst ortasında, türüne göre renkli,
//  kendiliğinden sönen kartlar olarak çizilir (menülerde de).
//  Aynı mesaj art arda gelirse yeni kart açılmaz, sayaç artar ("x3").
// ============================================================================

use ash::vk;

use super::hud::{bold_width, push_text_bold};
use super::ui_draw::{rounded_rect, soft_shadow, Rect};
use super::VoxelEngineApp;
use crate::vulkan::types::TextVertex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoticeKind {
    Info,
    Success,
    Warning,
    Danger,
}

impl NoticeKind {
    /// Şerit/vurgu rengi (doğrusal uzay; swapchain sRGB).
    fn accent(self) -> [f32; 4] {
        match self {
            NoticeKind::Info => [0.18, 0.45, 1.0, 1.0],
            NoticeKind::Success => [0.20, 0.72, 0.30, 1.0],
            NoticeKind::Warning => [1.0, 0.45, 0.10, 1.0],
            NoticeKind::Danger => [1.0, 0.14, 0.12, 1.0],
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Notice {
    pub text: String,
    pub kind: NoticeKind,
    /// Görünür kaldığı süre (sn)
    pub age: f32,
    pub ttl: f32,
    /// Art arda gelen aynı mesaj sayısı
    pub count: u32,
}

/// Aynı anda en fazla bu kadar kart görünür (eskiler düşer).
pub(crate) const MAX_NOTICES: usize = 5;
const FADE_IN: f32 = 0.18;
const FADE_OUT: f32 = 0.45;

fn notice_ttl(text: &str) -> f32 {
    (2.8 + text.chars().count() as f32 * 0.045).min(6.5)
}

/// Bildirim listesine ekler (saf mantık; testlerde de kullanılır).
pub(crate) fn push_notice(list: &mut Vec<Notice>, kind: NoticeKind, text: String) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = list.last_mut() {
        if last.text == text && last.kind == kind && last.age < last.ttl {
            // Aynı mesaj: sayaç artar, süre yenilenir (yeniden belirmeden)
            last.count += 1;
            last.ttl = notice_ttl(&text);
            last.age = last.age.min(FADE_IN);
            return;
        }
    }
    list.push(Notice { ttl: notice_ttl(&text), text, kind, age: 0.0, count: 1 });
    if list.len() > MAX_NOTICES {
        let extra = list.len() - MAX_NOTICES;
        list.drain(0..extra);
    }
}

/// Kartların yaşını ilerletir, süresi dolanları atar.
pub(crate) fn tick_notices(list: &mut Vec<Notice>, dt: f32) {
    for n in list.iter_mut() {
        n.age += dt;
    }
    list.retain(|n| n.age < n.ttl);
}

/// 0..1 görünürlük (belirme ve sönme).
fn notice_alpha(n: &Notice) -> f32 {
    let fade_in = (n.age / FADE_IN).clamp(0.0, 1.0);
    let fade_out = ((n.ttl - n.age) / FADE_OUT).clamp(0.0, 1.0);
    fade_in.min(fade_out)
}

impl VoxelEngineApp {
    /// Oyuncuya ekranda bildirim gösterir (konsola da yazar).
    pub(crate) fn notify(&mut self, kind: NoticeKind, text: impl Into<String>) {
        let text = text.into();
        println!("{text}");
        push_notice(&mut self.notices, kind, text);
    }

    /// Durum sürdükçe tekrar tekrar çağrılabilen bildirim (ör. "Envanter dolu"):
    /// aynı kart görünürken yalnızca süresi uzar, sayaç artmaz ve konsola
    /// yeniden yazılmaz.
    pub(crate) fn notify_sticky(&mut self, kind: NoticeKind, text: &str) {
        if let Some(n) = self.notices.iter_mut().find(|n| n.text == text && n.kind == kind) {
            n.ttl = n.ttl.max(n.age + 1.5);
            return;
        }
        self.notify(kind, text);
    }

    pub(crate) fn update_notices(&mut self, dt: f32) {
        tick_notices(&mut self.notices, dt);
    }

    /// Kartları ekranın üst ortasına, en yenisi üstte olacak şekilde çizer.
    pub(crate) fn push_notices(&self, verts: &mut Vec<TextVertex>, extent: vk::Extent2D) {
        if self.notices.is_empty() {
            return;
        }
        let u = super::menu_ui::menu_unit(extent);
        let size = 8.0 * u;
        let pad_x = 8.0 * u;
        let h = size + 8.0 * u;
        let gap = 4.0 * u;
        let max_w = (extent.width as f32 * 0.8).max(120.0);
        let cx = extent.width as f32 / 2.0;
        let mut y = 10.0 * u;
        for n in self.notices.iter().rev() {
            let a = notice_alpha(n);
            if a <= 0.0 {
                continue;
            }
            let label = if n.count > 1 { format!("{}  x{}", n.text, n.count) } else { n.text.clone() };
            let mut s = size;
            let tw = bold_width(&label, s);
            if tw + 2.0 * pad_x + 6.0 * u > max_w {
                s *= (max_w - 2.0 * pad_x - 6.0 * u) / tw;
            }
            let w = bold_width(&label, s) + 2.0 * pad_x + 6.0 * u;
            // belirirken yukarıdan hafifçe kayar
            let slide = (1.0 - (n.age / FADE_IN).clamp(0.0, 1.0)) * -6.0 * u;
            let r = Rect::new((cx - w / 2.0).round(), (y + slide).round(), w.round(), h.round());
            let accent = n.kind.accent();
            soft_shadow(verts, r, 6.0 * u, [0.0, 0.0, 0.0, 0.45 * a]);
            rounded_rect(verts, r, h / 2.0, [0.022, 0.025, 0.036, 0.92 * a], [0.012, 0.014, 0.022, 0.94 * a]);
            // sol tarafta renkli şerit
            let stripe = Rect::new(r.x + 4.0 * u, r.y + 4.0 * u, 3.0 * u, r.h - 8.0 * u);
            rounded_rect(verts, stripe, 1.5 * u, [accent[0], accent[1], accent[2], a], [accent[0], accent[1], accent[2], a]);
            let text_y = r.y + r.h / 2.0 - s * 0.53;
            push_text_bold(verts, &label, r.x + pad_x + 6.0 * u, text_y, s, [0.95, 0.96, 0.99, a]);
            y += h + gap;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_messages_stack_into_a_counter() {
        let mut list = Vec::new();
        push_notice(&mut list, NoticeKind::Warning, "Miden dolu".into());
        push_notice(&mut list, NoticeKind::Warning, "Miden dolu".into());
        push_notice(&mut list, NoticeKind::Warning, "Miden dolu".into());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].count, 3);
        push_notice(&mut list, NoticeKind::Success, "Ekmek yedin".into());
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn notices_expire_and_are_capped() {
        let mut list = Vec::new();
        for i in 0..(MAX_NOTICES + 3) {
            push_notice(&mut list, NoticeKind::Info, format!("mesaj {i}"));
        }
        assert_eq!(list.len(), MAX_NOTICES, "en eskiler düşer");
        assert_eq!(list.last().unwrap().text, format!("mesaj {}", MAX_NOTICES + 2));
        tick_notices(&mut list, 10.0);
        assert!(list.is_empty(), "süresi dolan kartlar silinir");
        push_notice(&mut list, NoticeKind::Info, String::new());
        assert!(list.is_empty(), "boş mesaj gösterilmez");
    }

    #[test]
    fn fade_in_and_out() {
        let mut n = Notice { text: "x".into(), kind: NoticeKind::Info, age: 0.0, ttl: 3.0, count: 1 };
        assert_eq!(notice_alpha(&n), 0.0);
        n.age = 1.0;
        assert_eq!(notice_alpha(&n), 1.0);
        n.age = 2.9;
        assert!(notice_alpha(&n) < 0.3);
    }
}
