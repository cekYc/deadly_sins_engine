// ============================================================================
//  MODEL SİSTEMİ (v0.3.0 "3D Modeller") — kutu (cuboid) tabanlı modeller
// ----------------------------------------------------------------------------
//  Her model bir kutu listesidir. Her kutunun 6 yüzü, model atlasında (models.png)
//  bir UV dikdörtgenine bakar (yüz-başı UV). Yerel eksen: Z = yukarı, X = ileri
//  (varlığın baktığı yön), Y = sol. Kutunun z=0 hizası varlığın ayağıdır.
//
//  Atlas düzeni: 96×208, 6 sütun × 13 satır, 16px hücre = 78 yüz hücresi.
//    satır 0-3   (hücre 0-23)  = Echo (gövde/kafa/2 bacak)
//    satır 4-5   (hücre 24-35) = Abyssal Snare (gövde/kafa)
//    satır 6     (hücre 36-41) = Cursed Taint (küp)
//    satır 7-12  (hücre 42-77) = Oyuncu (gövde/kafa/kolL/kolR/bacakL/bacakR)
//  Yüz sırası: [+X, -X, +Y, -Y, +Z(üst), -Z(alt)].
// ============================================================================

use std::sync::LazyLock;

/// Animasyon bağlama: parçanın hangi salınıma tabi olduğu.
#[derive(Clone, Copy, PartialEq)]
pub enum BodyPart {
    Body,
    Head,
    LegL,
    LegR,
    ArmL,
    ArmR,
}

#[derive(Clone)]
pub struct Cuboid {
    pub offset: [f32; 3],     // yerel min köşe (Z-up)
    pub size: [f32; 3],       // kutu boyutu
    pub pivot: [f32; 3],      // salınım dönüş noktası (eklem); X-Z düzleminde Y ekseni etrafında döner
    pub part: BodyPart,       // hangi animasyona tabi
    pub faces: [[f32; 4]; 6], // her yüz: [u0, v0, u1, v1] (atlas 0..1) — sıra +X,-X,+Y,-Y,+Z,-Z
}

#[derive(Clone)]
pub struct ModelDef {
    pub parts: Vec<Cuboid>,
}

// --- Atlas hücre yardımcıları (6 sütun × 4 satır) ---
const ATLAS_COLS: f32 = 6.0;
const ATLAS_ROWS: f32 = 13.0;

/// idx numaralı hücrenin UV dikdörtgeni (0..1).
fn cell(idx: u32) -> [f32; 4] {
    let c = (idx % 6) as f32;
    let r = (idx / 6) as f32;
    [c / ATLAS_COLS, r / ATLAS_ROWS, (c + 1.0) / ATLAS_COLS, (r + 1.0) / ATLAS_ROWS]
}

/// start hücresinden başlayarak 6 ardışık hücreyi bir kutunun yüzlerine ata.
fn faces_seq(start: u32) -> [[f32; 4]; 6] {
    [
        cell(start), cell(start + 1), cell(start + 2),
        cell(start + 3), cell(start + 4), cell(start + 5),
    ]
}

// ============================================================================
//  THE ECHO — küçük gremlin/hayalet: gövde + kafa + 2 bacak (4 kutu, 24 yüz)
//  Bacaklar yürüyüş animasyonuna hazır (adım 3). ~1.25 blok boyunda.
// ============================================================================
fn echo_model() -> ModelDef {
    let body = Cuboid {
        offset: [-0.15, -0.22, 0.42],
        size: [0.30, 0.44, 0.46],
        pivot: [0.0, 0.0, 0.45],
        part: BodyPart::Body,
        faces: faces_seq(0), // hücre 0..5
    };
    let head = Cuboid {
        offset: [-0.20, -0.20, 0.88],
        size: [0.40, 0.40, 0.38],
        pivot: [0.0, 0.0, 0.88],
        part: BodyPart::Head,
        faces: faces_seq(6), // hücre 6..11
    };
    // Bacaklar kalçadan (üst, z=0.44) salınır
    let leg_l = Cuboid {
        offset: [-0.09, 0.04, 0.0],
        size: [0.16, 0.16, 0.44],
        pivot: [-0.01, 0.12, 0.44],
        part: BodyPart::LegL,
        faces: faces_seq(12), // hücre 12..17
    };
    let leg_r = Cuboid {
        offset: [-0.09, -0.20, 0.0],
        size: [0.16, 0.16, 0.44],
        pivot: [-0.01, -0.12, 0.44],
        part: BodyPart::LegR,
        faces: faces_seq(18), // hücre 18..23
    };
    ModelDef { parts: vec![body, head, leg_l, leg_r] }
}

