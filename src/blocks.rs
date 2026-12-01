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
    /// Statik chunk mesh'ine girmez; app render aşamasında dinamik/instance
    /// geometri olarak çizilir.
    Dynamic,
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
// Dünya hücresini ve çarpışmayı koruyan, ancak statik chunk mesh'i yerine
// dinamik render yolunda çizilen eksenli mekanik parça.
const fn dynamic_column(name: &'static str, top_bottom: u16, side: u16, hardness: f32) -> BlockDef {
    BlockDef { name, faces: [top_bottom, top_bottom, side, side, side, side], render: RenderType::Dynamic, hardness, transparent: true }
}
// Üst, alt ve yan ayrı (çimen...)
const fn tbs(name: &'static str, top: u16, bottom: u16, side: u16, hardness: f32, transparent: bool) -> BlockDef {
    cube(name, [top, bottom, side, side, side, side], hardness, transparent)
}
// Çapraz bitki billboard
const fn cross(name: &'static str, tex: u16, hardness: f32, height: f32, inset: f32) -> BlockDef {
    BlockDef { name, faces: [tex, tex, tex, tex, tex, tex], render: RenderType::Cross { height, inset }, hardness, transparent: true }
}
// Salt eşya (dünyaya yerleştirilemez; envanterde/yerde düz ikon)
const fn item(name: &'static str, tex: u16) -> BlockDef {
    BlockDef { name, faces: [tex, tex, tex, tex, tex, tex], render: RenderType::Cube, hardness: 0.2, transparent: true }
}

// ============================================================================
//  BLOK TABLOSU — tek gerçek kaynak
// ============================================================================
/// Ahşap şaftın kalıcı blok kimliği.
pub const WOODEN_SHAFT_ID: u32 = 147;
/// Demir şaftın kalıcı blok kimliği.
pub const IRON_SHAFT_ID: u32 = 148;
/// Küçük ahşap dişlinin kalıcı blok kimliği.
pub const SMALL_WOODEN_GEAR_ID: u32 = 149;
/// Büyük ahşap dişlinin kalıcı blok kimliği.
pub const LARGE_WOODEN_GEAR_ID: u32 = 150;
/// Demir dişlinin kalıcı blok kimliği.
pub const IRON_GEAR_ID: u32 = 151;
/// Akan sudan mekanik güç üreten su çarkının kalıcı blok kimliği.
pub const WATER_WHEEL_ID: u32 = 152;
/// Yel değirmeninin mekanik ağ düğümü olan göbeğinin kalıcı blok kimliği.
pub const WINDMILL_HUB_ID: u32 = 153;
/// Göbeğe bağlı, yalnızca dinamik olarak çizilen yel değirmeni kanadının kimliği.
pub const WINDMILL_BLADE_ID: u32 = 154;
/// Mekanik güçle katı malzemeleri öğüten makine.
pub const MECHANICAL_CRUSHER_ID: u32 = 155;
/// Mekanik güçle ahşabı verimli kesen ve temas hasarı veren makine.
pub const MECHANICAL_SAW_ID: u32 = 156;
/// Kırıcıda hazırlanmış, fırında daha hızlı işlenen bakır cevheri.
pub const CRUSHED_COPPER_ORE_ID: u32 = 157;
/// Kırıcıda hazırlanmış, fırında daha hızlı işlenen demir cevheri.
pub const CRUSHED_IRON_ORE_ID: u32 = 158;
/// Hayvanlardan elde edilen kemik.
pub const BONE_ID: u32 = 159;
/// Kırıcıda öğütülen tarım girdisi.
pub const BONE_MEAL_ID: u32 = 160;
/// Kırıcıda öğütülen buğday.
pub const FLOUR_ID: u32 = 161;
/// Kırıcıda öğütülen kömür.
pub const COAL_DUST_ID: u32 = 162;
/// Mekanik güçle item entity'lerini yatay yönde taşıyan bant.
pub const CONVEYOR_BELT_ID: u32 = 163;
/// Suyu giriş hücresinden ayrı boru ağına aktaran mekanik tüketici.
pub const MECHANICAL_PUMP_ID: u32 = 164;
/// Mekanik ağdan bağımsız, olay tabanlı su taşıma hattı.
pub const PIPE_ID: u32 = 165;
pub const MECHANICAL_GENERATOR_ID: u32 = 166;
pub const COPPER_CABLE_ID: u32 = 167;
pub const ELECTRIC_LAMP_ID: u32 = 168;
/// Savan yüzeyi (çimen gibi davranır).
pub const DRY_GRASS_ID: u32 = 169;
/// Tayga orman zemini (çimen gibi davranır).
pub const PODZOL_ID: u32 = 170;
/// Çöl kumunun altındaki kaya.
pub const SANDSTONE_ID: u32 = 171;
/// Yeraltı kayaç cepleri.
pub const GRANITE_ID: u32 = 172;
pub const ANDESITE_ID: u32 = 173;
/// Derinlerin (z < ~0) ana kayacı.
pub const SLATE_ID: u32 = 174;
/// Çiçekler ve çöl bitkileri (çapraz bitki).
pub const POPPY_ID: u32 = 175;
pub const DAISY_ID: u32 = 176;
pub const DANDELION_ID: u32 = 177;
pub const LAVENDER_ID: u32 = 178;
pub const CORNFLOWER_ID: u32 = 179;
pub const DEAD_BUSH_ID: u32 = 180;
/// Çölde kum üstünde biten sütun bitki.
pub const CACTUS_ID: u32 = 181;

// --- Atlas hücreleri 172+ (otomasyon blokları ve öğütülmüş ürünler) ---
// src/shaders/ui.frag::get_tex_id ve tools/assets/items_atlas.py ile aynı.
pub const TEX_BONE: u16 = 172;
pub const TEX_BONE_MEAL: u16 = 173;
pub const TEX_FLOUR: u16 = 174;
pub const TEX_COAL_DUST: u16 = 175;
pub const TEX_CRUSHED_COPPER: u16 = 176;
pub const TEX_CRUSHED_IRON: u16 = 177;
pub const TEX_PIPE: u16 = 178;
pub const TEX_LAMP_OFF: u16 = 179;
/// Yanan lamba: dünya shader'ında kendi ışığını saçar (emissive).
pub const TEX_LAMP_ON: u16 = 180;
pub const TEX_CABLE: u16 = 181;
pub const TEX_GENERATOR_TOP: u16 = 182;
pub const TEX_GENERATOR_SIDE: u16 = 183;
pub const TEX_CRUSHER_TOP: u16 = 184;
pub const TEX_CRUSHER_SIDE: u16 = 185;
pub const TEX_SAW_TOP: u16 = 186;
pub const TEX_SAW_SIDE: u16 = 187;
pub const TEX_CONVEYOR_TOP: u16 = 188;
pub const TEX_CONVEYOR_SIDE: u16 = 189;
pub const TEX_PUMP_TOP: u16 = 190;
pub const TEX_PUMP_SIDE: u16 = 191;

