# Project M - Sürüm Notları (Changelog)

Bu dosya, oyun motoruna eklenen yeni özellikleri, düzeltilen hataları ve yapılan sistem iyileştirmelerini kayıt altında tutar.

---

## [v0.1.6] - 2026-06-03

### Yeni Eklenen Özellikler (New Features)
* **Yenilenmiş Dünya Üretimi (World Gen Overhaul):** Dünya oluşumu Minecraft tarzına daha yakın, dinamik ve mantıklı bir hale getirildi. Artık tepeler, mağaralar, çöller, ormanlar ve karlı biyomlar çok daha doğal bir şekilde oluşuyor.
* **Seed (Tohum) Mekaniği:** Artık her oluşturulan yeni dünya tamamen eşsiz bir rastgele Seed ile yaratılıyor. Kaydedilen dünya `dünyam.meta` dosyasında kendi seed değerini tutuyor, böylece oyun her açıldığında aynı yapı korunuyor.
* **Akıllı Doğma Sistemi (Safe Spawn):** Yeni bir dünyaya ilk defa girildiğinde, oyun otomatik olarak merkezdeki (0,0) yeryüzü yüksekliğini hesaplayıp oyuncuyu gökyüzünden çimlerin veya dağların üstüne güvenli bir şekilde indiriyor.
* **Yükleme Ekranı Sistemi:** Oyun menüden dünyaya geçerken "Oynanıyor" durumuna atlamadan önce `200` Mesh'lik (3D Obje) bir yükleme eşiği bekliyor ve bu esnada "Dunya Yukleniyor..." yazısını göstererek yumuşak bir geçiş sağlııyor.

### Düzeltilen Hatalar (Bug Fixes)
* **Karakterin Taşların İçine Doğması (Hitbox Sıkışması):** Yeni eklenen yeryüzü arama sisteminde karakterin çarpışma kutusu (hitbox) köşelere takılıp taşların içine sıkışıyordu. Başlangıç koordinatları `0.5, 0.5` blok merkezine kaydırılarak kusursuz iniş sağlandı.
* **Eski Dünyanın Titremesi (Flickering):** Dünyalar arası geçiş yapılırken veya yeni dünya yüklenirken bir önceki dünyanın kalıntılarının 1 salise ekranda yanıp sönmesi sorunu, `cached_opaque_index_count` sayıları sıfırlanarak giderildi.
* **Noclip Aktarım Hatası:** Yaratıcılık veya hile modundan Hayatta Kalma (Survival) moduna geçildiğinde eski kayıtların Noclip (duvardan geçme) ayarının bellekte kalması engellendi.

### Sistem İyileştirmeleri
* **GPU Bellek Temizliği (Allocator):** Megabuffer allocator yapısına `.reset()` fonksiyonu eklenerek menüye dönüldüğünde devasa GPU belleğinin (VRAM) başarıyla temizlenmesi sağlandı.

---

## [v0.1.5] - Alpha (İlk Kayıtlı Sürüm)

### Eklenen Özellikler
* **Voxel Tabanlı Dünya Üretimi:** Kademeli dünya üretimi, temel blok tipleri (Toprak, Taş, Çim vb.).
* **Ana Menü Sistemi:** "Tek Oyunculu", "Ayarlar" ve "Çıkış" butonlarından oluşan dinamik yazı tabanlı Kullanıcı Arayüzü (UI).
* **Dünya Seçim Ekranı:** Birden fazla dünyayı listeleme, silme ve yenisini oluşturma özelliği.
* **Temel Fizik ve Çarpışma:** Voxel dünyasıyla AABB tabanlı çarpışma tespiti, yerçekimi ve zıplama mekanikleri.
* **Işıklandırma Motoru (Lighting Engine):** Güneş ışığı (Sunlight) tabanlı voxel ışık yayılım sistemi.
* **Envanter ve Blok Etkileşimi:** Sol tık ile blok kırma, sağ tık ile blok yerleştirme mekanikleri ve seçilebilir hotbar tasarımı.