pub static ECHO_MODEL: LazyLock<ModelDef> = LazyLock::new(echo_model);

// ============================================================================
//  ABYSSAL SNARE — su tabanında yatan alçak avcı: gövde + kafa/çene (2 kutu).
//  Hareketsiz; salınımı yok (idle). ~0.45 boyunda, yatay uzun.
// ============================================================================
fn snare_model() -> ModelDef {
    let body = Cuboid {
        offset: [-0.28, -0.22, 0.0],
        size: [0.5, 0.44, 0.26],
        pivot: [0.0, 0.0, 0.0],
        part: BodyPart::Body,
        faces: faces_seq(24), // hücre 24..29 (satır 4)
    };
    let head = Cuboid {
        offset: [0.22, -0.16, 0.04],
        size: [0.26, 0.32, 0.22],
        pivot: [0.22, 0.0, 0.04],
        part: BodyPart::Head,
        faces: faces_seq(30), // hücre 30..35 (satır 5)
    };
    ModelDef { parts: vec![body, head] }
}

pub static SNARE_MODEL: LazyLock<ModelDef> = LazyLock::new(snare_model);

// ============================================================================
//  CURSED TAINT — havada süzülen lanetli küp (1 kutu). Yavaşça döner (yaw=anim).
// ============================================================================
fn taint_model() -> ModelDef {
    let core = Cuboid {
        offset: [-0.16, -0.16, 0.45],
        size: [0.32, 0.32, 0.32],
        pivot: [0.0, 0.0, 0.61],
        part: BodyPart::Body,
        faces: faces_seq(36), // hücre 36..41 (satır 6)
    };
    ModelDef { parts: vec![core] }
}

pub static TAINT_MODEL: LazyLock<ModelDef> = LazyLock::new(taint_model);

// ============================================================================
//  OYUNCU — insansı: gövde + kafa + 2 kol + 2 bacak (6 kutu). ~1.8 boyunda,
//  göz hizası ~1.6 (kafanın içinde). Kollar omuzdan, bacaklar kalçadan salınır.
// ============================================================================
pub const PLAYER_EYE_HEIGHT: f32 = 1.6;

fn player_model() -> ModelDef {
    let leg_l = Cuboid {
        offset: [-0.12, 0.0, 0.0],
        size: [0.24, 0.22, 0.75],
        pivot: [0.0, 0.11, 0.75],
        part: BodyPart::LegL,
        faces: faces_seq(66),
    };
    let leg_r = Cuboid {
        offset: [-0.12, -0.22, 0.0],
        size: [0.24, 0.22, 0.75],
        pivot: [0.0, -0.11, 0.75],
        part: BodyPart::LegR,
        faces: faces_seq(72),
    };
    let body = Cuboid {
        offset: [-0.13, -0.25, 0.75],
        size: [0.26, 0.50, 0.65],
        pivot: [0.0, 0.0, 0.75],
        part: BodyPart::Body,
        faces: faces_seq(42),
    };
    let head = Cuboid {
        offset: [-0.22, -0.22, 1.40],
        size: [0.44, 0.44, 0.44],
        pivot: [0.0, 0.0, 1.40],
        part: BodyPart::Head,
        faces: faces_seq(48),
    };
    let arm_l = Cuboid {
        offset: [-0.11, 0.25, 0.72],
        size: [0.22, 0.22, 0.68],
        pivot: [0.0, 0.34, 1.40],
        part: BodyPart::ArmL,
        faces: faces_seq(54),
    };
    let arm_r = Cuboid {
        offset: [-0.11, -0.47, 0.72],
        size: [0.22, 0.22, 0.68],
        pivot: [0.0, -0.34, 1.40],
        part: BodyPart::ArmR,
        faces: faces_seq(60),
    };
    ModelDef { parts: vec![leg_l, leg_r, body, head, arm_l, arm_r] }
}

pub static PLAYER_MODEL: LazyLock<ModelDef> = LazyLock::new(player_model);
