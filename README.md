# Deadly Sins Engine (Vulkan Voxel Engine) - v0.8.0

Rust ve Vulkan API (`ash`) kullanılarak sıfırdan geliştirilmiş, devasa ölçekli, yüksek performanslı ve modern bir Voxel oyun motorudur.

## 🌟 Yeni Eklenen Özellikler (v0.8.0 - Audio, Atlas & UI Güncellemesi)
Motorumuz basit bir prototipten, gerçek bir hayatta kalma oyun motoru altyapısına dönüşmüştür. Son güncellemeler ile devasa özellikler eklendi:

- **Ses Motoru (Rodio):** Blok kırma sesleri ve arka plan müzikleri entegre edildi.
- **Texture Atlas (Doku Haritası):** Performansı artırmak için ayrı ayrı görseller yerine, tüm blok dokularının tek bir `block.png` (Atlas) üzerinden okunması sağlandı.
- **Gelişmiş Culling & Şeffaf Bloklar:** Backface Culling aktif edildi. Cam, Buz, Yaprak ve Su gibi blokların iç içe geçme/çizim hataları Greedy Meshing algoritmalarıyla düzeltildi.
- **Termodinamik ve Isı (BFS Propagation):** 
  - Tıpkı ışıklar gibi Isı da 3 boyutlu bir alanda yayılır. Meşaleler ortamı ısıtır.
  - Vücut ısısı ortam sıcaklığına uyum sağlar. Sıcaklıklar biyomlara ve derinliğe göre otomatik ayarlanır.
  - **Hipotermi (Donma):** Vücut sıcaklığı 32.0°C'nin altına düşerse oyuncu donarak hasar alır.
  - **Hipertermi (Isı Çarpması):** Vücut sıcaklığı 41.0°C'nin üzerine çıkarsa lav veya güneş yanığından hasar alınır.
- **Dinamik Işıklandırma (BFS Propagation):** Gerçek zamanlı Güneş Işığı (Sunlight) ve Meşale/Işık Taşı (Torchlight) yayılımı. Şeffaf bloklardan ışık sızması desteği.
- **Gelişmiş Arayüz (SDF UI):** Vulkan Shader üzerinden matematiksel (Procedural SDF) olarak çizilen Kalp (Can), Baloncuk (Oksijen) ve dinamik renkli **Termometre (Isı)** barları. Resim kullanılmadan pürüzsüz arayüz!
- **32-Bit Voxel Mimarisi:** Dünyadaki chunk'lar `[u32; 4096]` mimarisine geçirilerek her bir bloğun "Isı" (Heat) değeri tutması sağlandı.
- **Yapısal Bütünlük ve Statik Fiziği (Structural Integrity):** Altı boşaltılan veya yeterince desteklenmeyen yapılar (dağlar, çatılar vb.) havada asılı kalmaz, kırılarak yığınlar (Collapse Group) halinde aşağı çöker.
- **Asenkron Chunk Yükleme & Örme (Rayon):** Dünyadaki chunk'lar artık ana döngüyü bloklamadan, arka planda paralel işçiler ile üretilir.
- **Vulkan Memory Suballocation (Megabuffer):** Dev Vertex/Index Megabuffer tahsis edilip içinden offsetler ile alt-tahsisler yapılır. Out of memory hataları yaşanmaz.
- **Hata Düzeltmeleri (Bug Fixes):** Dünyayı diskten yüklerken termodinamik/ısı verisinin sıfırlanmasına ve oyuncunun donmasına sebep olan güneş ışığı hesaplama (Bitwise Mask) hatası düzeltildi. Dünya kayıtları artık tüm katmanları kusursuz saklar.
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
