# Pawse

A native macOS menu-bar break reminder. Every N minutes it takes over your
screen with a muted photo slideshow, a countdown, and a rate-limited skip
button — then gets out of the way.

Written in Rust against AppKit and AVFoundation through [`objc2`](https://github.com/madsmtm/objc2).
No Swift, no Xcode project, no Electron. The released app is ~900 KB of code
plus a bundled photo collection.

- **Full-screen break** across every display, at screensaver window level
- **Slideshow** of photos and videos, customisable to your own photo, video, or folder
- **Call-aware** — defers the break while Zoom, Teams, Slack, Discord, FaceTime or any app holds the mic
- **Sleep and lock aware** — the interval restarts after a long sleep or screen lock instead of firing a stale break
- **Emergency skip** with a daily budget and a configurable delay before the button appears
- **Snooze** for 30 min to 4 h, or until you resume
- **Watchdog** — if the overlay ever stops responding, the app exits and restarts rather than trapping you behind the break screen
- **Start at login**, offline, no account, no telemetry

## Screenshots

![Break screen](assets/screenshots/break-overlay.jpg)

<img src="assets/screenshots/settings.png" width="460" alt="Settings window">

## Install

Requires macOS 12 or later. Universal build (Apple Silicon and Intel).

### Disk image

1. Download `Pawse-<version>.dmg` from [Releases](../../releases).
2. Open it and drag **Pawse** onto the **Applications** folder.
3. Open Pawse from Applications.

The app is **not notarized**, so macOS blocks the first launch. To allow it:

- **macOS 15 and later** — try to open it once, then go to
  **System Settings → Privacy & Security**, scroll down, click **Open Anyway**,
  and authenticate.
- **macOS 12–14** — Control-click Pawse in Finder, choose **Open**, then
  **Open** again in the dialog.

Verify the download first if you like: `shasum -a 256 -c Pawse-<version>.dmg.sha256`.

On first launch Pawse registers itself to start at login. Turn that off in
Settings, or remove `~/Library/LaunchAgents/com.pawse.app.plist`.

### Homebrew

```sh
brew install --cask --no-quarantine ranjan-apu/pawse/pawse
```

### From source

```sh
git clone https://github.com/ranjan-apu/pawse.git
cd pawse
./bundle.sh
cp -R target/Pawse.app /Applications/
```

## Notes

Call detection reads CoreAudio process objects, which exist on **macOS 14.2 and
later**. On older systems that setting is silently inactive — everything else
works.

Config, skip counters and snooze state live in
`~/Library/Application Support/Pawse/config`, as plain `key=value` text. Edits
there are picked up at next launch; the Settings window is the normal way to
change things.

## Build

```sh
./bundle.sh            # universal app bundle -> target/Pawse.app
./tools/make-dmg.sh    # installer disk image -> target/Pawse-<version>.dmg
./tools/build-icon.sh  # regenerate assets/AppIcon.icns from tools/make-icon.swift
```

`bundle.sh` signs ad-hoc by default. To produce a distributable, notarizable
build, sign with a Developer ID Application certificate:

```sh
CODESIGN_ID="Developer ID Application: Your Name (TEAMID)" ./bundle.sh
```

## Credits

The bundled golden retriever photos come from Wikimedia Commons and are used
under CC BY, CC BY-SA and CC0. Per-file sources, authors and licenses are in
[`assets/media/CREDITS.txt`](assets/media/CREDITS.txt).