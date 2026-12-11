# Kitapçık Baskı Kılavuzu (A4'e 2×A5 tel dikiş)

Bu programın iki yüzü vardır: pencereli program **`kitapcik-gui`** (önerilen)
ve komut satırı programı **`kitapcik-yazdir`**. İkisi de aynı işi yapar.

## 1. Mantık (2 dakikada anlayın)

- Her **A4 yaprak YATAY** kullanılır; **ön yüzüne 2, arka yüzüne 2** kaynak sayfa basılır.
- Yaprakları sırayla üst üste koyup **ortadan katlayınca A5 kitap** olur.
- Her yaprak 4 sayfa aldığı için toplam, 4'ün katına tamamlanır
  (eksik kalırsa sona boş sayfa eklenir — normaldir).
- 12 sayfalık örnek: `ÖN [12|1], ARKA [2|11], ÖN [10|3], ARKA [4|9], ÖN [8|5], ARKA [6|7]`

## 2. Pencereli programla baskı (önerilen)

Arayüz Adobe düzenindedir: üstte başlık ve **PDF Üret / Yazdır** düğmeleri,
solda simge rayı (**Kitapçık / Kaynak PDF / Kılavuz**), ortada gri tuval
üzerinde beyaz A4 sayfa önizlemesi, sağda ayar bölümleri (Belge, Sayfalar,
Düzen, Yazdırma), altta durum çubuğu.

1. Masaüstündeki **Kitapçık Yazdır** kısayoluna çift tıklayın.
2. Sağ panelde **Belge → PDF Seç…** ile girdiyi seçin (çıktı adı otomatik dolar).
   Yeni kitap seçince önizleme ve küçük resimler tamamen yenilenir; eski
   kitabın sayfaları ekranda kalmaz. Girdi yolunu elle yazıp Enter'a basmanız da yeterlidir.
3. **Sayfalar:** `Tümü / Tekler / Çiftler` dilimlerinden seçin ya da yazın
   (`1-40,45`, `1-40:tek`). Sol raydaki **Kaynak PDF** görünümünde gerçek sayfa
   küçük resimlerine tıklayarak da seçim yapabilirsiniz (mavi çerçeve + işaret = seçili).
   Görünüm 2–8 sütun × 1–4 satır ayarlanır; küçük resimler 24 dpi'dir.
4. **Kitapçık** görünümünde her A4 yüz, SOL ve SAĞ kutularına yerleştirilmiş
   **kaynak sayfaların gerçek görüntüsüyle** gösterilir; kırmızı kesikli çizgi kat yeridir.
   PDF'i seçer seçmez yüklenir, **PDF Üret'i beklemeniz gerekmez**.
   Alttaki hapdan yüzler arası gezinir, büyüteçten ölçeği ayarlarsınız.
   "Sayfa içerikleri" kutusunu kapatırsanız yalnızca sayfa numaraları görünür.
5. **Düzen**'de fasikül (0 = tek parça, yoksa 16/20/28/32), dış kenar ve orta
   payını ayarlayın. Orta pay negatif verilebilir; bu, kaynağın dış bleed'ini
   dengeleyip metni ortalar.
6. **Yazdırma**'dan yazıcıyı, çift taraflı yönünü, **Renkli / Siyah-beyaz**'ı
   ve kopyayı seçin. Siyah-beyazda baskı PDF'i gri kopyaya çevrilir
   (`<çıktı>-sb.pdf`, Ghostscript gerekir); böylece Manual_Duplex
   gibi sanal kuyruklardan bile renkli mürekkep kullanılmadan basılır.
7. Üstteki **Yazdır**'a (ya da paneldeki büyük düğmeye) basın. Ayarlar
   değiştiyse baskı PDF'i önce otomatik yeniden üretilir; durum çubuğu
   (yeşil = hazır, sarı = üretilecek) bunu gösterir.
8. Sürücü penceresinde: **A4 • Yatay • %100 / Gerçek boyut** olduğunu doğrulayın.
9. Çıktıları sırayla üst üste koyun → ortadan katlayın → sırttan 2 tel zımba.

## 3. Komut satırıyla baskı

