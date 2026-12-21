#!/bin/bash
# Builds, in dist/: Assay-<version>-linux-<arch>.tar.gz, Assay-<version>-<debarch>.deb and
# Assay-<version>-<arch>.AppImage. CI builds on ubuntu-22.04 so the glibc requirement stays low.
# Needs: dpkg-deb, ImageMagick (convert or magick) for the icon sizes, curl + sha256sum for appimagetool.
#
# Usage: scripts/package-linux.sh [--skip-build]
set -euo pipefail
cd "$(dirname "$0")/.."

skip_build=0
for a in "$@"; do
  case "$a" in
    --skip-build) skip_build=1 ;;
    *) echo "unknown argument: $a" >&2; exit 2 ;;
  esac
done

# appimagetool, pinned. SHA-256 equals the digest GitHub shows for the 1.9.1 release asset.
APPIMAGETOOL_VERSION=1.9.1
APPIMAGETOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0

ver=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(uname -m)
case "$arch" in
  x86_64) debarch=amd64 ;;
  aarch64) debarch=arm64 ;;
  *) echo "unsupported architecture: $arch" >&2; exit 1 ;;
esac
target=${CARGO_TARGET_DIR:-target}
[ "$skip_build" = 1 ] || cargo build --release --locked -p assay-app -p assay-cli

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p dist

# Icon sizes 32..512 from the 512 px master.
if command -v magick >/dev/null; then im=(magick); else im=(convert); fi
icons="$work/icons"
mkdir -p "$icons"
for s in 32 48 64 128 256 512; do
  "${im[@]}" crates/app/assets/icon/assay-512.png -resize "${s}x${s}" "$icons/$s.png"
done

# One filesystem tree (usr/...), reused by the tarball, the deb and the AppDir.
root="$work/root"
install -Dm755 "$target/release/assay" "$root/usr/bin/assay"
install -Dm755 "$target/release/assay-cli" "$root/usr/bin/assay-cli"
install -Dm644 packaging/assay.desktop "$root/usr/share/applications/assay.desktop"
for s in 32 48 64 128 256 512; do
  install -Dm644 "$icons/$s.png" "$root/usr/share/icons/hicolor/${s}x${s}/apps/assay.png"
done
install -Dm644 LICENSE "$root/usr/share/doc/assay/copyright"
install -Dm644 THIRD-PARTY.md "$root/usr/share/doc/assay/THIRD-PARTY.md"

# 1) tar.gz
name=Assay-$ver-linux-$arch
mkdir -p "$work/tar"
cp -a "$root" "$work/tar/$name"
cp LICENSE THIRD-PARTY.md "$work/tar/$name/"
[ -f README.md ] && cp README.md "$work/tar/$name/"
tar -C "$work/tar" --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"

# 2) deb
deb="$work/deb"
cp -a "$root" "$deb"
mkdir -p "$deb/DEBIAN"
size_kb=$(du -sk "$root" | cut -f1)
cat > "$deb/DEBIAN/control" <<C
Package: assay
Version: $ver
Section: sound
Priority: optional
Architecture: $debarch
Maintainer: duchuynguyen93 <duchuynguyen93@users.noreply.github.com>
Installed-Size: $size_kb
Depends: libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libxcb1, libfontconfig1, libvulkan1, libssl3
Homepage: https://github.com/duchuynguyen93/assay
Description: Check whether lossless audio is really lossless
 Assay scans folders of FLAC, WAV and similar files and shows the spectrogram
 and the evidence of lossy coding for each file.
C
dpkg-deb --root-owner-group -Zxz --build "$deb" "dist/Assay-${ver}-${debarch}.deb" >/dev/null

# 3) AppImage (libraries such as Vulkan, xkbcommon and OpenSSL come from the host, like the deb)
if [ "$arch" = x86_64 ]; then
  tool="$work/appimagetool"
  curl -fsSL -o "$tool" "https://github.com/AppImage/appimagetool/releases/download/$APPIMAGETOOL_VERSION/appimagetool-x86_64.AppImage"
  echo "$APPIMAGETOOL_SHA256  $tool" | sha256sum -c -
  chmod +x "$tool"
  appdir="$work/Assay.AppDir"
  cp -a "$root" "$appdir"
  cp packaging/assay.desktop "$appdir/assay.desktop"
  cp "$icons/512.png" "$appdir/assay.png"
  cp "$icons/512.png" "$appdir/.DirIcon"
  cat > "$appdir/AppRun" <<'R'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/assay" "$@"
R
  chmod 755 "$appdir/AppRun"
  # --appimage-extract-and-run: no FUSE needed (CI containers have none).
  ARCH=x86_64 "$tool" --appimage-extract-and-run --no-appstream "$appdir" "dist/Assay-$ver-x86_64.AppImage"
else
  echo "skipping AppImage: only built for x86_64" >&2
fi

ls -l dist/Assay-"$ver"-*
