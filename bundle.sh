#!/bin/sh
set -e
cd "$(dirname "$0")"

cargo build --release

APP=target/Pawse.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/media"
cp target/release/pawse "$APP/Contents/MacOS/pawse"
cp Info.plist "$APP/Contents/Info.plist"
cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
find assets/media -type f \( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' -o -iname '*.heic' \
    -o -iname '*.mp4' -o -iname '*.mov' -o -iname '*.m4v' \) -exec cp {} "$APP/Contents/Resources/media/" \;

codesign --force --sign - "$APP"

echo "Built $APP"
echo "Install: cp -R $APP /Applications/ && open /Applications/Pawse.app"