pub const WOODEN_SHAFT_CAPACITY: f32 = 32.0;
pub const IRON_SHAFT_CAPACITY: f32 = 96.0;
pub const SMALL_WOODEN_GEAR_CAPACITY: f32 = 24.0;
pub const LARGE_WOODEN_GEAR_CAPACITY: f32 = 48.0;
pub const IRON_GEAR_CAPACITY: f32 = 96.0;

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

    // ========================================================================
    //  v0.2.2 — Yeni eşyalar, kapılar, aletler, zırh, örs
    // ========================================================================

    // --- Ham malzemeler (cevher blokları bunları düşürür) ---
    b[55] = item("Kömür", 86);
    b[56] = item("Ham Bakır Cevheri", 87);
    b[57] = item("Ham Demir Cevheri", 88);
    b[58] = item("Obsidyen Parçası", 89);
    // Fırında işlenmiş metaller — kalite (data alanı) taşır, alet dayanıklılığını belirler
    b[59] = item("İşlenmiş Bakır", 87);
    b[60] = item("İşlenmiş Demir", 88);
    b[61] = item("Keskinleştirilmiş Obsidyen", 102);

    // --- Kullanım eşyaları ---
    b[62] = item("Çakmak", 114);      // fırın tutuşturma
    b[63] = item("Bakır Kova", 115);
    b[64] = item("Demir Kova", 116);
    b[65] = item("Makas", 117);       // yaprak/bitki hızlı kırma (kılıçtan devraldı)

    // --- İki bloklu kapılar (alt yerleştirilir, üst otomatik) ---
    b[66] = uniform("Meşe Kapı", 90, 1.2, true);
    b[67] = uniform("Meşe Kapı (Üst)", 91, 1.2, true);
    b[68] = uniform("Çam Kapı", 92, 1.2, true);
    b[69] = uniform("Çam Kapı (Üst)", 93, 1.2, true);
    b[70] = uniform("Huş Kapı", 94, 1.2, true);
    b[71] = uniform("Huş Kapı (Üst)", 95, 1.2, true);

    // --- Alet hiyerarşisi: çakmak taşı (47/113/114) → bakır → demir → obsidyen ---
    b[72] = item("Bakır Kılıç", 96);
    b[73] = item("Bakır Balta", 97);
    b[74] = item("Bakır Kazma", 98);
    b[75] = item("Demir Kılıç", 99);
    b[76] = item("Demir Balta", 100);
    b[77] = item("Demir Kazma", 101);
    b[78] = item("Obsidyen Kılıç", 103);
    b[79] = item("Obsidyen Balta", 104);
    b[80] = item("Obsidyen Kazma", 105);

    // --- Zırh (kask / zırh / tozluk / kolluk) ---
    b[81] = item("Bakır Kask", 106);
    b[82] = item("Bakır Zırh", 107);
    b[83] = item("Bakır Tozluk", 108);
    b[84] = item("Bakır Kolluk", 109);
    b[85] = item("Demir Kask", 110);
    b[86] = item("Demir Zırh", 111);
    b[87] = item("Demir Tozluk", 112);
    b[88] = item("Demir Kolluk", 113);

    // --- Örs (tamir istasyonu; ön yüzü oyuncuya döner) ---
    b[89] = cube("Örs", [118, 119, 120, 120, 121, 121], 2.5, false);

    // ========================================================================
    //  v0.2.3 — Tarım & Hayvancılık Çağı
    // ========================================================================

    // --- Tarım blokları ---
    // Sürülmüş toprak: üst doku ıslaklığa göre (face_tex: kuru 122 / ıslak 123)
    b[90] = cube("Sürülmüş Toprak", [122, 2, 2, 2, 2, 2], 0.5, false);
    // Ekinler: 4 evreli çapraz bitkiler — evre yön bitlerinde, doku cross_tex ile
    b[91] = cross("Buğday Ekini", 124, 0.0, 1.0, 0.0);
    b[92] = cross("Patates Ekini", 128, 0.0, 0.8, 0.05);
    b[93] = cross("Domates Ekini", 132, 0.0, 1.0, 0.05);
    b[94] = uniform("Yün Bloğu", 141, 0.6, false);

    // --- Tarım ürünleri / yiyecekler ---
    b[95] = item("Buğday", 136);
    b[96] = item("Buğday Tohumu", 137);
    b[97] = item("Patates", 138);
    b[98] = item("Domates", 139);
    b[99] = item("Ekmek", 140);
    b[107] = item("Deri", 142);

    // --- Su dolu kovalar (63/64 boş hâlleri) ---
    b[108] = item("Su Dolu Bakır Kova", 143);
    b[109] = item("Su Dolu Demir Kova", 144);

    // --- Kürekler (toprak/kum kazısı) ---
    b[121] = item("Çakmak Taşı Kürek", 145);
    b[122] = item("Bakır Kürek", 146);
    b[123] = item("Demir Kürek", 147);
    b[124] = item("Obsidyen Kürek", 148);

    // --- Çapalar (toprağı sürme) ---
    b[125] = item("Çakmak Taşı Çapa", 149);
    b[126] = item("Bakır Çapa", 150);
    b[127] = item("Demir Çapa", 151);
    b[128] = item("Obsidyen Çapa", 152);

    // --- Etler (çiğ → fırında pişmiş) ---
    b[129] = item("Çiğ Tavuk Eti", 153);
    b[130] = item("Pişmiş Tavuk Eti", 154);
    b[131] = item("Çiğ Domuz Eti", 155);
    b[132] = item("Pişmiş Domuz Eti", 156);
    b[133] = item("Çiğ Biftek", 157);
    b[134] = item("Pişmiş Biftek", 158);
    b[135] = item("Çiğ Koyun Eti", 159);
    b[136] = item("Pişmiş Koyun Eti", 160);

    // ========================================================================
    //  v0.2.4 — Keşif Çağı: yeni biyom blokları + keşif eşyaları
    // ========================================================================
    b[137] = uniform("Bazalt", 161, 2.0, false);            // volkanik koyu taş
    b[138] = uniform("Lav", 162, 999999.0, false);          // kırılmaz; temas yakar, ışık saçar
    b[139] = column("Kızıl Kütük", 163, 164, 1.0, false);   // kızıl orman ağacı
    b[140] = uniform("Kızıl Yaprak", 165, 0.8, true);
    b[141] = uniform("Kızıl Kalas", 166, 1.0, false);
    b[142] = column("Mantar Sapı", 167, 167, 0.8, false);   // dev mantar gövdesi
    b[143] = uniform("Kırmızı Mantar Şapkası", 168, 0.8, false);
    b[144] = uniform("Kahverengi Mantar Şapkası", 169, 0.8, false);
    b[145] = item("Dürbün", 170);                           // sağ tık basılı: yakınlaştırma
    b[146] = item("Harita", 171);                           // elde tutunca kuşbakışı harita

    // --- v0.2.4 Elektrik & Mekanik Çağı: şaftlar ve dişliler ---
    // Ahşap parçalar kütük/kalas, demir parçalar örs yüzeylerini kullanır;
    // makineler, boru, kablo, lamba ve öğütülmüş ürünlerin kendi hücreleri
    // vardır (atlas 172-191, tools/assets ile üretilir).
    b[WOODEN_SHAFT_ID as usize] = dynamic_column("Ahşap Şaft", 5, 4, 1.0);
    b[IRON_SHAFT_ID as usize] = dynamic_column("Demir Şaft", 118, 120, 2.5);
    b[SMALL_WOODEN_GEAR_ID as usize] = dynamic_column("Küçük Ahşap Dişli", 5, 24, 1.0);
    b[LARGE_WOODEN_GEAR_ID as usize] = dynamic_column("Büyük Ahşap Dişli", 5, 24, 1.5);
    b[IRON_GEAR_ID as usize] = dynamic_column("Demir Dişli", 118, 120, 2.5);
    b[WATER_WHEEL_ID as usize] = dynamic_column("Su Çarkı", 5, 24, 1.5);
    b[WINDMILL_HUB_ID as usize] = dynamic_column("Yel Değirmeni Göbeği", 5, 4, 1.5);
    b[WINDMILL_BLADE_ID as usize] =
        dynamic_column("Yel Değirmeni Kanadı", 24, 24, 0.8);
    b[MECHANICAL_CRUSHER_ID as usize] =
        column("Mekanik Kırıcı", TEX_CRUSHER_TOP, TEX_CRUSHER_SIDE, 3.0, false);
    b[MECHANICAL_SAW_ID as usize] =
        column("Mekanik Testere", TEX_SAW_TOP, TEX_SAW_SIDE, 2.5, false);
    b[CRUSHED_COPPER_ORE_ID as usize] = item("Kırılmış Bakır Cevheri", TEX_CRUSHED_COPPER);
    b[CRUSHED_IRON_ORE_ID as usize] = item("Kırılmış Demir Cevheri", TEX_CRUSHED_IRON);
    b[BONE_ID as usize] = item("Kemik", TEX_BONE);
    b[BONE_MEAL_ID as usize] = item("Kemik Tozu", TEX_BONE_MEAL);
    b[FLOUR_ID as usize] = item("Un", TEX_FLOUR);
    b[COAL_DUST_ID as usize] = item("Kömür Tozu", TEX_COAL_DUST);
    b[CONVEYOR_BELT_ID as usize] =
        column("Konveyör Bandı", TEX_CONVEYOR_TOP, TEX_CONVEYOR_SIDE, 2.0, false);
    b[MECHANICAL_PUMP_ID as usize] =
        column("Mekanik Pompa", TEX_PUMP_TOP, TEX_PUMP_SIDE, 2.5, false);
    b[PIPE_ID as usize] = uniform("Bakır Boru", TEX_PIPE, 1.5, false);
    b[MECHANICAL_GENERATOR_ID as usize] =
        column("Mekanik Jeneratör", TEX_GENERATOR_TOP, TEX_GENERATOR_SIDE, 3.0, false);
    b[COPPER_CABLE_ID as usize] = dynamic_column("Bakır Kablo", TEX_CABLE, TEX_CABLE, 1.0);
    b[ELECTRIC_LAMP_ID as usize] = uniform("Elektrik Lambası", TEX_LAMP_OFF, 0.8, true);

    // --- Biyom yüzeyleri (dünya üreticisi) ---
    b[DRY_GRASS_ID as usize] = tbs("Kuru Çimen", 192, 2, 193, 0.5, false);
    b[PODZOL_ID as usize] = tbs("Çam Toprağı", 194, 2, 195, 0.5, false);
    b[SANDSTONE_ID as usize] = tbs("Kumtaşı", 196, 196, 197, 1.0, false);
    b[GRANITE_ID as usize] = uniform("Granit", 198, 1.6, false);
    b[ANDESITE_ID as usize] = uniform("Andezit", 199, 1.6, false);
    b[SLATE_ID as usize] = uniform("Koyu Kayrak", 200, 2.2, false);
    b[POPPY_ID as usize] = cross("Gelincik", 201, 0.0, 0.8, 0.12);
    b[DAISY_ID as usize] = cross("Papatya", 202, 0.0, 0.8, 0.12);
    b[DANDELION_ID as usize] = cross("Karahindiba", 203, 0.0, 0.75, 0.12);
    b[LAVENDER_ID as usize] = cross("Lavanta", 204, 0.0, 0.95, 0.1);
    b[CORNFLOWER_ID as usize] = cross("Peygamber Çiçeği", 205, 0.0, 0.8, 0.12);
    b[DEAD_BUSH_ID as usize] = cross("Kuru Çalı", 206, 0.0, 0.8, 0.1);
    b[CACTUS_ID as usize] = column("Kaktüs", 207, 208, 0.4, false);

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
    b[113] = uniform("Çakmak Taşı Balta", 74, 0.2, true);
    b[114] = uniform("Çakmak Taşı Kazma", 75, 0.2, true);
    // Basamaklar (yarım blok) — düz geometri worker_add_face'te ele alınır
    b[115] = uniform("Meşe Yarım Basamak", 24, 1.0, true);
    b[116] = uniform("Çam Yarım Basamak", 25, 1.0, true);
    b[117] = uniform("Huş Yarım Basamak", 26, 1.0, true);
    b[118] = uniform("Meşe Dikey Kalas", 24, 1.0, true);
    b[119] = uniform("Çam Dikey Kalas", 25, 1.0, true);
    b[120] = uniform("Huş Dikey Kalas", 26, 1.0, true);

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
    /// Yüzü dönük (fırın/askı/sandık/örs): ön yüzün baktığı yön
    /// 0 = +Y, 1 = -Y, 2 = +X, 3 = -X.
    Facing,
    /// Yatay yarım basamak: 0 = alt yarım, 1 = üst yarım.
    SlabZ,
    /// Dikey yarım kalas (hücrenin hangi yarısı dolu):
    /// 0 = -Y, 1 = +Y, 2 = -X, 3 = +X yarısı.
    SlabSide,
    /// Kapı: bit 0-1 = kapalı panelin yaslandığı kenar (0:-Y, 1:+Y, 2:-X, 3:+X),
    /// bit 2 = açık mı, bit 3 = menteşe (0 = sol, 1 = sağ).
    Door,
    /// Durum bitleri (yön değil): sürülmüş toprakta bit 0 = ıslak,
    /// ekinlerde bit 0-1 = büyüme evresi. Yerleştirmede 0 başlar.
    State,
}

