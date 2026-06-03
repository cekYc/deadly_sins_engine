# Project M - Sürüm Notları (Changelog)

Bu dosya, oyun motoruna eklenen yeni özellikleri, düzeltilen hataları ve yapılan sistem iyileştirmelerini kayıt altında tutar.

---

## [v0.1.6] - 2026-06-03

### Düzeltilen Hatalar (Bug Fixes)
* **Karakterin Taşların İçine Doğması (Hitbox Sıkışması):** Karakterin doğacağı Z yüksekliği doğru tespit edilmesine rağmen çarpışma kutusu (hitbox) yüzünden köşelere takılıp dağ veya taşların içine sıkışması sorunu, başlangıç X ve Y koordinatları `0.5` olarak kaydırılarak çözüldü.
* **Yükleme Ekranı ve Mesh Titremesi:** Yeni dünyaya girilirken veya dünyalar arası geçiş yapılırken bir önceki dünyanın dağlarının 1 salise ekranda yanıp sönmesi sorunu, `cached_opaque_index_count` sıfırlanarak giderildi.
* **Yükleme Süresi Geçişi:** Dünya yükleme ekranından "Oynanıyor" kısmına geçiş sınırı 150'den `200` Mesh'e çıkarıldı.
* **Noclip ve GameState Aktarımları:** Yaratıcılık (Creative) modundan Hayatta Kalma (Survival) moduna geçiş yapıldığında, eski oyun kayıtlarının Noclip (duvardan geçme) özelliğini bellekte tutarak yeni dünyayı bozması sorunu giderildi.

### Sistem İyileştirmeleri
* **GPU Bellek Tahsisi (Allocator):** Megabuffer allocator yapısına `.reset()` fonksiyonu eklenerek dünya geçişlerinde GPU belleğinin başarıyla serbest bırakılması sağlandı.

---

## [v0.1.5] - Alpha (İlk Kayıtlı Sürüm)

### Eklenen Özellikler
* **Voxel Tabanlı Dünya Üretimi:** Kademeli dünya üretimi, blok tipleri (Toprak, Taş, Çim vb.).
* **Ana Menü Sistemi:** "Tek Oyunculu", "Ayarlar" ve "Çıkış" butonlarından oluşan dinamik yazı tabanlı UI (Kullanıcı Arayüzü).
* **Dünya Seçim Ekranı:** Birden fazla dünyayı (`.bin` ve `.meta` dosyalarıyla) listeleme, silme ve yenisini oluşturma özelliği.
* **Temel Fizik ve Çarpışma:** Voxel dünyasıyla AABB tabanlı çarpışma tespiti, yerçekimi ve zıplama mekanikleri.
* **Işıklandırma Motoru (Lighting Engine):** Güneş ışığı (Sunlight) tabanlı voxel ışık yayılım sistemi.
* **Envanter ve Blok Koyma/Kırma:** Sol tık ile blok kırma, sağ tık ile blok yerleştirme mekanikleri ve hotbar seçimi.
