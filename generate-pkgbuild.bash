#!/usr/bin/env bash
# Generate the AUR PKGBUILD for a source build of headset-tui.
#
# Usage: generate-pkgbuild.bash <tag>
# The generated PKGBUILD is written next to this script.
set -euo pipefail

cd "$(dirname "$0")"
source ./aur-pkgbuild-common.bash

tag="${1:-}"
pkgver=$(aur_tag_pkgver "$tag")
url=$(aur_repo_url)
archive_url="${url}/archive/refs/tags/${tag}.tar.gz"
archive_sha=$(aur_url_sha256 "$archive_url")
repo_name="${url##*/}"
archive_dir="${repo_name}-${tag#v}"

cat >PKGBUILD <<EOF
# Maintainer: Henrik Bernhardt <57109108+Henriklmao@users.noreply.github.com>
pkgname=headset-tui
pkgver=${pkgver}
pkgrel=1
pkgdesc='${aur_description}'
arch=('x86_64')
url='${url}'
license=('GPL3')
depends=('headsetcontrol')
makedepends=('git' 'rust')
conflicts=('headset-tui-bin' 'headset-tui-git')
source=("\$pkgname-\$pkgver.tar.gz::${archive_url}")
sha256sums=('${archive_sha}')

build() {
    cd "\$srcdir/${archive_dir}"
    export CARGO_TARGET_DIR="\$srcdir/target"
    cargo build --release --locked
}

package() {
    cd "\$srcdir/${archive_dir}"
    install -Dm755 "\$srcdir/target/release/headset-tui" "\$pkgdir/usr/bin/headset-tui"
    install -Dm755 "install-waybar-config.sh" "\$pkgdir/usr/share/headset-tui/install-waybar-config.sh"
    install -Dm644 "headset-tui.desktop" "\$pkgdir/usr/share/applications/headset-tui.desktop"
    install -Dm644 "assets/icon.png" "\$pkgdir/usr/share/icons/hicolor/256x256/apps/headset-tui.png"
    install -Dm644 "assets/icon.svg" "\$pkgdir/usr/share/icons/hicolor/scalable/apps/headset-tui.svg"
}
EOF

echo "wrote PKGBUILD for headset-tui ${pkgver} (tag ${tag})"