pub fn orient_kind(id: u32) -> OrientKind {
    match id {
        4 | 33 | 34 | 35 | 139
        | WOODEN_SHAFT_ID | IRON_SHAFT_ID
        | SMALL_WOODEN_GEAR_ID | LARGE_WOODEN_GEAR_ID | IRON_GEAR_ID
        | WATER_WHEEL_ID | WINDMILL_HUB_ID
        | MECHANICAL_CRUSHER_ID | MECHANICAL_SAW_ID
        | MECHANICAL_GENERATOR_ID => OrientKind::Axis,
        37 | 38 | 39 | 89 | CONVEYOR_BELT_ID | MECHANICAL_PUMP_ID => OrientKind::Facing,
        115..=117 => OrientKind::SlabZ,            // yarım basamaklar
        118..=120 => OrientKind::SlabSide,         // dikey kalaslar
        66..=71 => OrientKind::Door,               // iki bloklu kapılar
        90..=93 | ELECTRIC_LAMP_ID => OrientKind::State,
        _ => OrientKind::None,
    }
}

// ============================================================================
//  MEKANİK BLOK YARDIMCILARI (v0.2.4)
// ============================================================================

/// Mekanik ağ topolojisine gerçek bir düğüm sağlayan blok kimliği mi?
#[inline]
pub const fn has_mechanical_node(id: u32) -> bool {
    is_shaft(id)
        || is_gear(id)
        || matches!(
            id,
            WATER_WHEEL_ID
                | WINDMILL_HUB_ID
                | MECHANICAL_CRUSHER_ID
                | MECHANICAL_SAW_ID
                | CONVEYOR_BELT_ID
                | MECHANICAL_PUMP_ID
                | MECHANICAL_GENERATOR_ID
        )
}

