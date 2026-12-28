<div align="center">
  <img src="https://img.shields.io/badge/Versiyon-Alpha_v0.2.3-blue.svg?style=for-the-badge" alt="Versiyon" />
  <img src="https://img.shields.io/badge/Dil-Rust-orange.svg?style=for-the-badge" alt="Rust" />
  <img src="https://img.shields.io/badge/API-Vulkan-red.svg?style=for-the-badge" alt="Vulkan" />
  <img src="https://img.shields.io/badge/Lisans-GPL--3.0--or--later-green.svg?style=for-the-badge" alt="Lisans: GPL-3.0-or-later" />
  
  <h1>🌌 Project M - Voxel Engine</h1>
  <p><strong>Yüksek Performanslı, Vulkan Tabanlı Özel Voxel Oyun Motoru</strong></p>
</div>

---

## 📖 Proje Hakkında

**Project M**, Rust ve Vulkan API kullanılarak sıfırdan geliştirilmiş, yüksek performanslı ve modern bir Voxel oyun motorudur. Klasik blok inşa dinamiklerini; zeki üretim sistemleri, gelişmiş fizik, tarım, hayvancılık, co-op ağ desteği ve detaylı bir termodinamik motoru ile harmanlayarak eşsiz bir hayatta kalma ve inşa deneyimi sunmayı hedefler.

## ✨ Temel Özellikler

- 🚀 **Özel Vulkan Render Motoru & Voxel Dünyası:** Özel bellek yöneticileri ve asenkron Chunk örme sistemi (Rayon tabanlı) ile devasa, prosedürel olarak üretilen dünyalarda pürüzsüz açık dünya deneyimi.
- 🌐 **Co-op (LAN) Çok Oyunculu Mod:** Herhangi bir sunucu kurulumu gerektirmeden, dünyayı kuran oyuncunun doğrudan paylaştığı ağ üzerinden arkadaşlarınızla kesintisiz, tam senkronize (animasyon, üretim, eşya) bir deneyim yaşayın.
- ⚔️ **Varlıklar (Entities) ve Savaş:** 3D kutu-modelli düşman varlıklar (The Echo, Abyssal Snare, The Cursed Taint), detaylı hitboxlar ve savaş mekanikleri. Zırh sistemi, dayanıklılık, hasar emilimi ve örs ile tamir mekanikleri.
- 🌾 **Tarım, Hayvancılık ve Mevsimler:** Dinamik mevsim döngüsüne entegre tarım (çapa, su tahliyesi, ıslaklık, buğday, patates, domates). Dört ayaklı, üreyebilen pasif hayvanlar (İnek, Koyun, Domuz, Tavuk) ve kapsamlı bir açlık/beslenme sistemi.
- 🔥 **Termodinamik (Isı) ve İleri Metalürji:** Dinamik ısı yayılımı, yakıt türüne ve ateş sıcaklığına göre kaliteli/kalitesiz fırınlama işlemleri. İşlenen materyallerden üretilen eşyaların başlangıç dayanıklılığının, fırın ustalığına bağlı olması.
- 🎒 **Modern Envanter & Üretim:** Yuvarlatılmış panelli, ipuçlu, izometrik ikonlu envanter penceresi (zırh, oyuncu durumu, üretim matı, 3×10 çanta, hotbar). Yaratıcı modda sekmeli eşya kataloğu, Türkçe arama, kaydırma ve çöp kutusu. Shift + tık ile hızlı taşıma, "Üretim matı" tabanlı Exact Match üretim sistemi.
- 🌍 **Yeni Dünya Üreticisi:** Kıtalar, okyanuslar, nehirler, sarp yamaçlı sıradağlar ve 20 biyom (çayır, orman, huş ormanı, tayga, karlı tundra, savan, çöl, bataklık, karlı zirveler, volkan, kızıl orman, dev mantar ormanı...). Birbirine bağlanan tünel ağları, büyük mağara salonları, yeraltı gölleri, en dipte lav denizi; derinliğe göre değişen cevher damarları ve yeni kayaçlar. Biyoma özgü 12 ağaç biçimi, çiçek tarlaları, kaktüsler.
- 💡 **Yeni Işık Motoru:** Yumuşak ışık ve köşe gölgesi, lav/ışık taşı/lambadan renkli ışık, gölgelere ve mağara ağızlarına sızan gün ışığı; her blok değişikliğinde doğru güncellenen ışık.
- 🧭 **Zengin Keşif:** Terk edilmiş evler, kuleler, tapınaklar, madenler ve yeraltı mağara şehirleri gibi prosedürel yapılar. Dürbün ve harita ile derinlemesine bir keşif hissi.

