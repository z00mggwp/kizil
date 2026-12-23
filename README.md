<p align="center"><img src="masaustu/assets/logo.svg" width="120" alt="Kızıl logosu"></p>

# Kızıl

Rust ile yazılmış, Yavaş, Eski Bilgisayarlar için ideal, yeni bilgisayarlar için ram performansı sağlayan tarayıcı. [v0.3.0 ve üstü sürümler için geçerli (v0.3.0 altı chromium tabanlı)]

**[İndir: bütün sürümler](../../releases)** · [Değişiklikler](CHANGELOG.md)

| Sürüm | Kimin için | Motor |
|---|---|---|
| **Kizil V.0.3.x** ([kaynak: `motor/`](motor)) | Okuma, arama, haber, belge | Kendi motorumuz, sıfırdan Rust |
| **Kizil V.0.2.x** ([kaynak: `masaustu/`](masaustu)) | Günlük kullanım, YouTube, uygulama siteleri | Windows'ta Chromium (WebView2), macOS'ta WebKit |
| **iOS** ([kaynak: `ios/`](ios)) | iPhone ve iPad, iOS 12.2 ve üstü | WebKit |

0.3 deneysel bir motordur; JavaScript çalıştırmaz. İki sürümü yan yana kullanabilirsin, verileri ayrı durur.

## Hangi dosyayı indireyim?

- **Windows:** `Kizil-V.0.3.0-Windows.exe` tek başına çalışır; tarayıcın .exe indirmeye izin vermezse aynı adlı `.zip` dosyasını al. `Kizil-V.0.2.x-Windows.zip` içindeki iki dosya aynı klasörde durmalı.
- **macOS:** `-Mac.zip`. Uygulama Apple'a onaylatılmadı; ilk açılışta Sistem Ayarları > Gizlilik ve Güvenlik'ten izin ver.
- **iPhone / iPad:** `-iOS.ipa` imzasızdır. Windows'ta [Sideloadly](https://sideloadly.io) ile kendi Apple hesabınla kurulur. Ücretsiz hesapta 7 günde bir yenilemek gerekir.

Programlar imzasız olduğu için Windows SmartScreen uyarı gösterebilir.

## Derleme

Her klasörün kendi README dosyasına bak. GitHub'a her gönderimde Actions bütün sürümleri derler ve Releases sayfasını günceller.

## Yapımcılar

- **[Ozispro](https://github.com/Ozispro)**: fikir, deneme, hata ayıklama, arayüz tasarlama, tarayıcı animasyonlarını yapma.

## Lisans

Copyright (C) 2026 Ozispro. Kızıl, [GNU Genel Kamu Lisansı sürüm 3](LICENSE) (GPL-3.0) ile lisanslanmış özgür yazılımdır. Kullanabilir, değiştirebilir ve dağıtabilirsin; değiştirdiğin sürümü dağıtırsan kaynak kodunu da aynı lisansla vermen gerekir. Hiçbir garanti verilmez.

Kullanılan kütüphaneler, reklam listeleri ve lisansları: [`masaustu/`](masaustu/UCUNCU-TARAF-LISANSLARI.txt), [`motor/`](motor/UCUNCU-TARAF-LISANSLARI.txt) ve [`ios/`](ios/UCUNCU-TARAF-LISANSLARI.txt) klasörlerinde.

Kızıl bağımsız bir projedir. Opera, Google, Microsoft, Apple ya da adı geçen başka bir şirketle bağlantısı yoktur; bu adlar sahiplerinin markalarıdır. "Kızıl" adı ve logosu, değiştirilmiş sürümleri resmi sürüm gibi göstermek için kullanılamaz.
