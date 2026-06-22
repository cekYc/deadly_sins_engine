# v0.3.0 "3D Modeller" — Teknik Tasarım Dokümanı

> Amaç: Billboard'lardan **kutu (cuboid) tabanlı 3D modellere** geçmek. Yaratıklar
> kafa/gövde/kol/bacak gibi ayrı kutulardan oluşacak; oyuncunun bir gövdesi olacak
> (1. şahısta omuz/kol/bacak görünür, kafa gizli); 3. şahıs kamera eklenecek.
> Tam poligon/iskelet (glTF, bone skinning) **bilinçli olarak kapsam dışı** — voxel
> estetiğine ve motorun hafifliğine kutu-modeller oturuyor.

---

## 1. Mevcut render mimarisi (çıkış noktası)

| Parça | Durum |
|---|---|
| Koordinat | **Z-yukarı**. `camera_pos` = göz; oyuncu 0.8 geniş × 1.6 yüksek. Varlık: x/y yatay, z taban. |
| Vertex | `Vertex { pos:[f32;3], tex_coord:[f32;2], light:f32 }` (`vulkan/types.rs`) |
| Doku | Tek blok atlası (16×16). UV şeması: `tex_coord.x = tex_id*100 + local_u`, shader `/100` ile çözüyor (`shaders/shader.frag`). |
| Işık | `light` içinde paketli: `sl = mod(light,16)`, `tl = floor(light/16)`. `light<0` → güneş. |
| Descriptor | Tek set: `binding 0` = UBO, `binding 1` = blok atlası sampler. |
| Pipeline | `opaque`, `transparent`, `ui`, `text` (`app.rs`). UBO `model` matrisi şu an ~identity; mesh'ler dünya-uzayına pişirilmiş. |
| Varlık render | `build_entities_mesh` → billboard (Echo/Snare) + kutu (Taint), "collapse" dinamik buffer'ına eklenip çizilir. |
| Shader derleme | glsl → `.spv` elle derlenip repoda (`glslc`/`glslangValidator` gerekiyor). |

**Temel kısıt:** Her şey dünya-uzayına pişiriliyor; nesne-başı transform yok. UV şeması
blok-atlasına özel, keyfi "skin" dokusuna uygun değil.

---

## 2. Hedef mimari (genel bakış)

```
                 ┌─────────────────────────────────────────┐
                 │ ModelDef (statik tanım)                  │
                 │  parts: Vec<Cuboid{offset,size,pivot,uv}}│
                 │  Echo / Snare / Taint / Player için      │
                 └─────────────────────────────────────────┘
                                   │  (örnekleme)
   Entity/Player durumu  ──────────┤
   (pos, body_yaw, anim) ──────────┤
                                   ▼
        build_model_mesh()  ── her parçayı pivot etrafında animasyon
        (CPU, her kare)        açısıyla döndür → body_yaw uygula →
                               dünya-uzayına yaz (standart UV + light)
                                   │
                                   ▼
        model dinamik vertex/index buffer
                                   │
                                   ▼
        model_pipeline  (yeni) ── binding 2 = skin dokusu, derinlik testi
                                    + arka yüz eleme
```

**Karar:** Pipeline'a push-constant/transform eklemiyoruz. Mevcut "CPU'da
dünya-uzayına pişir" yaklaşımını koruyoruz — kol/bacak dönüşünü CPU'da hesaplayıp
köşeleri yazıyoruz. Birkaç düzine parça için maliyet ihmal edilebilir, motor hafif kalır.

---

## 3. Veri yapıları (öneri)

### 3.1 Model tanımı (statik)
```rust
// Tek bir kutu parçası. Ölçüler "blok birimi" (1.0 = 1 blok).
pub struct Cuboid {
    pub offset: [f32; 3], // parçanın yerel orijini (pivot'a göre kutunun min köşesi)
    pub size:   [f32; 3], // kutunun boyutu
    pub pivot:  [f32; 3], // dönüş ekseni noktası (yerel, modele göre)
    pub uv:     [f32; 4], // skin atlasında (u0,v0,u1,v1) — standart 0..1
    pub part:   BodyPart, // animasyon bağlama (Head, Torso, ArmL, LegR, ...)
}

pub struct ModelDef {
    pub parts: Vec<Cuboid>,
    pub eye_height: f32,   // 1. şahıs kamera bu parçanın hizasında
    pub hide_in_fp: &'static [BodyPart], // 1. şahısta gizlenecek parçalar (Head vb.)
}

#[derive(Clone, Copy, PartialEq)]
pub enum BodyPart { Head, Torso, ArmL, ArmR, LegL, LegR, Custom(u8) }
```
- `ModelDef`'ler `entities.rs` (veya yeni `models.rs`) içinde sabit tablolar olarak;
  `Echo`, `AbyssalSnare`, `CursedTaint`, `Player` için birer tane.