## 🚀 Son Güncellemeler (v0.2.3 - Tarım, Hayvancılık & Keşif Çağı)

- **Mevsimler ve Tarım:** Mevsim döngüsü ile ekinlerin büyüme hızları entegre edildi. Kürek, çapa ve kova dinamikleri eklendi.
- **Hayvancılık Sistemi:** Domuz, inek, koyun, tavuk modelleri; yapay zeka ile otlama, kaçış ve üreme mekanikleri getirildi.
- **Keşif ve Yapılar:** Volkan ve Dev Mantar Ormanları eklendi. Prosedürel yeryüzü/yeraltı yapıları ve ganimet sandıkları oyuna entegre edildi.
- **Genişletilmiş Açlık:** Çeşitli yiyecek türleri, fırın kalitesine göre besleyicilik ve geniş kapsamlı tokluk mekaniği sağlandı.

*(Daha eski sürümler için: Co-op Modu (v0.2.1), Isı Tabanlı Fırın (v0.2.2), Entity Sistemi (v0.2.0) güncellemelerine dair detaylar `CHANGELOG.md` dosyasında bulunabilir.)*

## 💻 Sistem Gereksinimleri

| Bileşen | Minimum / Önerilen Gereksinim |
| :--- | :--- |
| **İşletim Sistemi** | Windows 10 / 11 |
| **Derleyici** | Rust (2024 Edition) & Cargo |
| **Grafik Kartı** | Vulkan destekli modern GPU (NVIDIA, AMD, Intel Arc) |
| **Geliştirici Araçları** | Vulkan SDK (isteğe bağlı; yalnızca shader kaynaklarını değiştirecekseniz `glslc` için) |

## 🛠️ Kurulum ve Çalıştırma

Projeyi derlemek ve yüksek performansta deneyimlemek için terminalinizde aşağıdaki komutu çalıştırın:

```bash
cargo run --release
```

