# Project M - Alpha v0.1.7

Rust ve Vulkan API (sh) kullanılarak sıfırdan geliştirilmiş, devasa ölçekli, yüksek performanslı ve modern bir Voxel oyun motorudur.

## 🔥 Yeni Eklenen Özellikler (v0.1.7 - Envanter & The Forest Tipi Crafting)
Motorumuz artık gerçek bir hayatta kalma sistemine sahip!

- **Gelişmiş Devasa Envanter:** Ana envanter kapasitesi genişletildi. Sağda ve solda olmak üzere 15'er slotluk (toplam 30) bir panel, dinamik olarak ui.frag üzerinden renderlanmaktadır.
- **Dinamik Üretim Matı (Crafting):** Artık hantal ve sabit üretim butonları yok! Matın üzerine bıraktığınız materyalleri anlık analiz eden sistem sayesinde, The Forest'ta olduğu gibi koyduğunuz eşyalara göre anında üretim seçenekleri (ikonları) belirir. Üretim kısayolları ve tam eşleşme (Exact Match) mekanikleriyle pürüzsüz bir deneyim sunulur.
- **Eşya Miktarı ve Yığın Sistemi (Stacking):** Envanterdeki tüm eşyalar artık altlarında sayılar barındırıyor (Text Rendering Pipeline). Aynı türdeki eşyaları üst üste bırakarak yığın yapabilir (maksimum 128), sağ tık ile yığınları bölerek matın üstüne birer birer bırakabilirsiniz.
- **Eşya Simüle Sistemi (Flat Rendering):** Yeni eklenen Kılıç, Çubuk, Halat gibi materyaller 3D bloklar yerine 2D objeler (Flat) gibi şık ikonlar şeklinde ele alınabiliyor ve envanterde renderlanabiliyor.
- **Yeni Materyaller:** Yapraklardan Çubuk, çimenlerden Bitki Halatı, çakıldan Çakmak Taşı gibi materyaller toplanarak Çakmak Taşı Kılıcı oluşturulabilmektedir.

## 🌟 Önceki Özellikler (v0.1.6 ve öncesi)
- Oyun Menüleri ve Dünya Sistemi
- Yaratıcılık Modu (Creative Mode)
- Font Rendering (Metin Çizimi)
- Gelişmiş Arayüz (SDF UI) (Isı, Oksijen, Can Barları)
- Oyuncu Kayıt Sistemi
- Yapısal Bütünlük ve Statik Fiziği (Structural Integrity)
- Ses Motoru (Rodio)
- Texture Atlas (Doku Haritası)
- Gelişmiş Culling & Şeffaf Bloklar
- Termodinamik ve Isı (BFS Propagation)
- Asenkron Chunk Yükleme & Örme (Rayon)
- Vulkan Memory Suballocation (Megabuffer)

## 💻 Sistem Gereksinimleri
- Rust (2024 Edition)
- Vulkan destekli bir Ekran Kartı (GPU)

## 🚀 Kurulum ve Çalıştırma
Projeyi derleyip maksimum performansla çalıştırmak için:
`ash
cargo run --release
`

## 🎮 Kontroller
- **W, A, S, D:** Hareket Etme
- **Space:** Zıplama / Suda Yükselme
- **Sol Shift:** Eğilme (Sneak) / Aşağı İnme
- **Sol Tık:** Blok Kırma / Envanter Yığını Birleştirme
- **Sağ Tık:** Blok Koyma / Envanterden 1 Adet Eşya Bırakma
- **Fare Tekerleği:** Envanterdeki Hotbar slotları arasında geçiş.
- **E Tuşu:** Gelişmiş Envanteri Aç/Kapat
- **V Tuşu:** Noclip (Duvarlardan geçme) Modu Aç/Kapat
