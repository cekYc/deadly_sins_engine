# Deadly Sins Engine (Vulkan Voxel Engine) - v0.6.0

Rust ve Vulkan API (`ash`) kullanılarak sıfırdan geliştirilmiş, devasa ölçekli, yüksek performanslı ve modern bir Voxel oyun motorudur.

## 🌟 Yeni Eklenen Özellikler (v0.6.0 - Işık & Optimizasyon Güncellemesi)
Motorumuz basit bir prototipten, gerçek bir oyun motoru altyapısına dönüşmüştür. Son güncellemeler ile devasa özellikler eklendi:

- **Asenkron Chunk Yükleme & Örme (Rayon):** Dünyadaki chunk'lar artık ana döngüyü bloklamadan, arka planda paralel işçiler (Rayon Thread Pool) ile üretilir ve mesh'leri örülür. Binlerce blok yürünse bile FPS düşüşü yaşanmaz.
- **Dinamik Işıklandırma (BFS Propagation):** 
  - Gerçek zamanlı Güneş Işığı (Sunlight) ve Meşale/Işık Taşı (Torchlight) yayılımı.
  - Işık kaynakları kırıldığında veya yeni bloklar konulduğunda ışık anında 3 boyutlu BFS algoritması ile dinamik olarak güncellenir.
  - Şeffaf bloklardan (Buz, Cam, Bitkiler, Su) ışık sızması desteği.
- **Ambient Occlusion (Çevresel Perdeleme):** Voxel köşelerindeki yumuşak gölgelendirmeler (Ambient Occlusion) Vertex Shader üzerinden donanımsal olarak hesaplanır.
- **Vulkan Memory Suballocation (Megabuffer):** Her chunk için ayrı Vulkan allocation açmak yerine, devasa bir Vertex/Index Megabuffer tahsis edilip içinden offsetler ile alt-tahsisler (Suballocation) yapılır. "Out of Device Memory" hataları tarihe karıştı!
- **Gelişmiş Biyom ve Dünya Üretimi (`terrain.rs`):**
  - Sıcaklık ve Nem (Temperature & Moisture) haritalarına göre devasa Çam ormanları, Huş bataklıkları veya kurak çöller oluşur.
  - Mağara sistemleri, Yeraltı Zenginlikleri (Kömür, Demir, Obsidyen), Dinamik Ağaç Geometrileri ve Göllerde Buzlanma mekanikleri aktiftir. Toplam **39 Farklı Blok** desteklenmektedir.
- **Physics Interpolation (Mikro-Titreme Çözümü):** Sabit zaman adımlı (Fixed Timestep) fizik motoru ile ekran yenileme hızı arasındaki uyumsuzluktan kaynaklanan mikro titremeler (Micro-Stuttering), `prev_camera_pos` kullanılarak Alpha Interpolation ile çözüldü. Yüksek Hz monitörlerde bile yağ gibi pürüzsüz kamera hareketi.
- **Akıllı Chunk İptali (Smart Neighbor Invalidation):** Sınır komşusu chunk'lar yüklendiğinde, sadece ilgili yüzeyleri yeniden örerek (Remesh) görsel yırtılmaları ve sınır karanlıklarını anında yok eden sistem eklendi.

## 🛠️ Sistem Gereksinimleri
- Rust (2024 Edition)
- Vulkan destekli bir Ekran Kartı (GPU)
- Vulkan SDK (Sadece Shader'ları `glslc` ile yeniden derlemek isterseniz)

## 🚀 Kurulum ve Çalıştırma
Projeyi derleyip maksimum performansla çalıştırmak için:
```bash
cargo run --release
```
*(Debug modunda (`cargo run`) çok fazla arka plan işlemi çalıştığı için FPS düşük olabilir, her zaman `--release` kullanılması tavsiye edilir).*

## 🎮 Kontroller
- **W, A, S, D:** Hareket Etme
- **Space:** Zıplama / Suda Yükselme
- **Sol Shift:** Eğilme (Sneak) / Aşağı İnme
- **Sol Tık:** Blok Kırma
- **Sağ Tık:** Blok Koyma (Fare tekerleği ile seçilen blok)
- **Fare Tekerleği:** Envanterdeki tüm bloklar (1'den 39'a kadar) arasında geçiş.
- **V Tuşu:** Noclip (Duvarlardan geçme) Modu Aç/Kapat

## 📂 Dünyayı Kaydetme
Oyun kapatılırken (Pencere çarpısına basıldığında) dünya üzerinde yaptığınız tüm değişiklikler otomatik olarak `save_data.bin` dosyasına diske kaydedilir ve bir sonraki açılışta kalınan yerden yüklenir.

## ⚙️ Shader Güncelleme
Eğer `src/shaders/` altındaki kodlarda değişiklik yaparsanız (`ui.frag`, `shader.frag` vb.), bu kodları Vulkan'ın anlayacağı SPIR-V formatına derlemeniz gerekir:
```bash
glslc src/shaders/shader.vert -o src/shaders/vert.spv
glslc src/shaders/shader.frag -o src/shaders/frag.spv
glslc src/shaders/ui.frag -o src/shaders/ui_frag.spv
```
