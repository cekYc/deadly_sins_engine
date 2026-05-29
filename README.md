# Ceky Engine (Vulkan Voxel Engine) - v0.5.0

Rust ve Vulkan API (`ash`) kullanılarak sıfırdan geliştirilmiş, yüksek performanslı ve modern bir Voxel oyun motorudur. 

## 🌟 Yeni Eklenen Özellikler (v0.5.0 - Flora & Fauna Güncellemesi)
Motorumuz basit bir prototipten, gerçek bir oyun motoru altyapısına dönüşmüştür. Son güncellemeler ile devasa özellikler eklendi:

- **39 Farklı Blok Desteği:** Taş, toprak, su gibi temel blokların yanı sıra Çamur, Kireçtaşı, Obsidyen, Fırın, Sandık, Kütükler, Yapraklar, Eğrelti Otu, Mantarlar ve Çalılar gibi toplam 39 adet benzersiz blok eklendi.
- **Gelişmiş Biyom ve Dünya Üretimi (`terrain.rs`):**
  - **Sıcaklık ve Nem (Temperature & Moisture) Haritaları:** Alanın sıcaklık ve nemine göre devasa Çam ormanları, Huş bataklıkları veya kurak çöller oluşur.
  - **Dinamik Ağaç Geometrisi:** Ağaçlar artık sadece doku olarak değil, şekil olarak da birbirinden ayrılır. Çam ağaçları devasa ve **konik (üçgen)** yapılıyken, Huş ağaçları ince uzun ve Meşeler ise standart kısa boyludur. Her ormanda diğer ağaç türleri de nadiren belirerek gerçekçilik hissini artırır.
  - **Yeraltı Zenginlikleri:** Kazı yaptıkça yatay Kireçtaşı katmanlarına, mağara duvarlarında beliren Kömür, Demir, Bakır ve derinlerde çıkan Obsidyen damarlarına denk gelirsiniz.
  - **Göllerde Buzlanma:** Yüksek rakımlı (Soğuk) bölgelerdeki suların yüzeyi (Z=64) buza (Ice) dönüşürken, alt kısımları sıvı kalır.
- **Akıllı Çarpışma (Collision) ve Fizik:**
  - Karakteriniz çimen, çalı, eğrelti otu, mantar gibi flora bloklarının içinden engele takılmadan geçebilir.
  - Suda yüzme (hareket yavaşlaması ve itme kuvveti) ile Eğilme (Sneak) mekanikleri de mevcuttur.
- **Kaydırılabilir (Scrolling) Dinamik Arayüz (UI):** Seçilebilir 39 blok olduğu için arayüzdeki Hotbar dinamik olarak sağa-sola kayar (Scroll) ve ortada her zaman seçili olan bloğunuzu gösterir.
- **Billboard (Çapraz Quad) Bitki Çizimi:** Çimen ve ot gibi detaylı bitkiler artık düz küpler olarak değil, oyuna uygun iki taraflı "X" çapraz uçaklarında (Billboard) yüksek performanslı olarak çizilir.
- **Alpha Testing (Saydamlık):** Tamamen saydam arka planlı dokular (Örn: Çalı veya Kurutma Askısı) Opaque pass üzerinde `discard` ile yüksek FPS değerlerinde çizilirken, yarı saydam Cam ve Su blokları Transparent pass ile en son çizilir.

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
- **F3 Tuşu:** Gelişmiş Metrikler ve Gösterge Panelini Aç/Kapat (Terminalde görünür)

## 📂 Dünyayı Kaydetme
Oyun kapatılırken (Pencere çarpısına basıldığında) dünya üzerinde yaptığınız tüm değişiklikler otomatik olarak `save_data.bin` dosyasına diske kaydedilir ve bir sonraki açılışta kalınan yerden yüklenir.

## ⚙️ Shader Güncelleme
Eğer `src/shaders/` altındaki kodlarda değişiklik yaparsanız (`ui.frag`, `shader.frag` vb.), bu kodları Vulkan'ın anlayacağı SPIR-V formatına derlemeniz gerekir:
```bash
glslc src/shaders/shader.vert -o src/shaders/vert.spv
glslc src/shaders/shader.frag -o src/shaders/frag.spv
glslc src/shaders/ui.frag -o src/shaders/ui_frag.spv
```
