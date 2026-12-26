# Changelog

## 0.3.0

### Added

- **Keep Mac awake** (Caffeine-style): keep the display and Mac from idle sleeping for 30 minutes up to 8 hours, or until you turn it off, from the menu bar or Settings. Breaks still run on schedule while it is active, and the timer survives a relaunch (for example after a watchdog restart).
- The break screen now holds its own power assertion while it is showing, so idle display sleep never cuts the slideshow short, even without the keep-awake timer.
- A ☕ indicator in the menu bar, a remaining-time readout in the menu and Settings, and checkmarks on the active duration.

### Fixed

- Skipping outside a break (for example a stray Esc right as a break ends) no longer calls `end_break()`, which could silently reset the work timer or clear a pending snooze.
- The main app menu now has a **Quit Pawse** item, so ⌘Q works while the Settings window is focused.

## 0.2.0

### Fixed

- Taking a manual break while breaks were paused no longer silently resumes the schedule.
- Plugging in, unplugging or reconfiguring a display during a break now covers the new screen too.
- A brief microphone blip no longer defers the break indefinitely; unknown apps holding the mic need two consecutive checks, while known call apps are trusted immediately.
- Esc can no longer bypass the Skip delay or the daily skip budget.

### Added

- **Natural breaks**: if you were away from input for a whole break, the absence counts as the break and the interval restarts (toggle in Settings).
- **Per-display photos**: each screen gets its own photo from the shuffled deck; videos still play as one synced, muted loop.
- **Recursive folders**: a custom background folder is scanned up to three levels deep.
- **Check for Updates…** menu item: a manual, one-shot GitHub Releases lookup with no background polling.
- **Today at a glance** in Settings: breaks taken and skips used, with a reset button.
- Settings window remembers its position across launches.
- Esc ends a preview or skips a break, with the same delay and budget as the button.
- Unit tests for config parsing/clamping, skip and break budgets, media detection, recursive scanning, shuffling and version comparison.
- CI (rustfmt, clippy `-D warnings`, tests, build), Dependabot, and automatic Homebrew cask bumps in the release workflow.
- MIT license.

## 0.1.0

Initial release: full-screen break overlay, slideshows, call detection, snooze,
emergency skip budget, watchdog, start at login.
