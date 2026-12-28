#!/usr/bin/env bash
# Packs the built app for its system.
# Usage: packaging/pack.sh <linux|macos|windows>-<machine> <program>
# Makes the folder plainleaf-<name> and its archive in the current folder.
set -euo pipefail
name=$1 program=$2
root=$(cd "$(dirname "$0")/.." && pwd)
here=$root/packaging
folder=plainleaf-$name
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)

rm -rf "$folder"
mkdir -p "$folder/fonts"
cp "$root"/{README.md,LICENSE-MIT,LICENSE-APACHE} "$folder"
cp "$root"/crates/gpui/assets/fonts/*-LICENSE.txt "$folder/fonts"

case $name in
  linux-*)
    # The layout of ~/.local and /usr/local.
    install -Dm755 "$program" "$folder/bin/plainleaf"
    install -Dm644 "$here/linux/plainleaf.desktop" "$folder/share/applications/plainleaf.desktop"
    install -Dm644 "$here/icon.svg" "$folder/share/icons/hicolor/scalable/apps/plainleaf.svg"
    ;;
  macos-*)
    contents=$folder/PlainLeaf.app/Contents
    mkdir -p "$contents/MacOS" "$contents/Resources"
    cp "$program" "$contents/MacOS/plainleaf"
    cp "$here/macos/plainleaf.icns" "$contents/Resources"
    sed "s/@VERSION@/$version/" "$here/macos/Info.plist" > "$contents/Info.plist"
    # Without an Apple account this only seals the app. macOS still warns.
    codesign --force --sign - "$folder/PlainLeaf.app"
    codesign --verify --strict "$folder/PlainLeaf.app"
    ;;
  windows-*)
    cp "$program" "$folder/plainleaf.exe"
    7z a "$folder.zip" "$folder"
    exit
    ;;
  *)
    echo "Unknown system: $name" >&2
    exit 1
    ;;
esac
tar -czf "$folder.tar.gz" "$folder"
