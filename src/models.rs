// ============================================================================
//  MODEL SİSTEMİ (v0.3.0 "3D Modeller") — kutu (cuboid) tabanlı modeller
// ----------------------------------------------------------------------------
//  Her model bir kutu listesidir. Her kutunun 6 yüzü, model atlasında (models.png)
//  bir UV dikdörtgenine bakar (yüz-başı UV). Yerel eksen: Z = yukarı, X = ileri
//  (varlığın baktığı yön), Y = sol. Kutunun z=0 hizası varlığın ayağıdır.
//
//  Atlas düzeni: 96×400, 6 sütun × 25 satır, 16px hücre = 150 yüz hücresi.
//    satır 0-3   (hücre 0-23)   = Echo (gövde/kafa/2 bacak)
//    satır 4-5   (hücre 24-35)  = Abyssal Snare (gövde/kafa)
//    satır 6     (hücre 36-41)  = Cursed Taint (küp)
//    satır 7-12  (hücre 42-77)  = Oyuncu (gövde/kafa/kolL/kolR/bacakL/bacakR)
//    --- v0.2.3 hayvanları (her biri 3 satır: gövde / kafa / bacak) ---
//    satır 13-15 (hücre 78-95)  = Tavuk  (gövde 78-83, kafa 84-89, bacak 90-95)
//    satır 16-18 (hücre 96-113) = Domuz  (gövde 96-101, kafa 102-107, bacak 108-113)
//    satır 19-21 (hücre 114-131)= İnek   (gövde 114-119, kafa 120-125, bacak 126-131)
//    satır 22-24 (hücre 132-149)= Koyun  (gövde 132-137, kafa 138-143, bacak 144-149)
//    (Hayvanların tüm bacakları AYNI 6 hücreyi paylaşır — az çizim işi.)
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

// --- Atlas hücre yardımcıları ---
const ATLAS_COLS: f32 = 6.0;
const ATLAS_ROWS: f32 = 25.0;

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

// ============================================================================
//  ÇİFTLİK HAYVANLARI (v0.2.3) — dört ayaklılar: gövde + kafa + 4 bacak.
//  Bacak fazları çapraz yürüyüş (diagonal gait) verir: ön-sol & arka-sağ aynı,
//  ön-sağ & arka-sol aynı fazda salınır (ArmR/LegL = +faz, ArmL/LegR = -faz).
//  Tüm bacaklar aynı doku hücrelerini paylaşır.
// ============================================================================

/// Dört ayaklı gövde kurucusu. body_c/head_c/leg_c: atlas başlangıç hücreleri.
fn quadruped(
    body_c: u32, head_c: u32, leg_c: u32,
    body_off: [f32; 3], body_size: [f32; 3],
    head_off: [f32; 3], head_size: [f32; 3],
    leg_size: f32, leg_h: f32,
) -> ModelDef {
    let body = Cuboid {
        offset: body_off,
        size: body_size,
        pivot: [0.0, 0.0, body_off[2]],
        part: BodyPart::Body,
        faces: faces_seq(body_c),
    };
    let head = Cuboid {
        offset: head_off,
        size: head_size,
        pivot: [head_off[0], 0.0, head_off[2] + head_size[2] * 0.3],
        part: BodyPart::Head,
        faces: faces_seq(head_c),
    };
    // Bacaklar gövde köşelerinin altında; pivot üstte (kalça)
    let fx = body_off[0] + body_size[0] - leg_size - 0.02; // ön
    let bx = body_off[0] + 0.02;                            // arka
    let ly = body_off[1] + body_size[1] - leg_size - 0.02;  // sol
    let ry = body_off[1] + 0.02;                            // sağ
    let mk_leg = |x: f32, y: f32, part: BodyPart| Cuboid {
        offset: [x, y, 0.0],
        size: [leg_size, leg_size, leg_h],
        pivot: [x + leg_size / 2.0, y + leg_size / 2.0, leg_h],
        part,
        faces: faces_seq(leg_c),
    };
    ModelDef {
        parts: vec![
            body,
            head,
            mk_leg(fx, ly, BodyPart::ArmL), // ön-sol
            mk_leg(fx, ry, BodyPart::ArmR), // ön-sağ
            mk_leg(bx, ly, BodyPart::LegL), // arka-sol
            mk_leg(bx, ry, BodyPart::LegR), // arka-sağ
        ],
    }
}

/// Tavuk: küçük gövde + kafa + 2 ince bacak (~0.65 boy).
fn chicken_model() -> ModelDef {
    let body = Cuboid {
        offset: [-0.17, -0.14, 0.22],
        size: [0.34, 0.28, 0.28],
        pivot: [0.0, 0.0, 0.22],
        part: BodyPart::Body,
        faces: faces_seq(78),
    };
    let head = Cuboid {
        offset: [0.08, -0.10, 0.48],
        size: [0.20, 0.20, 0.26],
        pivot: [0.12, 0.0, 0.5],
        part: BodyPart::Head,
        faces: faces_seq(84),
    };
    let leg_l = Cuboid {
        offset: [-0.04, 0.03, 0.0],
        size: [0.07, 0.07, 0.22],
        pivot: [0.0, 0.065, 0.22],
        part: BodyPart::LegL,
        faces: faces_seq(90),
    };
    let leg_r = Cuboid {
        offset: [-0.04, -0.10, 0.0],
        size: [0.07, 0.07, 0.22],
        pivot: [0.0, -0.065, 0.22],
        part: BodyPart::LegR,
        faces: faces_seq(90),
    };
    ModelDef { parts: vec![body, head, leg_l, leg_r] }
}

fn pig_model() -> ModelDef {
    quadruped(
        96, 102, 108,
        [-0.42, -0.26, 0.28], [0.84, 0.52, 0.42],
        [0.36, -0.16, 0.34], [0.30, 0.32, 0.30],
        0.15, 0.28,
    )
}

fn cow_model() -> ModelDef {
    quadruped(
        114, 120, 126,
        [-0.45, -0.30, 0.45], [0.90, 0.60, 0.46],
        [0.40, -0.17, 0.62], [0.32, 0.34, 0.34],
        0.16, 0.45,
    )
}

fn sheep_model() -> ModelDef {
    quadruped(
        132, 138, 144,
        [-0.40, -0.28, 0.40], [0.80, 0.56, 0.48],
        [0.34, -0.15, 0.60], [0.28, 0.30, 0.28],
        0.13, 0.40,
    )
}

pub static CHICKEN_MODEL: LazyLock<ModelDef> = LazyLock::new(chicken_model);
pub static PIG_MODEL: LazyLock<ModelDef> = LazyLock::new(pig_model);
pub static COW_MODEL: LazyLock<ModelDef> = LazyLock::new(cow_model);
pub static SHEEP_MODEL: LazyLock<ModelDef> = LazyLock::new(sheep_model);