> **Not:** Derlenmiş shader dosyaları (`src/shaders/*.spv`) depoda hazır gelir; oyunu derlemek için Vulkan SDK gerekmez. Shader kaynaklarını (`.vert` / `.frag`) değiştirirseniz `.spv` dosyalarını [Vulkan SDK](https://vulkan.lunarg.com/sdk/home) içindeki `glslc` ile yeniden üretmeniz gerekir.

> **Co-op güvenliği:** Co-op modunda parola veya şifreleme yoktur ve host, katılan oyunculardan gelen verilerin bir kısmına güvenir. Dünyanızı yalnızca güvendiğiniz bir yerel ağda paylaşın; 25565 portunu internete açmayın.

## 🎮 Kontroller

| Tuş | Eylem |
| :--- | :--- |
| <kbd>W</kbd> <kbd>A</kbd> <kbd>S</kbd> <kbd>D</kbd> | Karakter Hareketi |
| <kbd>Space</kbd> | Zıplama / Suda Yükselme |
| <kbd>Left Shift</kbd> | Eğilme (Sneak) / Suda Alçalma |
| **Sol Tık** | Blok/Varlık Vurma, Eşya Birleştirme |
| **Sağ Tık** | Blok/Eşya Koyma, Dürbün Kullanımı, Etkileşim |
| **Fare Tekerleği**| Hotbar (Hızlı Erişim) slotları arasında geçiş; yaratıcı envanterde kataloğu kaydırır |
| <kbd>1</kbd>–<kbd>9</kbd>, <kbd>0</kbd> | Hotbar yuvası seç (envanter açıkken: fare altındaki eşyayı o yuvaya taşı) |
| <kbd>E</kbd> | Envanteri Aç / Kapat |
| **Shift + Sol Tık** (envanter) | Yığını hızlı taşı (hotbar ↔ çanta, sandık, fırın, zırh); üretim sonucunda hepsini üret |
| **Sağ Tık** (envanter) | Tek tek al / bırak (yaratıcı katalog: bir adet) |
| <kbd>↑</kbd> <kbd>↓</kbd> <kbd>Enter</kbd> <kbd>Delete</kbd> (dünya listesi) | Dünya seç, oyna, sil (silmeden önce onay sorulur); çift tık da açar |
| <kbd>Enter</kbd> (ölüm ekranı) | Yeniden doğ |
| <kbd>T</kbd> | Co-op Sohbetini Aç |
| <kbd>ESC</kbd> | Menüyü Aç / Oyunu Duraklat / Co-op Paylaş / Ayarlar |
| <kbd>V</kbd> | Noclip (Duvarlardan geçme) Modunu Aç / Kapat |
| <kbd>M</kbd> | Müziği Aç / Kapat |
| <kbd>F5</kbd> | Üçüncü Şahıs Kamerası |
| <kbd>F3</kbd> | Ekranda Ayrıntılı Performans Paneli (FPS, kare süresi, chunk, çizim, bellek) |

## ⚙️ Grafik ve Performans Ayarları

Ana menüden veya duraklatma menüsünden **AYARLAR** ile açılır (sol tık: `<` azalt / `>` artır, sağ tık: azalt, ok tuşları + ESC). Değerler `ayarlar.txt` dosyasına otomatik kaydedilir.

| Ayar | Açıklama |
| :--- | :--- |
| **Görüş Mesafesi** | Yatay chunk yarıçapı (2–24, dairesel). Sis, mesafeye göre otomatik ayarlanır. |
| **Dikey Mesafe** | Oyuncunun altında/üstünde çizilen chunk katmanı (2–12). |
| **Chunk Yükleme Hızı** | Arka planda aynı anda üretilen/örülen chunk sayısı (Düşük = en akıcı FPS). |
| **VSync** | Kapalıyken FPS ekran yenileme hızına kilitlenmez (IMMEDIATE / MAILBOX sunum modu). |
| **FPS Sınırı** | Sınırsız, 30, 60, 75, 120, 144, 165, 240. |
| **FPS Göstergesi** | Sol üstte renk kodlu FPS, kare süresi ve %1 düşük FPS. |
| **Görüş Açısı, Müzik, Efekt Sesi** | FOV (60–110°), müzik aç/kapat, efekt ses seviyesi. |
| **Fare Hassasiyeti** | Fareyle bakma hızı (%20–%300, varsayılan %100). |

## 🎨 Doku ve Ses Üretimi

Oyundaki blok, eşya ve varlık dokuları ile tüm sesler **sıfırdan, koddan** üretilir (yazı tipi atlası `textures/font.png` hariç). Değiştirip yeniden üretmek için depo kökünden:

```bash
python3 tools/assets/generate_textures.py
```

```bash
python3 tools/assets/generate_sounds.py
```

* Dokular: `textures/block.png` (16×16 hücre, 32 px; hücre numaraları `src/blocks.rs` ile aynı), `textures/models.png` (varlık/oyuncu yüzleri). Gereksinim: Python 3, numpy, Pillow.
* Sesler: `sounds/*.ogg` (her efektin birkaç varyasyonu + döngüye uygun ortam müziği). Gereksinim: Python 3, numpy, libvorbis destekli ffmpeg.

## 📄 Lisans

Copyright (C) 2026 cekYc

Bu program özgür yazılımdır: Free Software Foundation tarafından yayımlanan GNU Genel Kamu Lisansı'nın 3. sürümü veya (tercihinize göre) daha sonraki bir sürümü koşullarında yeniden dağıtabilir ve/veya değiştirebilirsiniz. Program, faydalı olması umuduyla ancak **hiçbir garanti verilmeden** dağıtılır. Tam metin için [`LICENSE`](LICENSE) dosyasına bakın.

---
<div align="center">
  <sub>Rust ile 🦀 sevgiyle geliştirildi.</sub>
</div>
