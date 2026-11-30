#!/bin/sh
# Builds target/Pawse.app as a universal (arm64 + x86_64) bundle.
#
# Ad-hoc signed by default. Set CODESIGN_ID to a "Developer ID Application: ..."
# identity to produce a distributable, notarizable build instead.
set -e
cd "$(dirname "$0")"

VER=$(awk -F'"' '/^version = /{print $2; exit}' Cargo.toml)
BUILD=$(git rev-list --count HEAD 2>/dev/null || echo 1)
SIGN_ID=${CODESIGN_ID:--}
TARGETS="aarch64-apple-darwin x86_64-apple-darwin"

SLICES=""
for t in $TARGETS; do
    rustup target add "$t" >/dev/null 2>&1 || true
    cargo build --release --target "$t"
    SLICES="$SLICES target/$t/release/pawse"
done

APP=target/Pawse.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/media"

# shellcheck disable=SC2086
lipo -create -output "$APP/Contents/MacOS/pawse" $SLICES
cp Info.plist "$APP/Contents/Info.plist"
cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
find assets/media -type f \( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' -o -iname '*.heic' \
    -o -iname '*.mp4' -o -iname '*.mov' -o -iname '*.m4v' \) -exec cp {} "$APP/Contents/Resources/media/" \;

/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VER" "$APP/Contents/Info.plist" >/dev/null
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $BUILD" "$APP/Contents/Info.plist" >/dev/null

if [ "$SIGN_ID" = "-" ]; then
    codesign --force --sign - "$APP"
else
    # Hardened runtime + secure timestamp are required for notarization.
    codesign --force --options runtime --timestamp --sign "$SIGN_ID" "$APP"
fi

echo "Built $APP ($VER, build $BUILD, $(lipo -archs "$APP/Contents/MacOS/pawse")) signed as: $SIGN_ID"