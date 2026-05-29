# Ceky Engine (Vulkan Voxel Engine)

Rust ve Vulkan API (`ash`) kullanılarak sıfırdan geliştirilmiş, yüksek performanslı ve modern bir Voxel oyun motorudur. 

## 🌟 Yeni Eklenen Özellikler
Motorumuz basit bir prototipten, gerçek bir oyun motoru altyapısına dönüşmüştür. Son güncellemeler ile eklenen özellikler:

- **Gelişmiş Çok Kanallı (Multi-threaded) Mimari:** Chunk üretimi ve Mesh (ağ) oluşturma işlemleri `rayon` ve `mpsc` kanalları kullanılarak arka planda asenkron olarak yapılır. Ana oyun döngüsü (Render Loop) hiçbir zaman takılmaz.
- **Fizik ve Çarpışma Sistemi:**
  - Karakter için AABB (Axis-Aligned Bounding Box) çarpışma testleri.
  - Yerçekimi, zıplama ve blokların üzerinde yürüme mekanikleri.
  - Suda yüzme (hareket yavaşlaması ve itme kuvveti).
  - Eğilme (Sneak) mekaniği (Shift tuşuna basıldığında blok kenarlarından düşmeme).
- **Saydamlık ve Su Sistemi:** Opaque (katı) ve Transparent (saydam) bloklar için iki ayrı Vulkan Render Pass oluşturulmuştur. Su ve Cam blokları arkasını gösterir.
- **Dinamik Işıklandırma (Shader Bazlı):**
  - **Gündüz/Gece Döngüsü:** Gökyüzü rengi zamanla değişir, Güneş objesi ufukta döner.
  - **Derinlik Gölgelendirmesi:** Yerin altına veya mağaralara inildikçe ortam zifiri karanlığa bürünür.
  - **Noktasal Işıklar:** Işık Taşı (Lightstone) gibi bloklar çevrelerine pürüzsüz (Per-Pixel) turuncu bir ışık yayar. Binlerce ışık kaynağı CPU'da optimizeli bir şekilde hesaplanıp sadece en yakın 16 tanesi GPU'ya yollanır.
- **Nişangah ve Hedefleme:**
  - Ortada dinamik bir nişangah (Crosshair).
  - Bakılan bloğun (Raycasting) etrafında siyah tel kafes (Wireframe) çizimi.
- **Noclip Modu:** Duvarların içinden geçme, serbest uçuş kamerası.
- **Terminal Gösterge Paneli (F3 Dashboard):** Oyun oynarken arka plandaki terminalde saniyede iki kez yenilenen FPS, CPU, RAM kullanımı, aktif chunk sayısı ve kamera koordinatlarını gösteren canlı bir panel.
- **Blok Seçimi:** Fare tekerleği (Scroll) ile 9 farklı blok arasında geçiş.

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
- **Fare Tekerleği:** Envanter blok seçimi (1: Çimen, 3: Taş, 6: Su, 8: Cam, 9: Işık Taşı vb.)
- **V Tuşu:** Noclip (Duvarlardan geçme) Modu Aç/Kapat
- **F3 Tuşu:** Gelişmiş Metrikler ve Gösterge Panelini Aç/Kapat (Terminalde görünür)

## 📂 Dünyayı Kaydetme
Oyun kapatılırken (Pencere çarpısına basıldığında) dünya üzerinde yaptığınız tüm değişiklikler otomatik olarak `save_data.bin` dosyasına diske kaydedilir ve bir sonraki açılışta kalınan yerden yüklenir.

## ⚙️ Shader Güncelleme
Eğer `src/shaders/` altındaki `.vert` veya `.frag` kodlarında değişiklik yaparsanız, bu kodları Vulkan'ın anlayacağı SPIR-V formatına derlemeniz gerekir:
```bash
glslc src/shaders/shader.vert -o src/shaders/vert.spv
glslc src/shaders/shader.frag -o src/shaders/frag.spv
```
