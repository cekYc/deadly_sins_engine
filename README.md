<div align="center">
  <h1>Project M - Voxel Engine</h1>
  <p><strong>Yüksek Performanslı, Vulkan Tabanlı Özel Voxel Oyun Motoru</strong></p>
  <p>
    <img src="https://img.shields.io/badge/Versiyon-Alpha_v0.1.8-blue.svg" alt="Versiyon" />
    <img src="https://img.shields.io/badge/Dil-Rust-orange.svg" alt="Rust" />
    <img src="https://img.shields.io/badge/API-Vulkan-red.svg" alt="Vulkan" />
  </p>
</div>

---

**Project M**, Rust ve Vulkan API kullanılarak baştan aşağı özel olarak (from scratch) geliştirilmiş, devasa ölçekli, yüksek performanslı ve modern bir Voxel oyun motorudur. Oyun, Minecraft benzeri blok inşası dinamiklerini *The Forest* tarzı zeki üretim sistemleri, gelişmiş fizik ve termodinamik motoru ile harmanlar.

## 🌟 Temel Özellikler

- 🧱 **Özel Vulkan Render Motoru:** Yüksek FPS ve asenkron Chunk örme sistemi (Rayon) ile pürüzsüz açık dünya deneyimi. Özel memory allocator'lar sayesinde minimum gecikme.
- 🎒 **Gelişmiş Etkileşimli Envanter ve Sandık Sistemi:** 30 slotluk gelişmiş ana envanter ve dünyaya yerleştirilebilen sandık (Chest) sistemleri. Tüm arayüz (SDF UI) doğrudan Fragment Shader üzerinden çizilir.
- 🛠️ **Zeki Üretim Sistemi (Crafting):** Hantal arayüzler yerine "üretim matı" mantığı ile çalışır. Koyduğunuz eşyalar anlık olarak analiz edilir ve üretebileceğiniz eşyalar anında hologram/ikon olarak belirir (Exact Match algoritması).
- ⛏️ **Aletler ve Madencilik (Progression):** Balta, Kazma ve Kılıç gibi aletlerin kullanımına duyarlı bloklar. Alet olmadan kırılan sert bloklardan materyal düşmemesi ve kazmayla taş kırınca "Kırık Taş" elde edilmesi gibi detaylı gelişim dinamikleri.
- 🌡️ **Termodinamik (Isı) Yayılımı:** Çevredeki bloklar ve yapılar üzerinden BFS algoritması ile hesaplanan dinamik ısı yayılımı ve simülasyonu.
- 🏗️ **Yapısal Bütünlük (Structural Integrity):** Blokların yerçekimine ve birbirlerine olan fiziksel bağlantılarına göre hesaplanan statik bina mekanikleri. Havada asılı kalan yapılar desteklenmezse yıkılabilir.

## 🚀 Son Güncellemeler (v0.1.8)

- **Sandık Sistemi:** Yeni depolama mekaniği. Arayüzü ile eşya saklayabilme ve kırıldığında eşyaların geri düşmesi.
- **Alet Optimizasyonları:** Aletlerin doğru madenlerde yüksek hız vermesi (Balta ile odun, Kazma ile taş vb.).
- **Çarpışma (Hitbox) Düzeltmeleri:** Yarım basamakların (Half-slab) ve dikey kalasların çarpışma ve saydamlık hataları çözüldü, zıplamadan üstlerine çıkabilme eklendi.

## 💻 Sistem Gereksinimleri

- **İşletim Sistemi:** Windows 10/11
- **Derleyici:** Rust (2024 Edition) ve Cargo
- **Grafik Kartı:** Vulkan desteğine sahip modern bir Ekran Kartı (NVIDIA, AMD, Intel Arc)
- **Ek Bileşenler:** Vulkan SDK (Eğer shader derlemesi veya geliştirme yapılacaksa)

## 🛠️ Kurulum ve Çalıştırma

Projeyi derlemek ve maksimum performansla oynamak için terminal veya komut satırından aşağıdaki komutu çalıştırın:

```bash
cargo run --release
```

*Not: Vulkan shader dosyalarının derlenebilmesi için sisteminizde `glslc` (Vulkan SDK) kurulu olmalıdır.*

## 🎮 Kontroller

| Tuş | Eylem |
| :--- | :--- |
| **W, A, S, D** | Karakter Hareketi |
| **Space** | Zıplama / Suda Yükselme |
| **Sol Shift** | Eğilme (Sneak) / Suda Alçalma |
| **Sol Tık** | Blok Kırma / Envanterdeki Yığınları Birleştirme |
| **Sağ Tık** | Blok Koyma / Envanterden 1 Adet Eşya Bırakma |
| **Fare Tekerleği**| Hotbar (Hızlı Erişim) slotları arasında geçiş |
| **E** | Envanteri Aç / Kapat |
| **ESC** | Menüyü Aç / Oyunu Duraklat |
| **V** | Noclip (Duvarlardan geçme) Modu Aç / Kapat |
| **F3** | Geliştirici (Debug) Menüsü Aç / Kapat |
