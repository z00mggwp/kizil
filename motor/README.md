# Kızıl 0.4: iki motor, tek pencere

Siteleri önce kendi motorumuz **KızılFire** açar: HTML ve CSS okuyucusu, belge, yerleşim, çizim, ağ katmanı ve pencere Rust ile sıfırdan yazıldı. Onun açamadığı siteler aynı sekmede işletim sisteminin motoruyla açılır (Windows'ta Chromium tabanlı WebView2, macOS ve Linux'ta WebKit). Tek dosyadır, kurulum istemez.

Kendi yazmadığımız parçalar: JavaScript dili (`boa_engine`), yazı tipi okuma (`fontdb`, `ab_glyph`), resim açma (`image`, `resvg`), şifreleme (`rustls`), pencere açma (`winit`, `softbuffer`) ve sistem motorunun penceresi (`wry`).

## Hangi site hangi motorla açılır?

- **KızılFire:** haber, blog, vikipedi, belge sayfaları, forumlar, arama, paket ve kod siteleri, modern JavaScript kullanan siteler. Listede olmayan her site önce burada denenir.
- **Chromium / WebKit:** YouTube, WhatsApp Web, Instagram, Google, alışveriş, banka, e-Devlet gibi uygulama siteleri (`web.rs` içindeki liste) ve son çare olarak KızılFire'da açılamayan sayfa: WebGL, robot denetimi, boş kalan sayfa. Giriş sayfasında öteki motor yalnızca önerilir.

Seçim kendiliğindendir. Araç çubuğundaki düğme o an hangi motorun çalıştığını gösterir; basınca site öteki motorla açılır ve bu seçim hatırlanır. Ayarlar'dan her zaman tek motor da seçilebilir.

## KızılFire'da neler çalışır, neler çalışmaz

| Çalışır | Çalışmaz |
|---|---|
| Flex, grid, tablo, float, renk geçişi, gölge, SVG, web yazı tipleri, yapışkan başlık, sayfa içi kaydırma | Animasyonlu CSS, `:hover` |
| JavaScript: jQuery, React, Vue, Alpine ve Bootstrap denendi; modüller, gölge ağacı, Canvas 2D | WebGL, WebSocket, worker, sayfanın içinde iframe |
| Formlar, girişler, `fetch`, `localStorage`, `history` | Video, ses, dosya yükleme |
| Sekmeler, yan yana iki sayfa, gizli sekme, yer imleri, geçmiş, sayfada bulma, indirme | Uzantılar |

Sayfa KızılFire'da kullanılamıyorsa site sistem motoruna geçer; video gibi tek bir parça eksikse sayfa kalır, o parça istenince öteki motor önerilir ya da açılır.

## Güvenlik

