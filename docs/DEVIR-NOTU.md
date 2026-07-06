# DEVİR NOTU — Co-op durumu (LAN-only)

> Çok oyunculu artık **yalnızca LAN (aynı ağ)** ve **sunucusuz**. VPS/relay yok
> (kullanıcı istemedi). Kod diskte hazır, derleniyor, testler geçiyor.

## Co-op nasıl test edilir (iki AYRI makine, aynı ağ)
İki bilgisayar aynı Wi-Fi/router'a bağlı olmalı (aynı pencerede host+katıl OLMAZ):
1. **A (host):** dünyaya gir → **ESC → DUNYAYI PAYLAS (LAN)**. ESC ekranında
   "AYNI AGDAKI ARKADASIN ... YAZSIN:" altında A'nın **LAN IP'si** görünür (örn. 192.168.1.5).
2. **B (katılan):** ana menü → **COK OYUNCU - KATIL** → A'nın IP'sini yaz → **ENTER**.
3. İkisi birbirini (avatar), aynı yaratıkları ve inşa edileni görmeli.
- Dev tuşları: F9=host, F10=127.0.0.1'e katıl (yalnızca ağ katmanı denemesi için).

## Çalışanlar (ağ katmanı testlerle doğrulandı)
- Host↔katıl el sıkışması (Welcome/Hello), blok koy/kır iki yönde senkron, kopuşta avatar silme.
- Katılınca host'un dünyasına girme (seed + değişen chunk'lar RLE ile kademeli aktarım).
- Yaratık (Echo/Snare/Taint), sohbet, oyuncu avatarları, düşen eşya senkronu.
- Host kendi LAN IP'sini PauseMenu'de gösterir → arkadaş bunu yazıp bağlanır.

## Sınır
- **Sadece aynı ağ.** İnternet üzerinden (farklı evler) oynamak için VPS/relay ya da
  port-forward gerekirdi; kullanıcı istemediği için kaldırıldı. Eski relay kodu git
  geçmişinde `6303674` commit'inde duruyor (ileride gerekirse geri alınabilir).

## Sıradaki adaylar
1. Yaratıklar en yakın oyuncuyu hedeflesin (şu an sadece host'u hedefliyor).
2. Avatar isim etiketi / yürüyüş animasyonu iyileştirme.
3. Büyük dünyada yalnızca değişen chunk'ları aktarma (şu an tüm yüklü chunk'lar).
