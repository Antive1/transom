# Changelog

All notable changes to transom are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
and transom uses [semantic versioning](https://semver.org/).

Each release's section is copied into its GitHub release, and the bar shows it when it offers the update: under
**Added** and **Changed** as "New", under **Fixed** as "Fixes". Write short, user-facing lines, one `-` bullet each.

## [Unreleased]

## [0.1.4] - 2026-12-07

### Added
- AI panel and island: Claude plan limits also come from the Claude desktop app, so they stay current when you work in
  the app or on claude.ai (a local file only; switch in *Settings > AI and privacy*).
- Island: click the album cover to open the app that is playing.
- Music player: a volume slider and mute button for the playing app – its level in the Windows volume mixer, or
  Spotify's own volume when Spotify is connected.
- Music player: shuffle and repeat buttons for players that offer them (for example Spotify), without any sign-in.
- Spotify: connect it in *Settings > Media* (your own free Spotify developer app, Spotify Premium) to like the song with
  the heart and set Spotify's volume. The sign-in stays encrypted on this PC.
- Island look in *Settings > Island*: the transom logo, no logo or your own small image, your own text (or none) and
  your own font.
- Weather panel: a 5-day forecast and every hour of the next 24 hours or of the day you pick – icon, temperature curve
  and chance of rain or snow. Scroll the hours with the wheel or the arrows.
- Glass can fade towards the bottom (*Settings > Background > Fade towards the bottom*: off, soft or strong).
- Bluetooth: a phone shows with a phone icon even when it has your own name, and a device that reports charging shows
  as charging.

### Changed
- Album covers have rounded corners, and the equalizer in the island grows from the middle.
- Music player: a new look – the cover with title and artist on top, the progress line across the whole width with the
  elapsed and remaining time, larger controls and the volume at the bottom.
- Weather: temperatures are coloured from violet (frost) to red (heat), and rain and snow have their own icons in the
  weather panel.
- System monitor: CPU, RAM, GPU and network each have their own icon.

### Fixed
- Search no longer shows files that were moved or deleted (Windows Search can remember old places, such as an old
  iCloud Drive folder), so no file appears twice with a copy that won't open.
- Search no longer lists a Start menu shortcut next to the same app.
- Clicking the cover of an app that is closed to the notification area (for example Spotify) brings its window back.
- Weather showed the sun in the evening; it now follows sunrise and sunset at the place.
- With OLED protection on, panels opened from the bar are black like the bar instead of grey.
- Audio panel: some apps (for example Spotify) showed stray characters after their name.

## [0.1.3] - 2026-11-28

### Added
- Different bar settings per display: in *Settings > Layout* and *Background* choose a display and give it its own items
  and look, or keep the shared settings.
- Audio panel: pick the output device right at the top of the panel.
- Search finds files much faster: transom keeps its own index of file and folder names (Windows Search still adds the rest).
- AI panel: your Claude plan (for example Max 5×) and the e-mail of each signed-in account, so several accounts are easy
  to tell apart.
- Grok CLI as a new AI source (token use from local sessions; off by default).
- Colours panel: pick a colour anywhere on the screen with a real eyedropper cursor and a magnifier, see its HEX, RGB and
  HSL, copy it, and keep a history of the colours you picked.
- Settings > Updates offers *Update now* as soon as the bar has found a new version.
- Rain and snow on the bar: small falling drops or flakes under the cloud; sun and storm get their own icons.

### Changed
- Scrollbars in Settings and in every panel can be grabbed and dragged with the mouse.
- The audio panel no longer has quick actions (and their Settings page is gone).
- While you drag a window the bar steps back, so Windows Snap Layouts at the top of the screen can be reached.
- The battery is green while it charges and red below 20 %.
- Glass in your own bar colour keeps the colour much better: a light colour gives light glass with dark text, and a dark
  colour no longer turns almost black.
- A fully or mostly transparent bar picks dark or light text by what is under it, so it stays readable on a light wallpaper.
- The colour picker no longer shows in the island; it opens the Colours panel.

### Fixed
- Setting the volume to 0 % now really silences the output (some devices are still audible at their lowest level).
- Dragging the volume slider quickly to the left stopped at a few percent instead of 0 %.
- The island and panels showed a white line or briefly flashed while sliding open.
- The island menu and the file drop area could show a different shade than the bar.
- Files dragged from Explorer were not added to Stashed files after the update from an older version.
- An icon dragged over a browser could stay stuck on the screen after dropping it on the bar.
- Clicking an empty spot or another item on the bar now closes an open panel or island menu.
- On some PCs the rounded corners of cards and buttons in Settings and panels showed as black wedges.
- The bar no longer disappears while the colour picker is active.
- The island missed Codex working when you continued an older Codex thread (for example in VS Code).

## [0.1.2] - 2026-11-26

### Changed
- The glass under panels (and under the bar) takes the hue of your own bar colour, kept dark or light enough for the text.
- Spotify is shown on the bar before a browser when both play or nothing plays (a video that plays on its own still shows).

### Fixed
- The island menu opened as an empty black box on PCs with Windows animations turned off.
- A thin line showed between the bar and the island menu while it opened.
- Panels could flash for a moment while opening.
- After skipping a song the new title and cover could take long to appear (Spotify reports them late; transom now
  reads them again shortly after the change).
- Dragging something to the top of the screen over a browser left the file drop area open; it now closes when the drag
  ends, also when the app you drag from does not report the end (Chromium browsers).
- The Welcome page now really opens on the first start.

## [0.1.1] - 2026-11-26

### Added
- A Welcome page on the first start: start with Windows, the island, glass, AI usage (Claude Code, Codex), weather and
  updates in one place. It stays in Settings › System › Welcome.
- Start with Windows can now be switched on and off in the app (also for the portable copy).

## [0.1.0] - 2026-11-26

### Added
- First public preview: a full-width top bar (AppBar) for Windows 11 – maximized windows stay below it.
- Clock with a calendar popover and events from a private ICS link.
- Media controls with cover art and smoothly scrolling titles.
- A keyboard-first search launcher (Alt+Space) for apps, files, Settings pages and notes.
- Laptop and wireless device batteries (Bluetooth, Razer, Logitech, NuPhy, standard HID).
- Audio panel with output device, volume, per-app mixer, sound profiles and Bluetooth audio.
- Optional extras: system monitor, keyboard layout, timer and pomodoro, monitor brightness, microphone and camera in use,
  weather.
- Optional AI usage estimates from local Claude Code and Codex logs.
- Tools: stashed files, clipboard history, quick notes and a screenshots library.
- Light, dark and custom colours, glass panels, OLED protection, a drag-and-drop bar editor, multi-monitor support and
  11 languages.
- Automatic updates from GitHub releases: a notification and a download icon on the bar open an update panel with what is
  new, and transom downloads, verifies and installs the new version.
- Portable copies open the release page instead of installing.

[Unreleased]: https://github.com/Antive1/transom/compare/v0.1.4...HEAD
[0.1.4]: https://github.com/Antive1/transom/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/Antive1/transom/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/Antive1/transom/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/Antive1/transom/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Antive1/transom/releases/tag/v0.1.0
