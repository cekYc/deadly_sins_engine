// ============================================================================
//  MERKEZİ BLOK TANIM TABLOSU
// ----------------------------------------------------------------------------
//  Yeni bir blok/doku eklemek için ARTIK TEK YER: aşağıdaki BLOCKS tablosuna
//  bir satır ekle. İsim, her yüzün doku no'su, render tipi (küp / bitki),
//  sertlik ve şeffaflık hepsi burada toplanır.
//
//  faces dizisi yüz sırası: [üst(+Z), alt(-Z), +Y, -Y, +X, -X]
//  Doku no'su = block.png atlasındaki hücre (16x16 ızgara: no = satır*16 + sütun)
// ============================================================================

use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq)]
pub enum RenderType {
    Air,
    Cube,
    /// X şeklinde çapraz billboard (bitki). height = blok yüksekliği oranı,
    /// inset = her yatay kenardan içeri daralma.
    Cross { height: f32, inset: f32 },
}

#[derive(Clone, Copy)]
pub struct BlockDef {
    pub name: &'static str,
    pub faces: [u16; 6], // [üst, alt, +Y, -Y, +X, -X] doku no
    pub render: RenderType,
    pub hardness: f32,
    /// Yüz elemesi için şeffaf mı? (komşu yüzleri gösterir / kendi içinden bakılır)
    /// Not: su ve hava is_transparent_to içinde ayrıca özel ele alınır.
    pub transparent: bool,
}

impl BlockDef {
    pub const AIR: BlockDef = BlockDef {
        name: "Hava",
        faces: [0; 6],
        render: RenderType::Air,
        hardness: 1.0,
        transparent: true,
    };
}

// --- Tablo kurma yardımcıları ---------------------------------------------

const fn cube(name: &'static str, faces: [u16; 6], hardness: f32, transparent: bool) -> BlockDef {
    BlockDef { name, faces, render: RenderType::Cube, hardness, transparent }
}
// Her yüzü aynı doku
const fn uniform(name: &'static str, t: u16, hardness: f32, transparent: bool) -> BlockDef {
    cube(name, [t, t, t, t, t, t], hardness, transparent)
}
// Üst/alt aynı, yanlar farklı (kütük, balya...)
const fn column(name: &'static str, top_bottom: u16, side: u16, hardness: f32, transparent: bool) -> BlockDef {
    cube(name, [top_bottom, top_bottom, side, side, side, side], hardness, transparent)
}
// Üst, alt ve yan ayrı (çimen...)
const fn tbs(name: &'static str, top: u16, bottom: u16, side: u16, hardness: f32, transparent: bool) -> BlockDef {
    cube(name, [top, bottom, side, side, side, side], hardness, transparent)
}
// Çapraz bitki billboard
const fn cross(name: &'static str, tex: u16, hardness: f32, height: f32, inset: f32) -> BlockDef {
    BlockDef { name, faces: [tex, tex, tex, tex, tex, tex], render: RenderType::Cross { height, inset }, hardness, transparent: true }
}

