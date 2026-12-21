#!/bin/bash
# Builds, in dist/: Assay.app, Assay-<version>-macos.dmg (first install) and Assay-<version>-macos.zip
# (the same app via `ditto`; the in-app updater downloads this one).
#
# Universal (arm64 + x86_64) through lipo. Ad-hoc signed unless ASSAY_SIGN_IDENTITY names a
# Developer ID identity (then hardened runtime + timestamp). Notarisation is a separate step.
#
# Usage: scripts/package-macos.sh [--skip-build]
#   --skip-build  use existing binaries: target/<triple>/release/*, or (single architecture)
#                 target/release/* when the per-target ones are missing.
set -euo pipefail
cd "$(dirname "$0")/.."

skip_build=0
for a in "$@"; do
  case "$a" in
    --skip-build) skip_build=1 ;;
    *) echo "unknown argument: $a" >&2; exit 2 ;;
  esac
done

ver=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=${CARGO_TARGET_DIR:-target}
triples=(aarch64-apple-darwin x86_64-apple-darwin)
bins=(assay assay-cli)

if [ "$skip_build" = 0 ]; then
  export MACOSX_DEPLOYMENT_TARGET=12.0
  for t in "${triples[@]}"; do
    rustup target add "$t" >/dev/null
    cargo build --release --locked --target "$t" -p assay-app -p assay-cli
  done
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin"
for b in "${bins[@]}"; do
  inputs=()
  for t in "${triples[@]}"; do
    [ -f "$target/$t/release/$b" ] && inputs+=("$target/$t/release/$b")
  done
  if [ "${#inputs[@]}" -eq 0 ] && [ -f "$target/release/$b" ]; then
    echo "warning: no per-target $b; using $target/release/$b (single architecture)" >&2
    inputs=("$target/release/$b")
  fi
  [ "${#inputs[@]}" -gt 0 ] || { echo "missing binary: $b" >&2; exit 1; }
  lipo -create "${inputs[@]}" -output "$work/bin/$b"
done

app=dist/Assay.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$work/bin/assay" "$work/bin/assay-cli" "$app/Contents/MacOS/"
cp LICENSE THIRD-PARTY.md "$app/Contents/Resources/"

# Icon: 16..512 @1x/@2x from the 512 px master (1024 is the upscaled @2x of 512; fine for an icon).
iconset="$work/assay.iconset"
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s crates/app/assets/icon/assay-512.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z $d $d crates/app/assets/icon/assay-512.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/assay.icns"

# Document types: audio files and folders, as an alternative handler (never steals the default).
cat > "$app/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Assay</string>
<key>CFBundleDisplayName</key><string>Assay</string>
<key>CFBundleIdentifier</key><string>com.akitostudio.assay</string>
<key>CFBundleExecutable</key><string>assay</string>
<key>CFBundleIconFile</key><string>assay</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$ver</string>
<key>CFBundleVersion</key><string>$ver</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>LSApplicationCategoryType</key><string>public.app-category.music</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSHumanReadableCopyright</key><string>MIT License</string>
<key>CFBundleDocumentTypes</key><array>
  <dict>
    <key>CFBundleTypeName</key><string>Lossless audio</string>
    <key>CFBundleTypeRole</key><string>Viewer</string>
    <key>LSHandlerRank</key><string>Alternate</string>
    <key>LSItemContentTypes</key><array>
      <string>org.xiph.flac</string>
      <string>com.microsoft.waveform-audio</string>
      <string>public.aiff-audio</string>
      <string>public.aifc-audio</string>
      <string>com.apple.m4a-audio</string>
    </array>
    <key>CFBundleTypeExtensions</key><array>
      <string>flac</string><string>wav</string><string>aiff</string><string>aif</string>
      <string>m4a</string><string>alac</string><string>ape</string><string>wv</string>
    </array>
  </dict>
  <dict>
    <key>CFBundleTypeName</key><string>Folder</string>
    <key>CFBundleTypeRole</key><string>Viewer</string>
    <key>LSHandlerRank</key><string>Alternate</string>
    <key>LSItemContentTypes</key><array><string>public.folder</string></array>
  </dict>
</array>
</dict></plist>
P
plutil -lint "$app/Contents/Info.plist" >/dev/null

if [ -n "${ASSAY_SIGN_IDENTITY:-}" ]; then
  codesign --force --deep --options runtime --timestamp --sign "$ASSAY_SIGN_IDENTITY" "$app"
else
  codesign --force --deep --sign - "$app"
fi
codesign --verify --deep --strict "$app"

dmg=dist/Assay-$ver-macos.dmg
zip=dist/Assay-$ver-macos.zip
rm -f "$dmg" "$zip"
# Zip first, straight from the signed bundle (ditto keeps symlinks, xattrs and the seal).
ditto -c -k --keepParent "$app" "$zip"
stage="$work/dmg"
mkdir -p "$stage"
ditto "$app" "$stage/Assay.app"
ln -s /Applications "$stage/Applications"
hdiutil create -volname Assay -srcfolder "$stage" -ov -format UDZO -fs HFS+ "$dmg" >/dev/null

echo "$app $ver"
echo "$dmg"
echo "$zip"
