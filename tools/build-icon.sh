#!/bin/sh
# Rebuilds assets/AppIcon.icns from tools/make-icon.swift.
set -e
cd "$(dirname "$0")/.."

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

swiftc -O tools/make-icon.swift -o "$TMP/make-icon"
"$TMP/make-icon" "$TMP/icon-1024.png"

ICONSET="$TMP/AppIcon.iconset"
mkdir -p "$ICONSET"
for spec in 16:icon_16x16.png 32:icon_16x16@2x.png 32:icon_32x32.png 64:icon_32x32@2x.png \
    128:icon_128x128.png 256:icon_128x128@2x.png 256:icon_256x256.png 512:icon_256x256@2x.png \
    512:icon_512x512.png 1024:icon_512x512@2x.png; do
    size=${spec%%:*}
    name=${spec#*:}
    sips -z "$size" "$size" "$TMP/icon-1024.png" --out "$ICONSET/$name" >/dev/null
done

iconutil -c icns "$ICONSET" -o assets/AppIcon.icns
cp "$TMP/icon-1024.png" assets/AppIcon.png
echo "Wrote assets/AppIcon.icns and assets/AppIcon.png"