// ============================================================================
//  BLOK TABLOSU — tek gerçek kaynak
// ============================================================================
pub static BLOCKS: LazyLock<[BlockDef; 256]> = LazyLock::new(|| {
    let mut b = [BlockDef::AIR; 256];

    // --- Doğal yüzey / taş ---
    b[1]  = tbs("Çimen", 0, 2, 3, 0.5, false);
    b[2]  = uniform("Taş", 1, 1.5, false);
    b[3]  = uniform("Toprak", 2, 0.5, false);
    b[4]  = column("Meşe Kütüğü", 5, 4, 1.0, false);
    b[5]  = uniform("Kum", 6, 0.5, false);
    b[6]  = uniform("Su", 7, 1.0, true);
    b[7]  = uniform("Meşe Yaprağı", 8, 0.8, true);
    b[8]  = uniform("Cam", 9, 0.3, true);
    b[9]  = uniform("Işık Taşı", 10, 0.6, false);
    b[10] = uniform("Çakıl", 11, 0.8, false);
    b[11] = uniform("Kil", 12, 0.5, false);
    b[12] = uniform("Çamur", 13, 0.5, false);
    b[13] = uniform("Kireçtaşı", 14, 0.8, false);
    b[14] = uniform("Kar", 15, 0.5, false);
    b[15] = uniform("Buz", 16, 0.3, true);

    // --- Cevherler ---
    b[16] = uniform("Kömür Cevheri", 17, 2.0, false);
    b[17] = uniform("Bakır Cevheri", 18, 2.0, false);
    b[18] = uniform("Demir Cevheri", 19, 2.0, false);
    b[19] = uniform("Obsidyen", 20, 1.5, false);

    // --- İşlenmiş taş / kalaslar ---
    b[20] = uniform("Kerpiç Tuğla", 21, 1.5, false);
    b[21] = uniform("Kırık Taş", 22, 1.5, false);
    b[22] = uniform("Yontulmuş Taş", 23, 1.5, false);
    b[23] = uniform("Meşe Kalas", 24, 1.0, false);
    b[24] = uniform("Çam Kalas", 25, 1.0, false);
    b[25] = uniform("Huş Kalas", 26, 1.0, false);

    // --- Bitkiler (çapraz billboard) ---
    b[26] = cross("Uzun Çimen", 27, 0.0, 1.0, 0.0);
    b[27] = cross("Eğrelti Otu", 28, 0.0, 1.0, 0.0);
    b[28] = cross("Çalı", 30, 0.0, 0.8, 0.18);
    b[29] = cross("Meyveli Çalı", 32, 0.0, 0.8, 0.18);
    b[30] = cross("Kırmızı Mantar", 34, 0.0, 0.55, 0.28);
    b[31] = cross("Kahverengi Mantar", 37, 0.0, 0.55, 0.28);
    b[32] = cross("Sazlık", 39, 0.0, 1.0, 0.22);

    // --- Diğer kütükler / balya ---
    b[33] = column("Çam Kütüğü", 42, 41, 1.0, false);
    b[34] = column("Huş Kütüğü", 44, 43, 1.0, false);
    b[35] = column("Saman Balyası", 45, 46, 1.0, false);

    // --- Yapılar (ön yüzü +Y = faces[2]) ---
    b[36] = cube("Kamp Ateşi",    [47, 49, 48, 48, 48, 48], 1.2, true);
    b[37] = cube("Kil Fırın",     [52, 52, 50, 51, 51, 51], 1.2, false);
    b[38] = cube("Kurutma Askısı",[55, 55, 53, 54, 54, 54], 1.2, true);
    b[39] = cube("Sandık",        [58, 58, 56, 57, 57, 57], 1.2, false);

    // --- Yapraklar / meyve ---
    b[40] = uniform("Huş Yaprağı", 59, 0.8, true);
    b[41] = uniform("Çam Yaprağı", 60, 0.8, true);
    b[42] = uniform("Elma", 61, 0.0, true);

    // --- Item / craft aşamaları (özel düz geometri worker_add_face'te) ---
    b[43] = uniform("Çakmak Taşı", 69, 1.0, false);
    b[44] = uniform("Çakıl Taşı", 70, 0.0, true);
    b[45] = uniform("Çubuk", 71, 1.0, false);
    b[46] = uniform("Bitki Halatı", 72, 1.0, false);
    b[47] = uniform("Çakmak Taşı Kılıcı", 73, 1.0, true);
    b[48] = uniform("Yerleştirilmiş Çakmak", 69, 0.2, true);
    b[49] = uniform("Keskin Çakmak Taşı", 84, 0.2, true);
    b[50] = uniform("Yarım Kılıç", 71, 0.2, true);
    b[51] = uniform("Çift Bıçaklı Taban", 71, 0.2, true);
    b[52] = uniform("Saplı Kılıç", 71, 0.2, true);

    // --- Dünya tabanı: kırılması imkansız katman kayası ---
    b[53] = uniform("Lonsdaleit", 83, 999999.0, false);

    // --- Varlık (v0.2.0): Cursed Taint'in kirlettiği karanlık blok ---
    b[54] = uniform("Lanetli Toprak", 20, 1.0, false);

    // --- Su seviyeleri (akış) ---
    let mut wl = 100;
    while wl <= 106 {
        b[wl] = uniform("Su", 7, 1.0, true);
        wl += 1;
    }

    // --- Kalas türevleri / aletler / basamaklar ---
    b[110] = uniform("Meşe Kalas", 24, 1.0, false);
    b[111] = uniform("Çam Kalas", 25, 1.0, false);
    b[112] = uniform("Huş Kalas", 26, 1.0, false);
    b[113] = uniform("ÇBalta", 74, 0.2, true);
    b[114] = uniform("ÇKazma", 75, 0.2, true);
    // Basamaklar (yarım blok) — düz geometri worker_add_face'te ele alınır
    b[115] = uniform("MeşeYBasamak", 24, 1.0, true);
    b[116] = uniform("ÇamYBasamak", 25, 1.0, true);
    b[117] = uniform("HuşYBasamak", 26, 1.0, true);
    b[118] = uniform("MeşeDKalas", 24, 1.0, true);
    b[119] = uniform("ÇamDKalas", 25, 1.0, true);
    b[120] = uniform("HuşDKalas", 26, 1.0, true);

    b
});