- Yazdığımız kodda `unsafe` yasaktır (`#![forbid(unsafe_code)]`).
- Betikler süre, komut, bellek ve belge boyutu sınırıyla çalışır. Takılan betik yalnızca kendi sayfasında kapanır.
- Betik başka kaynağın yanıtını ancak o site izin verirse okur (CORS), HttpOnly çerezleri göremez, istek başlıklarına satır sonu sokamaz, kullanıcı dokunmadan yeni sekme açamaz. Sitenin betik kuralı (CSP) ve dosya bütünlüğü (`integrity`) uygulanır.
- Her sekme ayrı iş parçacığıdır. Bir sayfa motoru çökertirse yalnızca o sekme hata gösterir.
- KızılFire'da geçersiz sertifika hiçbir koşulda kabul edilmez. Önce HTTPS denenir; güvenli sayfa içinden şifresiz istek ya da form gönderilmez.
- Üçüncü taraf çerezi gönderilmez. KızılFire'ın çerezleri diske yazılmaz.
- İnternetteki bir sayfa bilgisayarındaki dosyalara, modeme ya da ev ağındaki cihazlara istek gönderemez.
- Site adları şifreli DNS ile sorulur; Windows ve Linux'ta sistem motoru da aynı DNS'i kullanır. 103 bin reklam ve izleme sunucusu engellenir. Windows'ta sistem motoruna ayrıca 21 bin reklam kuralı yüklenir.
- Linux'ta WebKit'in site süreçleri `bubblewrap` ile yalıtılır (sistem kullanıcı ad alanlarına izin veriyorsa).
- Program açıkken gelen bağlantılar yalnızca bu bilgisayardan ve `acik.txt` dosyasındaki, her açılışta değişen anahtarla kabul edilir.
- Sistem motorundaki sayfa programa yalnızca sınırlı birkaç ileti gönderebilir (adres, simge, kısayol, tam ekran, ses).
- Kayıtlı şifreler diskte şifreli durur; anahtarı işletim sisteminin şifre kasasındadır (Windows Kimlik Bilgileri Yöneticisi, macOS Anahtar Zinciri, Linux'ta Secret Service). Şifre yalnızca sen anahtar simgesine basınca ve yalnızca kaydedildiği adreste doldurulur.
- Gizli sekmeler ayrı çerez kabı ve ayrı ağ katmanı kullanır; geçmişe ve oturum kaydına yazılmaz. Son gizli sekme kapanınca çerezleri silinir. İndirilen dosyalar ve yer imleri kalır. macOS'ta gizli sekmelerin sistem motoru şifreli DNS'i ve reklam listesini kullanmaz.

**Bilmen gereken:** KızılFire yenidir, bağımsız bir güvenlik denetiminden geçmedi ve ayrı süreçte, korumalı alanda (sandbox) çalışmaz. Çok kötü niyetli bir sayfa programı kapatabilir; sekmeler sonraki açılışta geri gelir. Banka ve alışveriş siteleri bu yüzden sistem motoruyla açılır.

## Güncelleme

Program açıldıktan biraz sonra ve 6 saatte bir GitHub'daki son sürüme bakar (`api.github.com`; kimlik ya da çerez gönderilmez). Yeni sürüm varsa üstte "yüklemek ister misin?" diye sorar; onaylamadan hiçbir şey inmez. "Sonra" denirse menüde bekler. Ayarlar'dan kapatılabilir, "Şimdi denetle" ile elle de çalışır.

- **Windows:** "Yükle" denince yeni exe arka planda iner. Boyutu ve SHA-256 kodu GitHub'ın bildirdiğiyle aynı değilse silinir. Aynıysa programın yerine konur ve program yeniden açılınca gelir. Dosyanın adı değişmez, kısayollar bozulmaz. Yazma izni olmayan klasörde yalnızca haber verilir.
- **macOS ve Linux:** yalnızca haber verilir, menüden indirme sayfası açılır.

Yeni sürümün ilk açılışında kısa bir animasyon oynar; tıklayınca ya da tuşa basınca geçilir. Altında programın ve KızılFire'ın sürümü yazar; motorun sürümü `main.rs` içindeki `ENGINE` sabitidir ve elle yükseltilir.

Eski sürüme dönülmez. Yeni sürümde `Kizil-V.X.Y.Z-Windows.exe` adı ve `vX.Y.Z` etiketi korunmalı; güncelleme bunlara bakar. Dosyalar ayrıca imzalanmaz: güven, GitHub hesabına ve HTTPS bağlantısına dayanır.

## Derleme

    cargo build --release
    cargo test --release

Windows'ta MSVC araçları önerilir; exe tek başına çalışır. Pardus ve Debian'da önce `sudo apt install build-essential libgtk-3-dev libwebkit2gtk-4.1-dev libasound2-dev`; `linux/paketle.sh` .deb paketini hazırlar. Wayland oturumunda XWayland üzerinden çalışır.

Testlerin arasında bozuk ve kötü niyetli sayfalar, sonsuz döngülü ve bellek dolduran betikler, sahte sertifika, çerez ve kaynaklar arası istek kuralları da var.

## Veriler

Windows'ta `%LOCALAPPDATA%\Kizil-Motor`, Linux'ta `~/.local/share/Kizil-Motor`. Ayarlar, yer imleri ve geçmiş `kizil.json` dosyasında; kayıtlı girişler şifreli olarak `sifreler.bin` dosyasında; sistem motorunun oturumları `web` klasöründe. Gizli sekmelerin geçici klasörü `web-gizli` kapanışta silinir. Hatalar `hata.txt` dosyasına yazılır, hiçbir yere gönderilmez.

## Kod düzeni

| Dosya | İçerik |
|---|---|
| `html.rs`, `dom.rs` | HTML okuyucu ve belge ağacı |
| `css.rs`, `style.rs` | CSS okuyucu, seçiciler, stil hesabı |
| `layout.rs` | Blok, satır, flex, grid, tablo, float, konumlandırma |
| `paint.rs`, `text.rs` | Piksel çizimi ve yazı |
| `js.rs`, `assets/dom.js` | Betiklerin gördüğü belge, olay, zamanlayıcı ve ağ nesneleri |
| `net.rs` | HTTP, TLS, DNS, çerez, engelleyici |
| `page.rs` | Sekme işçisi: yükleme, form, tıklama, betik sırası |
| `web.rs`, `assets/web.js` | Sistem motoru |
| `update.rs`, `intro.rs` | Güncelleme ve yeni sürümün açılış animasyonu |
| `ui.rs`, `own.rs`, `store.rs` | Pencere, kendi sayfalarımız, kayıtlar |
| `vault.rs`, `assets/fill.js` | Kayıtlı şifreler ve giriş kutularını doldurma |
| `import.rs` | Başka tarayıcıdan yer imi, geçmiş ve sekme aktarma |
| `linux/` | Pardus/Debian paketi |
| `yama/` | Küçük değişiklikle kullanılan `boa_string` |

## Lisans

Kızıl **GPL-3.0** ile lisanslıdır (`LICENSE`). Copyright (C) 2026 Ozispro.

Kullanılan parçalar, reklam listeleri ve lisans metinleri `UCUNCU-TARAF-LISANSLARI.txt` dosyasında. Aynı metinler programın içinde de var.
