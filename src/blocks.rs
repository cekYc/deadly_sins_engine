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