/// Blok tanımına eriş (id > 255 için Hava döner).
#[inline]
pub fn def(id: u32) -> &'static BlockDef {
    let i = id as usize;
    if i < 256 { &BLOCKS[i] } else { &BlockDef::AIR }
}

/// Işık (güneş/meşale/ısı) bu bloktan geçebilir mi?
/// Render'ın şeffaf saydığı her blok ışığı da geçirir; iki tanım tek kaynaktan
/// (BLOCKS tablosu) okunur. Aksi halde çakıl taşı/yarım basamak gibi bloklar
/// ışığı sıfırlayıp zemin üzerinde chunk boyu gölge şeritleri bırakıyordu.
#[inline]
pub fn light_transparent(id: u32) -> bool {
    def(id).transparent
}

// ============================================================================
//  BLOK YÖNÜ (bit 28-31'de saklanır; 0 = varsayılan yön)
// ============================================================================

/// Bloğun yönlenme davranışı — yön değeri (0-15) bu türe göre yorumlanır.
#[derive(Clone, Copy, PartialEq)]
pub enum OrientKind {
    /// Yönsüz: yön bitleri yok sayılır.
    None,
    /// Eksenli (kütük/balya): 0 = dikey (Z), 1 = X ekseni, 2 = Y ekseni.
    Axis,
    /// Yüzü dönük (fırın/askı/sandık): ön yüzün baktığı yön
    /// 0 = +Y, 1 = -Y, 2 = +X, 3 = -X.
    Facing,
    /// Yatay yarım basamak: 0 = alt yarım, 1 = üst yarım.
    SlabZ,
    /// Dikey yarım kalas (hücrenin hangi yarısı dolu):
    /// 0 = -Y, 1 = +Y, 2 = -X, 3 = +X yarısı.
    SlabSide,
}

pub fn orient_kind(id: u32) -> OrientKind {
    match id {
        4 | 33 | 34 | 35 => OrientKind::Axis,      // kütükler + saman balyası
        37 | 38 | 39 => OrientKind::Facing,        // fırın, kurutma askısı, sandık
        115..=117 => OrientKind::SlabZ,            // yarım basamaklar
        118..=120 => OrientKind::SlabSide,         // dikey kalaslar
        _ => OrientKind::None,
    }
}

/// Yön dikkate alınarak bir yüzün doku no'su.
/// face_id sırası worker_add_face ile aynı: 0 üst, 1 alt, 2 +Y, 3 -Y, 4 +X, 5 -X.
pub fn face_tex(id: u32, orient: u32, face_id: u8) -> u16 {
    let d = def(id);
    match orient_kind(id) {
        OrientKind::Axis => {
            let ring = d.faces[0]; // halka (kesit) dokusu
            let bark = d.faces[2]; // kabuk (yan) dokusu
            match orient {
                1 => if face_id == 4 || face_id == 5 { ring } else { bark }, // X ekseni
                2 => if face_id == 2 || face_id == 3 { ring } else { bark }, // Y ekseni
                _ => d.faces[face_id as usize],                              // dikey
            }
        }
        OrientKind::Facing => {
            if face_id < 2 { return d.faces[face_id as usize]; } // üst/alt değişmez
            let front: u8 = match orient { 1 => 3, 2 => 4, 3 => 5, _ => 2 };
            let back: u8 = match front { 2 => 3, 3 => 2, 4 => 5, _ => 4 };
            if face_id == front { d.faces[2] }      // ön doku
            else if face_id == back { d.faces[3] }  // arka doku
            else { d.faces[4] }                     // yan doku
        }
        _ => d.faces[face_id as usize],
    }
}