```powershell
cd C:\kitapcik-yazdir
# Plan + görsel önizleme (PDF üretmez):
.\target\release\kitapcik-yazdir.exe --girdi kitap.pdf --sayfalar hepsi --onizleme
# Üretim:
.\target\release\kitapcik-yazdir.exe --girdi kitap.pdf --cikti kitap-kitapcik.pdf --sayfalar 1-40
# Kalın kitap (20'şer sayfalık desteler):
.\target\release\kitapcik-yazdir.exe --girdi kitap.pdf --cikti k.pdf --sayfalar hepsi --grup 20
# Kılavuz metni:
.\target\release\kitapcik-yazdir.exe --kilavuz
```

Tüm seçenekler: `--mod kitapcik|ikiup|duz`, `--grup`, `--kenar-boslugu-mm`,
`--orta-pay-mm`, `--kat-cizgisi`, `--kopya`, `--duplex kisa|uzun|tek-yuz`,
`--siyah-beyaz`, `--yazici "Ad"`, `--yazdir`, `--yazici-listele`.

## 4. Yazıcı ayarları (şart!)

| Ayar | Doğru değer | Yanlışsa ne olur |
|---|---|---|
| Kağıt | A4 | Başka boyutta sayfa taşar |
| Yön | Yatay | Dikeyde yarı sayfalar kesilir |
| Çift taraflı | **KISA kenardan çevir** | Arka yüzler ters gelir |
| Ölçek | **%100 / Gerçek boyut**, Sığdır kapalı | Sayfalar kayar, sıra bozulur |
| Kalite | 600 dpi | Metin için yeterlidir |

## 5. Manuel çift taraflı (otomatik duplex yoksa)

HP Ink Tank 310 gibi otomatik duplex ünitesi olmayan yazıcılarda:

1. Yazıcı olarak **Manual_Duplex**'i seçin, çift taraflıyı **Uzun kenar** yapın.
2. **Yazdır**'a basın: ön yüzler basılır, arka yüzler bekletilir.
3. Önler bitince desteyi **uzun kenardan** (kitap sayfası gibi) çevirip boş yüzü yazıcıya gelecek şekilde tepsiye koyun.
4. Bildirimdeki **Print backs**'e veya terminalde `manual-duplex release` komutuna basın.

İlk kullanımda 4 sayfalık test: `manual-duplex test`. Arkalar ters/karışık gelirse `manual-duplex config ROTATE_BACKS toggle` veya `manual-duplex config REVERSE_BACKS toggle`.

## 6. Sorun giderme

- **Sıra bozuk:** Ölçek %100 mü? Sığdır kapalı mı? Duplex KISA mı?
- **Sayfalar kaymış:** Kenar/orta payını büyütün (önce 4/6 mm).
- **Sonda boş sayfa:** Normaldir (4'ün katına tamamlanır).
- **Siyah-beyaz seçili ama renkli basıyor:** Siyah-beyazda program önce gri
  PDF üretir (`<çıktı>-sb.pdf`, Ghostscript ile) ve onu gönderir; sürücü
  seçeneği `ColorModel=KGray` ayrıca eklenir. Gri dosya oluşmuyorsa günlükte
  "UYARI: gri PDF üretilemedi" yazar — Ghostscript kurulu mu bakın
  (`gs --version`; Arch: `sudo pacman -S ghostscript`).
- **Önizleme eski kitabı gösteriyor:** Yeni PDF seçince önbellek temizlenir.
  Eski görüntü kalırsa Kaynak görünümündeki **Önbelleği temizle**'ye basın.
- **"İçerik çözülemedi":** PDF'i "Microsoft Print to PDF" ile yeniden kaydedip onu girdi yapın.
- **Yazıcı listesi boş:** Yazıcı kapalı/bağlantısız olabilir ya da CUPS'a eklenmemiştir; GUI'de Yenile'ye basın, "Nasıl eklerim?" yardımına bakın.
- **"No default destination" / "lp başarısız":** CUPS'ta tanımlı yazıcı yok veya varsayılan seçili değil. Tek yazıcı varsa program onu otomatik seçer; kontrol: `lpstat -p -d`, varsayılan: `lpoptions -d <ad>`.
- **HP USB yazıcı görünmüyor:** `sudo pacman -S hplip` kurup yazıcıyı sistem ayarlarından veya http://localhost:631 üzerinden ekleyin.
- **Parolalı PDF:** Desteklenmez; parolasını kaldırıp deneyin.

## 7. Terimler

- **İmpozisyon:** sayfaların katlanınca sıraya girmesi için dizilmesi.
- **Fasikül:** ayrı katlanıp üst üste konan deste (kalın kitaplarda).
- **Duplex:** çift taraflı baskı. **Kısa kenar:** A4 yatayda doğru çevirme yönü.
