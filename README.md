# Project M - Alpha v0.1.6

Rust ve Vulkan API (`ash`) kullanılarak sıfırdan geliştirilmiş, devasa ölçekli, yüksek performanslı ve modern bir Voxel oyun motorudur.

## 🌟 Yeni Eklenen Özellikler (v0.1.6 - Audio, Atlas & UI Güncellemesi)
Motorumuz basit bir prototipten, gerçek bir hayatta kalma oyun motoru altyapısına dönüşmüştür. Son güncellemeler ile devasa özellikler eklendi:

- **Oyun Menüleri ve Dünya Sistemi:** Gelişmiş "Ana Menü", "Dünyalar" (World Select), "Yeni Dünya Oluştur" ve "Oyunu Duraklat" (Pause Menu) arayüzleri eklendi. Dünyalar artık farklı dosyalarda (.bin, .meta, .player) ayrı ayrı tutuluyor.
- **Yaratıcılık Modu (Creative Mode):** Uçma yeteneği (Noclip) aktif, hasar alma kapatıldı, açlık/oksijen barı gizlendi, her şeye tek tıkla anında kırma özelliği eklendi.
- **Font Rendering (Metin Çizimi):** Vulkan üzerinden UV tabanlı metin çizim sistemi (Text Pipeline) yazıldı. Tüm arayüz ve menüler bu sistemle çalışıyor.
- **Gelişmiş Arayüz (SDF UI):** Vulkan Shader üzerinden matematiksel (Procedural SDF) olarak çizilen Kalp (Can), Baloncuk (Oksijen) ve dinamik renkli **Termometre (Isı)** barları.
- **Oyuncu Kayıt Sistemi:** Mevcut can, açlık, ısı, envanter, haritadaki pozisyon, oyun modu ve bakış açıları dünya özelinde `.player` dosyasına otomatik kaydedilir.
- **Yapısal Bütünlük ve Statik Fiziği (Structural Integrity):** Altı boşaltılan veya yeterince desteklenmeyen yapılar havada asılı kalmaz, kırılarak yığınlar (Collapse Group) halinde aşağı çöker.
- **Ses Motoru (Rodio):** Blok kırma sesleri ve arka plan müzikleri entegre edildi.
- **Texture Atlas (Doku Haritası):** Performans artırmak için tek bir `block.png` (Atlas) üzerinden okunması sağlandı.
- **Gelişmiş Culling & Şeffaf Bloklar:** Backface Culling aktif. Cam, Buz, Yaprak gibi blokların iç içe geçme hataları Greedy Meshing algoritmalarıyla düzeltildi.
- **Termodinamik ve Isı (BFS Propagation):** Işık gibi ısı da yayılır, hipertermi ve hipotermi durumlarında hasar mekanikleri bulunur.
- **Asenkron Chunk Yükleme & Örme (Rayon):** Paralel işçiler ile ana döngüyü bloklamadan chunk üretilir.
- **Vulkan Memory Suballocation (Megabuffer):** Dev Vertex/Index buffer içinde offsetler ile alt-tahsisler yapılarak Out of memory engellendi.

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

### v0.1.6 Geli�tirmeleri:
- **Yeni D�nya �retimi & Seed Sistemi:** Harita olu�umu dinamikle�tirilerek ma�aralar, ��ller ve karl� biyomlar eklendi. Her d�nya benzersiz bir Seed ile �retiliyor.
- **Ak�ll� Do�ma Sistemi:** Yeni d�nyalarda karakterin yery�z�ndeki g�venli blo�un merkezine (Hitbox hatas� giderilerek) inmesi sa�land�.
- **Y�kleme Ekran�:** D�nyalar aras� ge�i�te 200 Mesh'lik y�kleme e�i�i getirilerek eski d�nyalar�n ekranda yan�p s�nmesi (GPU temizli�i ile birlikte) d�zeltildi.
- **Noclip Sabitlemesi:** D�nyalar aras� ge�i�lerde eski noclip kay�tlar�n�n yenileri bozmas� engellendi.
- Bounding Box ve Yery�z� Aramas�ndaki (Z Ekseni) hatalar giderilerek karakterin yeralt�na veya da�lar�n i�ine (Hitbox s�k��mas�) do�mas� sorunu %100 ��z�ld�.
- D�nya y�kleme e�i�i 200 Mesh'e ��kar�larak y�kleme ekran� (Loading Screen) ge�i�i d�zeltildi ve eski chunk'lar�n ekranda titre�me hatas� giderildi.
- Noclip modunun yeni d�nyalara ta��nmas� ve save esnas�nda kapat�labilmesi eklendi.