// ============================================================================
//  ESKİ API (artık tablodan okur) + ALET MANTIĞI
// ============================================================================

pub fn get_block_hardness(block_type: u32) -> f32 {
    def(block_type).hardness
}

pub fn can_harvest_block(tool_id: u32, block_type: u32) -> bool {
    match block_type {
        2 | 13 | 16 | 17 | 18 | 19 => {
            if tool_id == 114 {
                if block_type == 18 || block_type == 19 {
                    false
                } else {
                    true
                }
            } else {
                false
            }
        }
        _ => true,
    }
}

pub fn get_tool_speed_multiplier(tool_id: u32, block_type: u32) -> f32 {
    let base = match tool_id {
        113 => { // Balta
            match block_type {
                4 | 33 | 34 => 3.0, // Kütükler
                110..=112 | 115..=120 | 23..=25 => 3.0, // Kalaslar ve türevleri
                _ => 1.0,
            }
        }
        114 => { // Kazma
            match block_type {
                2 | 13 | 16 | 17 | 19 | 20 | 21 | 22 => 3.0, // Taş ve madenler
                _ => 1.0,
            }
        }
        47 => { // Kılıç
            match block_type {
                7 | 40 | 41 => 5.0, // Yapraklar
                26..=32 => 2.0, // Çalı vb.
                1 | 3 | 5 => 1.5,
                _ => 1.2,
            }
        }
        _ => 1.0, // Çıplak el
    };

    // Eğer taş, kireçtaşı veya madense ve kazma değilse (veya çıplak else) 10 kat daha yavaş kır!
    if matches!(block_type, 2 | 13 | 16 | 17 | 18 | 19) && tool_id != 114 {
        return 0.1;
    }

    base
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kütük X eksenine yatınca halka (kesit) dokusu ±X yüzlerine geçmeli.
    #[test]
    fn face_tex_log_axis() {
        let d = def(4);
        let ring = d.faces[0];
        let bark = d.faces[2];
        // dikey (varsayılan): üst/alt halka, yanlar kabuk
        assert_eq!(face_tex(4, 0, 0), ring);
        assert_eq!(face_tex(4, 0, 4), bark);
        // X ekseni: ±X halka, üst kabuk
        assert_eq!(face_tex(4, 1, 4), ring);
        assert_eq!(face_tex(4, 1, 5), ring);
        assert_eq!(face_tex(4, 1, 0), bark);
        // Y ekseni: ±Y halka
        assert_eq!(face_tex(4, 2, 2), ring);
        assert_eq!(face_tex(4, 2, 0), bark);
    }

    /// Sandığın ön dokusu, yönün gösterdiği yüze gitmeli; üst/alt değişmemeli.
    #[test]
    fn face_tex_chest_facing() {
        let d = def(39);
        let front = d.faces[2];
        let back = d.faces[3];
        let side = d.faces[4];
        // varsayılan: +Y'ye dönük
        assert_eq!(face_tex(39, 0, 2), front);
        assert_eq!(face_tex(39, 0, 3), back);
        // +X'e dönük
        assert_eq!(face_tex(39, 2, 4), front);
        assert_eq!(face_tex(39, 2, 5), back);
        assert_eq!(face_tex(39, 2, 2), side);
        assert_eq!(face_tex(39, 2, 0), d.faces[0]);
    }

    /// Işık geçirgenliği render şeffaflığıyla aynı kaynaktan gelmeli:
    /// çakıl taşı ve basamaklar ışığı KESMEMELİ (gölge şeridi hatası).
    #[test]
    fn light_transparency_matches_render() {
        assert!(light_transparent(0));   // hava
        assert!(light_transparent(44));  // çakıl taşı
        assert!(light_transparent(115)); // yarım basamak
        assert!(light_transparent(118)); // dikey kalas
        assert!(!light_transparent(2));  // taş opak
        assert!(!light_transparent(4));  // kütük opak
    }
}
