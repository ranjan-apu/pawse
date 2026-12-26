# <img src="assets/AppIcon.png" alt="Pawse logo" width="40" align="absmiddle"> Pawse

**Gentle breaks for tired eyes and a busy head.**

Pawse is a small macOS menu-bar app that quietly counts down your work session,
then briefly takes over your screen with a muted photo slideshow, a countdown,
and a reminder to look far away, blink, stretch, and drink some water. It gives
you a reason to step away before your eyes and your focus start to suffer — and
when the break is over, it simply gets out of the way.

No account, no sync, no telemetry. Written in Rust against AppKit and
AVFoundation through [`objc2`](https://github.com/madsmtm/objc2) — no Swift, no
Xcode project, no Electron. The released app is ~900 KB of code plus a bundled
photo collection.

## Why Pawse?

Long hours at a screen make it easy to forget the basics: to blink, to look at
something farther away than the monitor, and to let your mind reset. The cost
shows up as tired, dry eyes, a tight neck, and attention that slowly frays.
Pawse makes the healthy thing the easy thing. Instead of another badge or
notification you can swipe away, it calmly owns the screen for a short,
predictable pause and gives you permission to stop.

- **For your eyes** — a steady, configurable rhythm nudges you to look far away and blink.
- **For your head** — a brief break away from the task resets focus without a long context switch.
- **Without the guilt** — breaks stay short and gentle; an emergency skip exists for the moments you truly need it, with a daily budget so it stays the exception.
- **Without the fuss** — it lives in the menu bar, works offline, and never sends your data anywhere.

## Features

- **Full-screen break** across every display, at screensaver window level — and it follows display changes mid-break
- **Slideshow** of photos and videos — one photo per display, synced looping video — customisable to your own photo, video, or folder (subfolders included)
- **Natural breaks** — if you were already away from the keyboard for a whole break, that counts as one and the interval simply restarts (toggle in Settings)
- **Call-aware** — defers the break while Zoom, Teams, Slack, Discord, FaceTime or any app holds the mic
- **Calls interrupt breaks** — if a call arrives while the break screen is up, Pawse steps aside so you can accept or decline it (toggle in Settings)
- **Sleep and lock aware** — the interval restarts after a long sleep or screen lock instead of firing a stale break
- **Emergency skip** with a daily budget and a configurable delay before the button appears; **Esc** does the same, with the same limits
- **Snooze** for 30 min to 4 h, or until you resume — a manual break won't silently un-pause it
- **Keep Mac awake** — Caffeine-style: keep the display and Mac from idle sleeping for 30 min to 8 h, or until you turn it off, from the menu bar or Settings (☕ appears in the menu bar while active). Breaks still run on schedule, and the break screen itself keeps the Mac awake so the slideshow never cuts out
- **Watchdog** — if the overlay ever stops responding, the app exits and restarts rather than trapping you behind the break screen
- **Today at a glance** — breaks taken and skips used, with a reset button
- **Check for Updates…** in the menu — a manual, one-shot look at GitHub Releases; no background polling
- **Start at login**, offline, no account, no telemetry

## Screenshots

<p align="center">
  <img src="assets/screenshots/break-overlay.jpg" alt="Pawse break screen" width="760">
</p>
<p align="center"><em>The break screen: a calm, muted slideshow with a countdown.</em></p>

<p align="center">
  <img src="assets/screenshots/settings.png" alt="Pawse settings window" width="520">
</p>
<p align="center"><em>Settings: schedule, call detection, snooze, background, and emergency skip.</em></p>

## Install

Requires macOS 12 or later. Universal build (Apple Silicon and Intel).

### Disk image

Releases are built and published automatically by
[`.github/workflows/release.yml`](.github/workflows/release.yml) when a `v*`
tag is pushed.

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
brew tap ranjan-apu/pawse
brew trust --tap ranjan-apu/pawse   # Homebrew requires trusting third-party taps
brew install --cask --no-quarantine pawse
```

The `--no-quarantine` flag is what avoids the Gatekeeper prompt above.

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

## License

[MIT](LICENSE). Do what you like with it; attribution is appreciated.