- Snare/Taint daha basit (1–2 kutu); Echo ve Player tam gövde.

### 3.2 Çalışma-zamanı durumu (animasyon)
Mevcut `Entity` zaten `anim: f32` taşıyor. Eklenecekler:
```rust
// Entity'ye:
pub body_yaw: f32,   // gövdenin baktığı yön (hareket yönüne yumuşak döner)
pub move_phase: f32, // yürüyüş döngüsü fazı (hız * dt ile ilerler)

// PlayerState / app.rs'e:
body_yaw: f32,       // gövde yaw'ı — bakış yaw/pitch'inden AYRI
move_phase: f32,
attack_swing: f32,   // sol-tık vuruşunda 1.0'a set, zamanla düşer
camera_mode: CameraMode,
```

### 3.3 Kamera modu
```rust
#[derive(Clone, Copy, PartialEq)]
pub enum CameraMode {
    FirstPerson,      // sadece göz (mevcut), gövde çizilmez
    FirstPersonBody,  // gövde çizilir, KAFA gizli (omuz/kol/bacak görünür)
    ThirdPerson,      // kamera geri çekilir, tam model görünür
}
```

---

## 4. Skin (model dokusu) düzeni

- Bloklardan **ayrı** bir doku: `textures/models.png` (örn. 256×256).
- Her `ModelDef` parçası bu dokuda bir dikdörtgen UV bölgesine bakar (`Cuboid.uv`).
- Minecraft tarzı "kutu açılımı" (her kutunun 6 yüzü için ayrı UV) **gerekli değil**
  başta; ilk sürümde her kutuya tek/iki bölge yeter. İleride yüz-başı UV'ye geçilebilir.
- Işık blok atlası şemasına bağlı **değil**; model fragment shader'ı dokuyu doğrudan
  standart UV ile örnekler.

---

## 5. Renderer değişiklikleri (en kritik bölüm)

### 5.1 Descriptor — yeni set YOK, tek binding ekle
Mevcut descriptor set layout'a **`binding 2` = combined image sampler (skin)** ekle:
- Layout + descriptor pool boyutları + descriptor write güncellenir.
- Skin dokusu init'te bir kez yüklenir (image/view/sampler — `vulkan/helpers.rs`'teki
  `create_image` / `copy_buffer_to_image` / `transition_image_layout` zaten var).
- **Avantaj:** Ayrı descriptor set yönetmeye gerek yok; model pipeline aynı pipeline
  layout'u kullanır, sadece `binding 2`'yi örnekler.

### 5.2 Shaderlar — `model.vert` / `model.frag`
- `model.vert`: `gl_Position = proj * view * vec4(inPosition,1)` (model = identity;
  CPU dünya-uzayına pişiriyor). `light`'ı mevcut `shader.vert` gibi sl/tl'ye çöz.
- `model.frag`: `texture(skinSampler /*binding 2*/, fragTexCoord)` — `/100` şeması YOK,
  standart UV. Aynı sun/torch aydınlatması + sis. `alpha < 0.1 → discard`.