#[inline]
pub const fn is_mechanical_machine(id: u32) -> bool {
    matches!(id, MECHANICAL_CRUSHER_ID | MECHANICAL_SAW_ID)
}

#[inline]
pub const fn is_pipe(id: u32) -> bool {
    id == PIPE_ID
}

#[inline]
pub const fn is_electrical_block(id: u32) -> bool {
    matches!(
        id,
        MECHANICAL_GENERATOR_ID | COPPER_CABLE_ID | ELECTRIC_LAMP_ID
    )
}

/// Facing nibble used by conveyors and pumps: 0=+Y, 1=-Y, 2=+X, 3=-X.
pub const fn facing_offset(orient: u32) -> (i32, i32, i32) {
    match orient & 3 {
        1 => (0, -1, 0),
        2 => (1, 0, 0),
        3 => (-1, 0, 0),
        _ => (0, 1, 0),
    }
}

/// Özel mekanik render yolunda çizilen blok kimliği mi?
///
/// Kanatlar ağ düğümü değildir; bağlı oldukları göbeğin hareketini görsel olarak
/// izlerler.
#[inline]
pub const fn is_mechanical_visual_block(id: u32) -> bool {
    has_mechanical_node(id) || id == WINDMILL_BLADE_ID
}

/// Mekanik yerleşim değişikliklerini kirli saymak için geniş semantik yardımcı.
///
/// Ağ taraması gereken yerler daha dar olan [`has_mechanical_node`] predikatını
/// kullanmalıdır.
#[inline]
pub const fn is_mechanical_block(id: u32) -> bool {
    is_mechanical_visual_block(id)
}

/// Ahşap veya demir şaft mı?
#[inline]
pub const fn is_shaft(id: u32) -> bool { matches!(id, WOODEN_SHAFT_ID | IRON_SHAFT_ID) }

/// Küçük/büyük ahşap veya demir dişli mi?
#[inline]
pub const fn is_gear(id: u32) -> bool {
    matches!(id, SMALL_WOODEN_GEAR_ID | LARGE_WOODEN_GEAR_ID | IRON_GEAR_ID)
}

/// Şaftın taşıyabileceği azami mekanik yük (`None`: şaft değil).
#[inline]
pub const fn shaft_capacity(id: u32) -> Option<f32> {
    match id {
        WOODEN_SHAFT_ID => Some(WOODEN_SHAFT_CAPACITY),
        IRON_SHAFT_ID => Some(IRON_SHAFT_CAPACITY),
        _ => None,
    }
}

/// Dişlinin taşıyabileceği azami mekanik yük (`None`: dişli değil).
#[inline]
pub const fn gear_capacity(id: u32) -> Option<f32> {
    match id {
        SMALL_WOODEN_GEAR_ID => Some(SMALL_WOODEN_GEAR_CAPACITY),
        LARGE_WOODEN_GEAR_ID => Some(LARGE_WOODEN_GEAR_CAPACITY),
        IRON_GEAR_ID => Some(IRON_GEAR_CAPACITY),
        _ => None,
    }
}

/// Dişlinin yarıçap sınıfı: küçük/demir `0`, büyük ahşap `1`.
#[inline]
pub const fn gear_order(id: u32) -> Option<u8> {
    match id {
        SMALL_WOODEN_GEAR_ID | IRON_GEAR_ID => Some(0),
        LARGE_WOODEN_GEAR_ID => Some(1),
        _ => None,
    }
}

// ============================================================================
//  TARIM YARDIMCILARI (v0.2.3)
// ============================================================================

/// Ekin bloğu mu? (buğday/patates/domates)
#[inline]
pub fn is_crop(id: u32) -> bool { matches!(id, 91..=93) }

/// Çimen gibi davranan yüzey blokları: toprak düşürür, çapalanır, üstünde
/// çiftlik hayvanı doğar.
#[inline]
pub fn is_grass_block(id: u32) -> bool { matches!(id, 1 | DRY_GRASS_ID | PODZOL_ID) }

/// Ekinlerin son büyüme evresi (evre 0-3, yön bitlerinin 0-1'inde).
pub const CROP_MAX_STAGE: u32 = 3;

/// Ekilebilir eşya → ekin bloğu (sürülmüş toprağa sağ tık).
pub fn crop_of_item(item: u32) -> Option<u32> {
    match item {
        96 => Some(91), // buğday tohumu → buğday ekini
        97 => Some(92), // patates → patates ekini
        98 => Some(93), // domates → domates ekini
        _ => None,
    }
}

/// Çapraz (cross) bitkilerin dokusu: ekinlerde evreye göre kayar.
pub fn cross_tex(id: u32, orient: u32) -> u16 {
    if is_crop(id) {
        def(id).faces[0] + (orient & 3).min(CROP_MAX_STAGE) as u16
    } else {
        def(id).faces[0]
    }
}

