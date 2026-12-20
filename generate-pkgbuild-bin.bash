#!/usr/bin/env bash
# Generate the AUR PKGBUILD for the pre-built headset-tui release binary.
#
# Usage: generate-pkgbuild-bin.bash <tag>
# The generated PKGBUILD is written next to this script.
set -euo pipefail

cd "$(dirname "$0")"
source ./aur-pkgbuild-common.bash

tag="${1:-}"
pkgver=$(aur_tag_pkgver "$tag")
url=$(aur_repo_url)
# This is the asset name produced by .github/workflows/rust.yml.
asset="headset-tui-${tag}-x86_64-linux-gnu"
for file in headset-tui.desktop assets/icon.png assets/icon.svg; do
  if [[ ! -f "$file" ]]; then
    echo "missing $file" >&2
    exit 1
  fi
done
asset_path="${ASSET_FILE:-}"
if [[ -n "$asset_path" ]]; then
  if [[ ! -f "$asset_path" ]]; then
    echo "missing asset file $asset_path" >&2
    exit 1
  fi
  asset_sha=$(aur_file_sha256 "$asset_path")
else
  asset_sha=$(aur_url_sha256 "${url}/releases/download/${tag}/${asset}")
fi
desktop_sha=$(aur_file_sha256 headset-tui.desktop)
png_sha=$(aur_file_sha256 assets/icon.png)
svg_sha=$(aur_file_sha256 assets/icon.svg)

cat >PKGBUILD <<EOF
# Maintainer: Henrik Bernhardt <57109108+Henriklmao@users.noreply.github.com>
pkgname=headset-tui-bin
pkgver=${pkgver}
pkgrel=1
pkgdesc='${aur_description} (pre-built binary)'
arch=('x86_64')
url='${url}'
license=('GPL3')
depends=('headsetcontrol')
provides=('headset-tui')
conflicts=('headset-tui' 'headset-tui-git')
source=(
    "\$pkgname-\$pkgver::${url}/releases/download/${tag}/${asset}"
    "headset-tui.desktop::${url}/releases/download/${tag}/headset-tui.desktop"
    "headset-tui.png::${url}/releases/download/${tag}/headset-tui.png"
    "headset-tui.svg::${url}/releases/download/${tag}/headset-tui.svg"
)
sha256sums=('${asset_sha}' '${desktop_sha}' '${png_sha}' '${svg_sha}')

package() {
    cd "\$srcdir"
    install -Dm755 "\$pkgname-\$pkgver" "\$pkgdir/usr/bin/headset-tui"
    install -Dm644 "headset-tui.desktop" "\$pkgdir/usr/share/applications/headset-tui.desktop"
    install -Dm644 "headset-tui.png" "\$pkgdir/usr/share/icons/hicolor/256x256/apps/headset-tui.png"
    install -Dm644 "headset-tui.svg" "\$pkgdir/usr/share/icons/hicolor/scalable/apps/headset-tui.svg"
}
EOF

echo "wrote PKGBUILD for headset-tui-bin ${pkgver} (asset ${asset})"