- glsl → `.spv` derle (mevcut shader'lar gibi repoya ekle).

### 5.3 Pipeline — `model_pipeline`
- `opaque_pipeline` durumunu klonla; farkları:
  - shader modülleri `model.vert/frag`,
  - **derinlik testi açık** (dünyayla doğru sıralama),
  - **arka yüz eleme açık** (kutular katı; billboard'daki çift-taraflıya gerek yok —
    doğru sarma yönüyle çiz).
- Aynı `pipeline_layout` (binding 2 eklendiği için skin erişebilir).

### 5.4 CPU mesh üreticisi — `build_model_mesh`
`build_entities_mesh`'in yerini alır/genişletir. Her varlık + (gerekirse) oyuncu için:
```
for part in model.parts:
    if fp_mode and part in model.hide_in_fp: skip
    açı = animasyon_açısı(part, move_phase, attack_swing)   # bkz. §7
    for köşe in kutunun_8_köşesi(part):
        p = köşe etrafında pivot'a göre 'açı' kadar döndür   # yerel
        p = body_yaw kadar Z ekseninde döndür                # gövde yönü
        p = p + entity_pos                                   # dünya konumu
        vertex.pos = p; vertex.tex_coord = part.uv'den; vertex.light = örnekle
    6 yüzü (doğru sarma) indices'e ekle
```
- **Döndürme yardımcısı:** bir noktayı `pivot` etrafında, bir eksende `açı` kadar
  döndür (basit 3×3). `push_quad`'ı koru, ama tek-taraflı + doğru sarma için yüz
  bazlı bir `push_face` ekle.
- Işık: model merkezindeki blok hücresinden `get_sunlight/get_torchlight` (şimdiki gibi).

---

## 6. Oyuncu gövdesi + kamera modları (istek 2 & 3)

### 6.1 Gövde yaw'ı ↔ kafa bakışı ayrımı
- Bugün tek `yaw/pitch` var (kamera). Ekle: `body_yaw`.
- Oyuncu hareket ederken `body_yaw` hareket yönüne **yumuşak** döner (lerp); dururken
  bakış yaw'ına yaklaşır. Kafa parçası bakış yaw/pitch'ine göre çizilir.

### 6.2 FirstPersonBody (1. şahıs gövde)
- Oyuncu modelini her kare çiz, ama `hide_in_fp = [Head]` → kafa çizilmez (kamerayı
  kapatmaz). Göz, `eye_height` hizasında kalır → aşağı bakınca **omuz/gövde/kol/bacak**
  görünür.
- Dikkat: Yakın kırpma düzlemi (near plane) gövdeyi kesmesin diye parçalar kameradan
  yeterince ileride/aşağıda konumlanmalı.

### 6.3 ThirdPerson (3. şahıs)
- Render kamerasını göz noktasından `-cam_front` yönünde geri kaydır (örn. 3–4 blok).
- **Kamera çarpışması:** göz→geri yönünde ışın at; ilk katı bloğa kadar mesafeyi kıs
  (duvardan içeri girmesin). `get_block_global` ile basit DDA.
- Tam model (kafa dahil) görünür.

### 6.4 Mod döngüsü
- Bir tuş (ör. `F5`) `FirstPerson → FirstPersonBody → ThirdPerson → ...` döndürür.
- Render UBO'sundaki `view` matrisi sadece 3. şahısta kaydırılmış kameradan kurulur;
  oyun mantığı/çarpışma hep gerçek `camera_pos`'tan (göz) işler.

---

## 7. Animasyon (prosedürel — iskelet yok)

- **Yürüyüş:** `move_phase += hız * dt`. Bacaklar/kollar zıt fazda salınır:
  `açı = sin(move_phase) * genlik`. Genlik hıza orantılı (durunca 0).
- **Boşta (idle):** çok hafif `sin(anim)` salınımı (nefes/uçuşma).
- **Saldırı:** sol-tıkta `attack_swing = 1.0`; her kare düşer; sağ kol
  `attack_swing` ile öne savrulur.
- Echo: Chase dash'leri sırasında daha sert/hızlı salınım; Taint: gövde yavaş döner
  (zaten süzülüyor); Snare: idle salınımı.
- Hepsi `build_model_mesh` içinde açıya çevrilir — ekstra sistem gerekmez.

---

## 8. Aşamalı yol haritası (derle-test tempona göre)

| # | Adım | Dosyalar | Çıktı / test |
|---|------|----------|--------------|
| 1 | **Render altyapısı** | `vulkan/*`, `shaders/model.*`, `app.rs` | Skin dokusu + binding 2 + `model_pipeline`. Test: tek sabit kutuyu skin'le çiz. |
| 2 | **Model tanım + builder** | `models.rs`(yeni)/`entities.rs`, `app.rs` | `ModelDef`, `build_model_mesh`. Test: **Echo'yu** kutu-modele çevir (billboard → gövdeli yaratık). |
| 3 | **Animasyon** | `build_model_mesh`, `entities.rs` | Yürüyüş/idle salınımı. Test: Echo yürürken bacak sallar. |
| 4 | **Snare + Taint modelleri** | `models.rs` | Test: üçü de kutu-model. |
| 5 | **Oyuncu modeli + body_yaw** | `app.rs`, `player.rs` | Gövde yaw ayrımı + model. Test: 3. şahıs geçici bakışla model görünür. |
| 6 | **FirstPersonBody** | `app.rs` | Kafa gizli, omuz/kol/bacak görünür. |
| 7 | **ThirdPerson + kamera çarpışması + F5** | `app.rs` | Mod döngüsü, duvara girmeyen 3. şahıs. |
| 8 | **Animasyon cilası** | hepsi | Saldırı, dash, ince ayar. |

**En riskli ve en değerli adım: 1.** Doku + descriptor + pipeline bir kez kurulunca
gerisi (tanım, animasyon, kamera) hızlı akar.

---

## 9. Açık kararlar / riskler

1. **Skin UV granülerliği:** Başta parça-başı tek UV (basit) mi, yüz-başı UV (Minecraft
   tarzı, daha güzel ama daha çok atlas işi) mi? → Öneri: parça-başı ile başla.
2. **Şeffaflık:** Modeller opak mı? Echo "yankı/hayalet" temalıysa yarı-şeffaf model
   pipeline'ı (transparent benzeri, derinlik yazımı kapalı) gerekebilir.
3. **Performans:** CPU-bake her kare; varlık sayısı (cap 12) + oyuncu için sorun yok.
   Çok artarsa adım sonrası GPU-instancing/transform'a geçilebilir (şimdilik gerekmez).
4. **Near-plane kırpma (1. şahıs gövde):** Parça konumları kamerayı kesmeyecek şekilde
   ayarlanmalı; gerekirse 1. şahısta ayrı bir küçük near-plane.
5. **glslc bağımlılığı:** Shader derleme aracı kurulu olmalı (mevcut `.spv`'ler zaten
   elle derlenmiş).
6. **Texture asset:** `models.png` skin dosyasını kim çiziyor? Geçici olarak düz renk /
   blok dokularından türetilmiş basit skin'le başlanabilir.

---

## 9.5 KESİNLEŞEN KARARLAR (uygulama)

- **UV: yüz-başı (per-face box unwrap)** — kalite için seçildi.
- **Oyuncu: standart Minecraft 64×64 skin düzeni** → hazır skin kullanılabilir.
- **Skin dokusu = descriptor `binding 3`** (mevcut: 0=UBO, 1=blok atlası, 2=font).
- **Shader'lar yazıldı + derlendi:** `shaders/model.vert/frag` → `model_vert.spv`/`model_frag.spv`
  (standart UV, blok-atlası /100 şeması yok; aydınlatma+sis dünya shader'ıyla aynı).
- **Placeholder dokular kondu** (build kırılmasın diye, `include_bytes!` gömülü):
  `textures/player.png` (64²), `echo.png` (64²), `snare.png` (64²), `taint.png` (32²).
- glslc: `VulkanSDK/1.4.350.0/Bin/glslc` (mevcut).

### Asset listesi (kullanıcı placeholder'ları gerçek sanatla değiştirir)
| Dosya | Boyut | Format | Not |
|---|---|---|---|
| `textures/player.png` | 64×64 | RGBA | **Standart MC skin** — hazır skin indir/düzenle. ŞİMDİ hazırlanabilir. |
| `textures/echo.png` | 64×64 | RGBA | Echo modeli kodlanırken **şablon** verilecek, üstüne boya. |
| `textures/snare.png` | 64×64 | RGBA | Şablon gelince. |
| `textures/taint.png` | 32×32 | RGBA | Şablon gelince (basit küp). |

Notlar: RGBA (alfa=saydamlık; Echo/göz için yarı-saydam olabilir). Boyut 2'nin katı.
Aynı yola koy — kod `include_bytes!` ile gömüyor; değiştirince yeniden derle.

## 10. Özet

- Yaklaşım: **kutu-modeller + CPU dünya-uzayı pişirme + prosedürel animasyon**.
- Tek gerçek renderer eklemesi: **skin dokusu (binding 2) + `model_pipeline` + `model.vert/frag`**.
- Oyuncu gövdesi = aynı model sistemi + **body_yaw ayrımı** + **kamera modu** (FP / FP-gövde / 3. şahıs).
- Sıra: önce altyapı (adım 1), Echo'da doğrula, sonra animasyon/diğer varlıklar/oyuncu/kamera.