/// Yiyecek: doyurduğu açlık puanı (0 = yiyecek değil).
/// Pişmiş yemeklerde fırın kalitesi (data) besleyiciliği ölçekler (%70-%100).
pub fn food_value(id: u32) -> f32 {
    match id {
        42 => 30.0,   // elma
        97 => 10.0,   // çiğ patates (ekmek/pişirme daha mantıklı)
        98 => 22.0,   // domates
        99 => 40.0,   // ekmek
        129 => 8.0,   // çiğ tavuk
        131 => 10.0,  // çiğ domuz
        133 => 10.0,  // çiğ biftek
        135 => 9.0,   // çiğ koyun
        130 => 35.0,  // pişmiş tavuk
        132 => 45.0,  // pişmiş domuz
        134 => 50.0,  // pişmiş biftek
        136 => 40.0,  // pişmiş koyun
        _ => 0.0,
    }
}

/// Kürek mi? (toprak sınıfı blokları hızlı kazar)
#[inline]
pub fn is_shovel(id: u32) -> bool { matches!(id, 121..=124) }

/// Çapa mı? (çim/toprağı sürülmüş toprağa çevirir)
#[inline]
pub fn is_hoe(id: u32) -> bool { matches!(id, 125..=128) }

// ============================================================================
//  KAPI YARDIMCILARI (v0.2.2)
// ============================================================================

#[inline]
pub fn is_door(id: u32) -> bool { matches!(id, 66..=71) }

#[inline]
pub fn door_is_top(id: u32) -> bool { matches!(id, 67 | 69 | 71) }

/// Kapının diğer yarısının id'si (alt ↔ üst).
#[inline]
pub fn door_counterpart(id: u32) -> u32 {
    if door_is_top(id) { id - 1 } else { id + 1 }
}

/// Kapı paneli kalınlığı (hücre biriminde).
pub const DOOR_THICKNESS: f32 = 0.14;

/// Kapı panelinin hücre içindeki sınırları (x0, y0, x1, y1; 0..1).
/// Yön nibble'ı: bit 0-1 = kapalı panelin yaslandığı kenar (0:-Y, 1:+Y, 2:-X, 3:+X),
/// bit 2 = açık, bit 3 = menteşe sağda. Açık panel, menteşe tarafındaki dik kenara döner.
pub fn door_panel_bounds(orient: u32) -> (f32, f32, f32, f32) {
    let facing = orient & 3;
    let open = (orient >> 2) & 1 == 1;
    let hinge_right = (orient >> 3) & 1 == 1;
    let t = DOOR_THICKNESS;
    let edge = if !open {
        facing
    } else {
        match facing {
            0 | 1 => if hinge_right { 3 } else { 2 },
            _ => if hinge_right { 1 } else { 0 },
        }
    };
    match edge {
        0 => (0.0, 0.0, 1.0, t),       // -Y kenarı
        1 => (0.0, 1.0 - t, 1.0, 1.0), // +Y kenarı
        2 => (0.0, 0.0, t, 1.0),       // -X kenarı
        _ => (1.0 - t, 0.0, 1.0, 1.0), // +X kenarı
    }
}

/// Kapı animasyonu için menteşe noktası ve panel doğrultuları:
/// (pivot_x, pivot_y, kapalı_yön, açık_yön) — hücre biriminde; panel pivottan
/// 1 birim uzanır, animasyonda kapalı yönden açık yöne döner.
pub fn door_hinge(orient: u32) -> ((f32, f32), (f32, f32), (f32, f32)) {
    let facing = orient & 3;
    let hinge_right = (orient >> 3) & 1 == 1;
    match (facing, hinge_right) {
        (0, false) => ((0.0, 0.0), (1.0, 0.0), (0.0, 1.0)),
        (0, true)  => ((1.0, 0.0), (-1.0, 0.0), (0.0, 1.0)),
        (1, false) => ((0.0, 1.0), (1.0, 0.0), (0.0, -1.0)),
        (1, true)  => ((1.0, 1.0), (-1.0, 0.0), (0.0, -1.0)),
        (2, false) => ((0.0, 0.0), (0.0, 1.0), (1.0, 0.0)),
        (2, true)  => ((0.0, 1.0), (0.0, -1.0), (1.0, 0.0)),
        (3, false) => ((1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)),
        _          => ((1.0, 1.0), (0.0, -1.0), (-1.0, 0.0)),
    }
}

/// Yere düşen eşyalar bu hücreden geçebilir mi?
/// Hava, su, bitkiler, yerdeki düz eşyalar ve AÇIK kapı geçilebilir;
/// katı bloklar ve kapalı kapı engeller.
pub fn item_passable(id: u32, orient: u32) -> bool {
    if id == 0 || id == 6 || (100..=106).contains(&id) { return true; }
    if matches!(def(id).render, RenderType::Cross { .. }) { return true; }
    if (42..=52).contains(&id) || id == 113 || id == 114 { return true; }
    if is_door(id) { return (orient >> 2) & 1 == 1; }
    false
}

/// Örs onarımı için gereken malzeme (alet/zırh id'sine göre).
pub fn repair_material(id: u32) -> Option<u32> {
    match id {
        47 | 113 | 114 | 121 | 125 => Some(49),  // çakmak taşı seti ← keskin çakmak taşı
        72..=74 | 81..=84 | 122 | 126 | 63 | 108 => Some(59), // bakır ← işlenmiş bakır
        75..=77 | 85..=88 | 62 | 65 | 123 | 127 | 64 | 109 => Some(60), // demir ← işlenmiş demir
        78..=80 | 124 | 128 => Some(61),         // obsidyen ← keskinleştirilmiş obsidyen
        _ => None,
    }
}

// ============================================================================
//  EŞYA / ALET / ZIRH TABLOLARI (v0.2.2)
// ============================================================================

/// Genel "blok koy" akışıyla dünyaya YERLEŞTİRİLEMEZ id'ler.
/// (Kapı altları 66/68/70 özel yerleştirme akışıyla konur, burada yok.)
pub fn is_pure_item(id: u32) -> bool {
    matches!(id, 46..=52 | 55..=65 | 67 | 69 | 71 | 72..=88 | 95..=99 | 107..=109 | 113 | 114 | 121..=136 | 145 | 146 | 157..=162)
}

