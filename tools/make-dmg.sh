#!/bin/sh
# Builds target/Pawse-<version>.dmg: a drag-to-Applications disk image that
# carries the app's own paw icon on the mounted volume.
#
#   ./bundle.sh && ./tools/make-dmg.sh
#
# Expects target/Pawse.app to already exist (that is the artifact users install).
set -e
cd "$(dirname "$0")/.."

VER=$(awk -F'"' '/^version = /{print $2; exit}' Cargo.toml)
APP=target/Pawse.app
OUT=target/Pawse-$VER.dmg

if [ ! -d "$APP" ]; then
    echo "error: $APP missing — run ./bundle.sh first" >&2
    exit 1
fi

TMP=$(mktemp -d)
trap 'hdiutil detach -quiet "$VOL" >/dev/null 2>&1 || true; rm -rf "$TMP"' EXIT
VOL=""

mkdir -p "$TMP/root"
cp -R "$APP" "$TMP/root/Pawse.app"
ln -s /Applications "$TMP/root/Applications"

# Writable image first, so the volume can be given a custom icon before compressing.
RW="$TMP/pawse-rw.dmg"
hdiutil create -quiet -volname "Pawse $VER" -fs HFS+ -srcfolder "$TMP/root" -format UDRW -ov "$RW"

VOL=$(hdiutil attach -nobrowse -noautoopen "$RW" | tail -1 | awk -F'\t' '{print $NF}')
[ -d "$VOL" ] || { echo "error: could not mount writable image" >&2; exit 1; }

cp assets/AppIcon.icns "$VOL/.VolumeIcon.icns"
SetFile -a C "$VOL"                    # volume has a custom icon
SetFile -a V "$VOL/.VolumeIcon.icns"   # keep the icon file itself hidden
sync
hdiutil detach -quiet "$VOL"
VOL=""

rm -f "$OUT" "$OUT.sha256"
hdiutil convert -quiet "$RW" -format UDZO -imagekey zlib-level=9 -o "$OUT"
hdiutil verify -quiet "$OUT"
# Basename only, so `shasum -a 256 -c Pawse-x.y.z.dmg.sha256` works wherever it is downloaded.
( cd "$(dirname "$OUT")" && shasum -a 256 "$(basename "$OUT")" ) > "$OUT.sha256"

echo "Built $OUT ($(du -h "$OUT" | awk '{print $1}'))"
echo "$(cat "$OUT.sha256")"