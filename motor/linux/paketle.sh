#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Ozispro
# Pardus, Debian ve Ubuntu paketi. Önce: cargo build --release
# Gerekenler: dpkg-dev, imagemagick. Çıktı: cikti/*.deb ve cikti/*.tar.gz
set -euo pipefail
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
L=$([ -f LICENSE ] && echo LICENSE || echo ../LICENSE)
K=target/paket
rm -rf $K cikti
D=$K/deb
mkdir -p cikti $D/DEBIAN $D/usr/bin $D/usr/share/applications $D/usr/share/doc/kizil $D/usr/share/icons/hicolor/scalable/apps
install -m755 "${1:-target/release/kizil-motor}" $D/usr/bin/kizil
install -m644 linux/kizil.desktop $D/usr/share/applications/kizil.desktop
install -m644 assets/logo.svg $D/usr/share/icons/hicolor/scalable/apps/kizil.svg
for s in 32 48 64 128 256; do
  mkdir -p $D/usr/share/icons/hicolor/${s}x$s/apps
  convert assets/icon-1024.png -resize ${s}x$s -strip $D/usr/share/icons/hicolor/${s}x$s/apps/kizil.png
done
{
  printf 'Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\nUpstream-Name: Kizil\nSource: https://github.com/Ozispro/kizil\n\n'
  printf 'Files: *\nCopyright: 2026 Ozispro\nLicense: GPL-3.0-only\n GPL-3.0 metni: /usr/share/common-licenses/GPL-3\n Kullanılan parçaların lisansları: /usr/share/doc/kizil/UCUNCU-TARAF-LISANSLARI.txt.gz\n'
} > $D/usr/share/doc/kizil/copyright
gzip -9nc UCUNCU-TARAF-LISANSLARI.txt > $D/usr/share/doc/kizil/UCUNCU-TARAF-LISANSLARI.txt.gz

# Bağlanan kütüphaneler ikili dosyadan okunur; winit'in çalışırken açtıkları elle eklenir
mkdir -p $K/debian && printf 'Source: kizil\n\nPackage: kizil\nArchitecture: amd64\n' > $K/debian/control
B=$(cd $K && dpkg-shlibdeps -O deb/usr/bin/kizil 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
[ -n "$B" ]
cat > $D/DEBIAN/control <<C
Package: kizil
Version: $V
Architecture: amd64
Maintainer: Ozispro <99733885+Ozispro@users.noreply.github.com>
Installed-Size: $(du -sk $D/usr | cut -f1)
Depends: $B, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libxcb1
Recommends: bubblewrap, ca-certificates, fonts-dejavu-core, gstreamer1.0-plugins-good, gstreamer1.0-libav, xdg-utils, xwayland
Provides: www-browser
Section: web
Priority: optional
Homepage: https://github.com/Ozispro/kizil
Description: Kızıl: kendi motoru olan hafif tarayıcı
 Basit sayfalar Rust ile yazılan KızılFire motoruyla, ağır siteler
 sistemin WebKit motoruyla aynı pencerede açılır. Reklam engelleyici
 ve şifreli DNS içindedir.
C
chmod -R u=rwX,go=rX $D
dpkg-deb --root-owner-group -Zxz --build $D "cikti/Kizil-V.$V-Pardus.deb" >/dev/null

# Paket kullanmayanlar için klasör
T="$K/Kizil V.$V"
mkdir -p "$T"
cp $D/usr/bin/kizil "$T/"
cp $D/usr/share/icons/hicolor/256x256/apps/kizil.png linux/kizil.desktop UCUNCU-TARAF-LISANSLARI.txt "$T/"
cp "$L" "$T/LICENSE.txt"
printf 'Kizil V.%s\nCopyright (C) 2026 Ozispro\nLisans: GPL-3.0 (LICENSE.txt)\nKaynak kod: https://github.com/Ozispro/kizil (etiket: v%s)\n\nPardus, Debian ve Ubuntu için .deb dosyası daha kolaydır.\nBu klasör için gerekenler: webkit2gtk-4.1, gtk3 ve ALSA (libasound2). Çalıştırmak için: ./kizil\n' "$V" "$V" > "$T/OKU.txt"
tar -C $K --owner=0 --group=0 -czf "cikti/Kizil-V.$V-Linux.tar.gz" "Kizil V.$V"
ls -la cikti