/// Aletin/zırhın tam dayanıklılığı (0 = aşınmaz).
pub fn max_durability(id: u32) -> u32 {
    match id {
        47 | 113 | 114 | 121 | 125 => 80,   // çakmak taşı seti (+kürek/çapa)
        72..=74 | 122 | 126 => 180,         // bakır aletler
        75..=77 | 123 | 127 => 360,         // demir aletler
        78..=80 | 124 | 128 => 720,         // obsidyen aletler
        81..=84 => 200,                     // bakır zırh
        85..=88 => 400,                     // demir zırh
        62 => 64,                           // çakmak
        65 => 160,                          // makas
        63 | 108 => 32,                     // bakır kova (az kullanım — su döktükçe aşınır)
        64 | 109 => 128,                    // demir kova
        _ => 0,
    }
}

/// Varlıklara/oyunculara vuruş hasarı — kılıç hiyerarşisi:
/// çakmak taşı → bakır → demir → obsidyen. Çıplak el zayıftır.
pub fn attack_damage(id: u32) -> f32 {
    match id {
        47 => 3.0,              // çakmak taşı kılıcı
        72 => 5.0,              // bakır kılıç
        75 => 7.0,              // demir kılıç
        78 => 10.0,             // obsidyen kılıç
        113 | 114 | 121 => 2.0, // çakmak taşı balta/kazma/kürek
        73 | 74 | 122 => 3.0,   // bakır balta/kazma/kürek
        76 | 77 | 123 => 4.5,   // demir balta/kazma/kürek
        79 | 80 | 124 => 6.0,   // obsidyen balta/kazma/kürek
        _ => 0.75,              // çıplak el / diğer eşyalar (çapa dahil)
    }
}

/// Zırh parçasının slotu: 0 kask, 1 zırh (göğüs), 2 tozluk, 3 kolluk.
pub fn armor_slot(id: u32) -> Option<usize> {
    match id {
        81 | 85 => Some(0),
        82 | 86 => Some(1),
        83 | 87 => Some(2),
        84 | 88 => Some(3),
        _ => None,
    }
}

/// Parçanın hasar azaltma payı (tam takım: bakır %30, demir %50).
pub fn armor_reduction(id: u32) -> f32 {
    match id {
        81 => 0.05, 82 => 0.12, 83 => 0.08, 84 => 0.05, // bakır
        85 => 0.08, 86 => 0.20, 87 => 0.14, 88 => 0.08, // demir
        _ => 0.0,
    }
}

/// Kazma tier'ı: 0 kazma değil, 1 çakmak taşı, 2 bakır, 3 demir, 4 obsidyen.
pub fn pickaxe_tier(tool_id: u32) -> u32 {
    match tool_id { 114 => 1, 74 => 2, 77 => 3, 80 => 4, _ => 0 }
}

/// UI dayanıklılık çubuğu için kalan oran (0..1). Aşınmayan eşyalarda -1
/// (çubuk çizilmez). data 0 = hiç aşınmamış (tam dolu).
pub fn durability_fraction(id: u32, data: u32) -> f32 {
    let max = max_durability(id);
    if max == 0 { return -1.0; }
    let left = if data == 0 { max } else { data.min(max) };
    left as f32 / max as f32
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
            // bit 3 ganimet bayrağı olabilir (v0.2.4) — yalnızca yön bitlerine bak
            let front: u8 = match orient & 3 { 1 => 3, 2 => 4, 3 => 5, _ => 2 };
            let back: u8 = match front { 2 => 3, 3 => 2, 4 => 5, _ => 4 };
            if face_id == front { d.faces[2] }      // ön doku
            else if face_id == back { d.faces[3] }  // arka doku
            else { d.faces[4] }                     // yan doku
        }
        OrientKind::State => {
            // Sürülmüş toprak: üst yüz ıslaklığa göre kuru (122) / ıslak (123)
            if id == 90 && face_id == 0 {
                if orient & 1 == 1 { 123 } else { 122 }
            } else if id == ELECTRIC_LAMP_ID && orient & 1 == 1 {
                TEX_LAMP_ON
            } else {
                d.faces[face_id as usize]
            }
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

/// Taş/maden blokları uygun tier'da kazma ister: demir cevheri en az bakır
/// kazma, obsidyen en az demir kazma ile hasat edilir.
/// Bloğun düşmesi için gereken en düşük kazma seviyesi (0 = elle bile düşer).
pub fn required_pickaxe_tier(block_type: u32) -> u32 {
    match block_type {
        2 | 13 | 16 | 17 | 137 | SANDSTONE_ID | GRANITE_ID | ANDESITE_ID | SLATE_ID => 1, // taş türleri, kömür, bakır → kazma
        18 | IRON_SHAFT_ID | IRON_GEAR_ID | MECHANICAL_CRUSHER_ID | MECHANICAL_SAW_ID
        | CONVEYOR_BELT_ID | MECHANICAL_PUMP_ID | MECHANICAL_GENERATOR_ID
        | COPPER_CABLE_ID => 2,
        19 => 3,                     // obsidyen → en az demir kazma
        _ => 0,
    }
}

pub fn can_harvest_block(tool_id: u32, block_type: u32) -> bool {
    let need = required_pickaxe_tier(block_type);
    need == 0 || pickaxe_tier(tool_id) >= need
}

pub fn get_tool_speed_multiplier(tool_id: u32, block_type: u32) -> f32 {
    let is_axe = matches!(tool_id, 113 | 73 | 76 | 79);
    let is_pick = matches!(tool_id, 114 | 74 | 77 | 80);
    // Tier hızları: çakmak taşı 3x, bakır 4x, demir 5.5x, obsidyen 7.5x
    let tier_speed = match tool_id {
        113 | 114 | 121 | 125 => 3.0,
        73 | 74 | 122 | 126 => 4.0,
        76 | 77 | 123 | 127 => 5.5,
        79 | 80 | 124 | 128 => 7.5,
        _ => 1.0,
    };

    let base = if is_axe {
        match block_type {
            4 | 33 | 34 | 35 | 139
            | WOODEN_SHAFT_ID | SMALL_WOODEN_GEAR_ID | LARGE_WOODEN_GEAR_ID
            | WATER_WHEEL_ID | WINDMILL_HUB_ID | WINDMILL_BLADE_ID => tier_speed,
            110..=112 | 115..=120 | 23..=25 | 36 | 38 | 39 | 66..=71 | 141..=144 => tier_speed, // ahşap + mantar
            _ => 1.0,
        }
    } else if is_pick {
        match block_type {
            2 | 13 | 16..=22 | 89 | 137 | SANDSTONE_ID | GRANITE_ID | ANDESITE_ID | SLATE_ID | IRON_SHAFT_ID
            | IRON_GEAR_ID
            | MECHANICAL_CRUSHER_ID | MECHANICAL_SAW_ID | CONVEYOR_BELT_ID
            | MECHANICAL_PUMP_ID | PIPE_ID | MECHANICAL_GENERATOR_ID
            | COPPER_CABLE_ID | ELECTRIC_LAMP_ID => tier_speed,
            _ => 1.0,
        }
    } else if is_shovel(tool_id) {
        match block_type {
            1 | 3 | 5 | 10 | 11 | 12 | 14 | 54 | 90 | DRY_GRASS_ID | PODZOL_ID => tier_speed, // toprak sınıfı
            _ => 1.0,
        }
    } else if tool_id == 65 {
        // Makas: yaprak/bitki kırpma aracı (bu görevi kılıçtan devraldı)
        match block_type {
            7 | 40 | 41 | 140 => 6.0,
            26..=32 | POPPY_ID..=DEAD_BUSH_ID => 4.0,
            _ => 1.0,
        }
    } else {
        // Kılıçlar dahil: blok kırma hızına etkisi yok — kılıç yalnızca
        // saldırı hasabı içindir (attack_damage).
        1.0
    };

    // Taş/maden ve uygun kazma yoksa 10 kat yavaş kır
    if matches!(
        block_type,
        2 | 13 | 16 | 17 | 18 | 19 | SANDSTONE_ID | GRANITE_ID | ANDESITE_ID | SLATE_ID | IRON_SHAFT_ID | IRON_GEAR_ID
    ) && pickaxe_tier(tool_id) == 0 {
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

    /// Kapı paneli: kapalıyken yaslandığı kenarda, açılınca menteşe
    /// tarafındaki dik kenara döner (sağ/sol menteşe farklı kenarlara).
    #[test]
    fn door_panel_bounds_follow_hinge() {
        // Kapalı, -Y kenarına yaslı
        assert_eq!(door_panel_bounds(0), (0.0, 0.0, 1.0, DOOR_THICKNESS));
        // Açık + menteşe solda → -X kenarına döner
        let b = door_panel_bounds(0b0100);
        assert!(b.2 <= DOOR_THICKNESS + 1e-6 && (b.3 - 1.0).abs() < 1e-6);
        // Açık + menteşe sağda → +X kenarına döner
        let b2 = door_panel_bounds(0b1100);
        assert!(b2.0 >= 1.0 - DOOR_THICKNESS - 1e-6);
        // Açık bit maskesi toggle'ı: aynı yöne geri döner
        let o = 0b1001u32; // +Y kenarı, menteşe sağda, kapalı
        assert_eq!(door_panel_bounds(o ^ 0b0100 ^ 0b0100), door_panel_bounds(o));
    }

    /// Kılıç hiyerarşisi: hasar ve dayanıklılık kademeli artmalı; çıplak el zayıf.
    #[test]
    fn weapon_hierarchy_increases() {
        let swords = [47u32, 72, 75, 78];
        for w in swords.windows(2) {
            assert!(attack_damage(w[1]) > attack_damage(w[0]), "hasar artmalı: {} → {}", w[0], w[1]);
            assert!(max_durability(w[1]) > max_durability(w[0]), "dayanıklılık artmalı");
        }
        assert!(attack_damage(0) < 1.0, "çıplak el zayıf olmalı");
        // Kılıç artık yaprak kırmayı hızlandırmaz; makas hızlandırır
        assert_eq!(get_tool_speed_multiplier(47, 7), 1.0);
        assert!(get_tool_speed_multiplier(65, 7) > 1.0);
        // Kazma tier'ları: demir cevheri çakmak taşı kazmayla hasat edilemez
        assert!(!can_harvest_block(114, 18));
        assert!(can_harvest_block(74, 18));
        assert!(!can_harvest_block(74, 19));
        assert!(can_harvest_block(77, 19));
    }

    #[test]
    fn shaft_ids_have_placeable_dynamic_definitions() {
        assert_eq!(WOODEN_SHAFT_ID, 147);
        assert_eq!(IRON_SHAFT_ID, 148);
        assert_ne!(WOODEN_SHAFT_ID, IRON_SHAFT_ID);
        assert_eq!(def(WOODEN_SHAFT_ID).name, "Ahşap Şaft");
        assert_eq!(def(IRON_SHAFT_ID).name, "Demir Şaft");
        assert!(matches!(def(WOODEN_SHAFT_ID).render, RenderType::Dynamic));
        assert!(matches!(def(IRON_SHAFT_ID).render, RenderType::Dynamic));
        assert!(!is_pure_item(WOODEN_SHAFT_ID));
        assert!(!is_pure_item(IRON_SHAFT_ID));
        assert!(is_mechanical_block(WOODEN_SHAFT_ID));
        assert!(is_mechanical_block(IRON_SHAFT_ID));
    }

    #[test]
    fn shafts_use_axis_orientation() {
        assert!(matches!(orient_kind(WOODEN_SHAFT_ID), OrientKind::Axis));
        assert!(matches!(orient_kind(IRON_SHAFT_ID), OrientKind::Axis));
        let wood = def(WOODEN_SHAFT_ID);
        assert_eq!(face_tex(WOODEN_SHAFT_ID, 1, 4), wood.faces[0]);
        assert_eq!(face_tex(WOODEN_SHAFT_ID, 2, 2), wood.faces[0]);
    }

    #[test]
    fn shaft_capacity_and_tools_follow_material() {
        let wood = shaft_capacity(WOODEN_SHAFT_ID).unwrap();
        let iron = shaft_capacity(IRON_SHAFT_ID).unwrap();
        assert_eq!(wood, WOODEN_SHAFT_CAPACITY);
        assert_eq!(iron, IRON_SHAFT_CAPACITY);
        assert!(iron > wood);
        assert_eq!(shaft_capacity(2), None);
        assert!(get_tool_speed_multiplier(113, WOODEN_SHAFT_ID) > 1.0);
        assert_eq!(get_tool_speed_multiplier(114, WOODEN_SHAFT_ID), 1.0);
        assert!(get_tool_speed_multiplier(74, IRON_SHAFT_ID) > 1.0);
        assert_eq!(get_tool_speed_multiplier(73, IRON_SHAFT_ID), 0.1);
        assert!(!can_harvest_block(114, IRON_SHAFT_ID));
        assert!(can_harvest_block(74, IRON_SHAFT_ID));
    }

    #[test]
    fn gear_definitions_capacity_order_and_tools_follow_material() {
        assert_eq!(SMALL_WOODEN_GEAR_ID, 149);
        assert_eq!(LARGE_WOODEN_GEAR_ID, 150);
        assert_eq!(IRON_GEAR_ID, 151);

        for id in [SMALL_WOODEN_GEAR_ID, LARGE_WOODEN_GEAR_ID, IRON_GEAR_ID] {
            assert!(matches!(def(id).render, RenderType::Dynamic));
            assert!(matches!(orient_kind(id), OrientKind::Axis));
            assert!(is_gear(id));
            assert!(is_mechanical_block(id));
            assert!(!is_pure_item(id));
        }

        assert_eq!(gear_capacity(SMALL_WOODEN_GEAR_ID), Some(SMALL_WOODEN_GEAR_CAPACITY));
        assert_eq!(gear_capacity(LARGE_WOODEN_GEAR_ID), Some(LARGE_WOODEN_GEAR_CAPACITY));
        assert_eq!(gear_capacity(IRON_GEAR_ID), Some(IRON_GEAR_CAPACITY));
        assert_eq!(gear_capacity(2), None);
        assert_eq!(gear_order(SMALL_WOODEN_GEAR_ID), Some(0));
        assert_eq!(gear_order(LARGE_WOODEN_GEAR_ID), Some(1));
        assert_eq!(gear_order(IRON_GEAR_ID), Some(0));
        assert_eq!(gear_order(2), None);

        assert!(get_tool_speed_multiplier(113, SMALL_WOODEN_GEAR_ID) > 1.0);
        assert!(get_tool_speed_multiplier(113, LARGE_WOODEN_GEAR_ID) > 1.0);
        assert_eq!(get_tool_speed_multiplier(114, SMALL_WOODEN_GEAR_ID), 1.0);
        assert!(get_tool_speed_multiplier(74, IRON_GEAR_ID) > 1.0);
        assert_eq!(get_tool_speed_multiplier(73, IRON_GEAR_ID), 0.1);
        assert!(!can_harvest_block(114, IRON_GEAR_ID));
        assert!(can_harvest_block(74, IRON_GEAR_ID));
    }

    #[test]
    fn renewable_source_ids_and_dynamic_roles_are_stable() {
        assert_eq!(WATER_WHEEL_ID, 152);
        assert_eq!(WINDMILL_HUB_ID, 153);
        assert_eq!(WINDMILL_BLADE_ID, 154);

        for id in [WATER_WHEEL_ID, WINDMILL_HUB_ID, WINDMILL_BLADE_ID] {
            assert!(matches!(def(id).render, RenderType::Dynamic));
            assert!(!is_pure_item(id));
            assert!(is_mechanical_visual_block(id));
            assert!(is_mechanical_block(id));
        }

        assert_eq!(def(WATER_WHEEL_ID).name, "Su Çarkı");
        assert_eq!(def(WINDMILL_HUB_ID).name, "Yel Değirmeni Göbeği");
        assert_eq!(def(WINDMILL_BLADE_ID).name, "Yel Değirmeni Kanadı");
    }

    #[test]
    fn renewable_sources_are_axis_nodes_but_blades_are_visual_only() {
        assert!(matches!(orient_kind(WATER_WHEEL_ID), OrientKind::Axis));
        assert!(matches!(orient_kind(WINDMILL_HUB_ID), OrientKind::Axis));
        assert!(matches!(orient_kind(WINDMILL_BLADE_ID), OrientKind::None));

        assert!(has_mechanical_node(WATER_WHEEL_ID));
        assert!(has_mechanical_node(WINDMILL_HUB_ID));
        assert!(!has_mechanical_node(WINDMILL_BLADE_ID));
        assert!(!has_mechanical_node(2));
        assert!(!is_mechanical_visual_block(2));

        let wheel = def(WATER_WHEEL_ID);
        assert_eq!(face_tex(WATER_WHEEL_ID, 1, 4), wheel.faces[0]);
        assert_eq!(face_tex(WATER_WHEEL_ID, 2, 2), wheel.faces[0]);
    }

    #[test]
    fn phase_four_machine_and_material_ids_are_stable() {
        assert_eq!(MECHANICAL_CRUSHER_ID, 155);
        assert_eq!(MECHANICAL_SAW_ID, 156);
        assert_eq!(CRUSHED_COPPER_ORE_ID, 157);
        assert_eq!(CRUSHED_IRON_ORE_ID, 158);
        assert_eq!(BONE_ID, 159);
        assert_eq!(BONE_MEAL_ID, 160);
        assert_eq!(FLOUR_ID, 161);
        assert_eq!(COAL_DUST_ID, 162);
        for id in [MECHANICAL_CRUSHER_ID, MECHANICAL_SAW_ID] {
            assert!(is_mechanical_machine(id));
            assert!(has_mechanical_node(id));
            assert!(matches!(orient_kind(id), OrientKind::Axis));
            assert!(!is_pure_item(id));
            assert!(!can_harvest_block(114, id));
            assert!(can_harvest_block(74, id));
        }
        for id in [
            CRUSHED_COPPER_ORE_ID,
            CRUSHED_IRON_ORE_ID,
            BONE_ID,
            BONE_MEAL_ID,
            FLOUR_ID,
            COAL_DUST_ID,
        ] {
            assert!(is_pure_item(id));
        }
    }

    #[test]
    fn phase_five_transport_and_fluid_ids_are_stable() {
        assert_eq!(CONVEYOR_BELT_ID, 163);
        assert_eq!(MECHANICAL_PUMP_ID, 164);
        assert_eq!(PIPE_ID, 165);
        for id in [CONVEYOR_BELT_ID, MECHANICAL_PUMP_ID] {
            assert!(has_mechanical_node(id));
            assert!(matches!(orient_kind(id), OrientKind::Facing));
            assert!(!is_pure_item(id));
            assert!(can_harvest_block(74, id));
        }
        assert!(is_pipe(PIPE_ID));
        assert!(!has_mechanical_node(PIPE_ID));
        assert!(matches!(orient_kind(PIPE_ID), OrientKind::None));
        assert_eq!(facing_offset(0), (0, 1, 0));
        assert_eq!(facing_offset(3), (-1, 0, 0));
    }

    #[test]
    fn phase_six_electrical_ids_roles_and_lamp_state_are_stable() {
        assert_eq!(MECHANICAL_GENERATOR_ID, 166);
        assert_eq!(COPPER_CABLE_ID, 167);
        assert_eq!(ELECTRIC_LAMP_ID, 168);
        assert!(has_mechanical_node(MECHANICAL_GENERATOR_ID));
        assert!(is_electrical_block(MECHANICAL_GENERATOR_ID));
        assert!(matches!(
            orient_kind(MECHANICAL_GENERATOR_ID),
            OrientKind::Axis
        ));
        assert!(!has_mechanical_node(COPPER_CABLE_ID));
        assert!(is_electrical_block(COPPER_CABLE_ID));
        assert!(matches!(def(COPPER_CABLE_ID).render, RenderType::Dynamic));
        assert!(matches!(orient_kind(ELECTRIC_LAMP_ID), OrientKind::State));
        assert!(light_transparent(ELECTRIC_LAMP_ID));
        assert_ne!(
            face_tex(ELECTRIC_LAMP_ID, 0, 0),
            face_tex(ELECTRIC_LAMP_ID, 1, 0)
        );
    }
}
