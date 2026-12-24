<div align="center">

<img src="assets/icon.svg" alt="headset-tui logo" width="84" height="84" />

# headset-tui

**Wireless headset battery indicator & interactive Linux headset TUI powered by HeadsetControl, with optional Waybar support**

[![Release](https://img.shields.io/github/v/release/Henriklmao/headset-tui?style=flat-square&color=0891b2)](https://github.com/Henriklmao/headset-tui/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/Henriklmao/headset-tui/rust.yml?style=flat-square&label=CI)](https://github.com/Henriklmao/headset-tui/actions/workflows/rust.yml)
[![AUR](https://img.shields.io/aur/version/headset-tui?style=flat-square&color=1793d1)](https://aur.archlinux.org/packages/headset-tui)
[![AUR git](https://img.shields.io/aur/version/headset-tui-git?style=flat-square&label=AUR%20git&color=1793d1)](https://aur.archlinux.org/packages/headset-tui-git)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/License-GPL--3.0--or--later-blue?style=flat-square)](LICENSE)

Monitor wireless gaming headset battery status and control **sidetone, volume, volume limiter, ANC, equalizer presets, custom and parametric equalizers, microphone controls, RGB lights, light color, notification sounds, voice prompts, and power/Bluetooth settings** from a fast **Rust + ratatui** terminal UI — standalone in any Linux terminal or optionally integrated into **Waybar** (Hyprland, Sway, River, and other Wayland compositors).

[Features](#features) • [Screenshots](#screenshots) • [Installation](#installation) • [Waybar Setup](#waybar-setup) • [TUI & Controls](#interactive-tui--controls) • [CLI Reference](#cli-reference) • [Configuration](#configuration) • [Development](#development)

<br />

<img src="docs/TUI.png" alt="headset-tui interactive terminal UI showing wireless headset battery status, remaining time, and sidetone gauge" width="860" />

</div>

---

## Overview

**headset-tui** provides a fast, keyboard-driven frontend for [HeadsetControl](https://github.com/Sapd/HeadsetControl) in your Linux terminal — with optional **Waybar** integration. Instead of running one-off CLI commands to check battery percentage or adjust sidetone, you get:

1. **An interactive terminal UI (TUI)** built with Rust and [ratatui](https://ratatui.rs/) for real-time battery monitoring, sidetone control, configurable presets, capability-aware device controls (lights, light color, notification sound, voice prompts, volume, volume limiter, ANC, equalizer presets, custom and parametric equalizers, microphone controls, power/Bluetooth settings, mic status), a headset picker, and in-app keybinding configuration.
2. **Optional Waybar module support** with color-coded Nerd Font battery icons, rich multiline hover tooltips (device name, remaining battery time, time to full charge, and microphone mute state), scroll-wheel sidetone adjustment, and right-click sidetone toggling.

> **Hardware support:** Works with all USB and wireless headsets supported by [HeadsetControl](https://github.com/Sapd/HeadsetControl#supported-devices) (including Corsair, SteelSeries, Logitech, HyperX, Razer, Roccat, and more). You can also try every feature without hardware using `--test`.

---

## Features

- **Optional Waybar Battery Status & Tooltip** — Color-coded Nerd Font icon in Waybar (blue while charging, green >50%, yellow 15–50%, red <15%) with a multiline tooltip showing battery percentage, device name, remaining/full-charge time, and mic mute state. Automatically hides from Waybar when no headset is available.
- **Interactive Sidetone Gauge (`0–128`)** — Smooth real-time adjustment with debounced device writes: held keys update the TUI immediately and send only the final level to your headset.
- **5 Configurable Sidetone Presets** — Jump instantly with keys `1`–`5` (default `0, 32, 64, 96, 128`), customizable in the TUI or via `--config`.
- **Named Equalizer Profiles (`F5` / `F6`, `--eq-profile`, `--list-eq-profiles`)** — Save the current custom or parametric equalizer draft under a name and reload or delete saved profiles per device from either editor, or list and apply them from the CLI. Profiles are validated against the device band count and limits, stored atomically in `profiles.toml` (or `profiles.test.toml` with `--test`), and loaded tolerantly so one bad entry never discards the rest.
- **Capability-Aware Device Controls (`m`)** — Toggle **lights**, pick a **light color** from an interactive RGB palette or exact `#RRGGBB` hex mode with keyboard and mouse support, toggle **notification sound** and **voice prompts**, set **volume** (`0–128`), toggle the **volume limiter**, cycle **ANC** modes (`Off` → `Noise cancelling` → `Ambient`), switch **equalizer presets**, edit a **custom multi-band equalizer** and a **structured parametric equalizer**, set **microphone volume** (`0–128`), cycle the **microphone noise filter** (`Off` → `Low` → `High`), toggle **rotate to mute**, set **microphone mute LED brightness** (`0–3`), set **inactive time** (`0–90` min), toggle **Bluetooth when powered on**, set **Bluetooth call volume** (`0–100`), cycle **ANC startup mode**, edit **ANC button modes** in a checkbox subview, and view read-only **microphone mute / attachment status**. Unsupported controls are hidden automatically.
- **Verbose Diagnostics (`v`)** — View battery state, voltage when reported, active mode, sidetone support and source, remaining/full time, key status, read-only **Chatmix** dial position, and a wrapped list of reported capabilities when available.
- **In-TUI Configuration & Key Help (`c` / `?`)** — Rebind keys interactively with live key capture, automatic duplicate swapping, and a dynamic, scrollable key-help overlay.
- **Waybar Scroll & Script CLI** — `--increase`, `--decrease`, `--set-sidetone`, and `--toggle-sidetone` for Waybar scroll handlers, keybindings, and automation scripts.
- **Multi-Device Selection (`p` / `--device`)** — Pick a connected headset in the TUI with `p`; the choice is saved to `config.toml`. You can also target a specific headset by USB `VID:PID` via `--device` or `config.toml`.
- **Per-Device Sidetone & State Persistence** — Remembers sidetone globally and lights, light color, notification sound, voice prompts, volume, volume limiter, ANC, EQ preset, custom EQ curve, parametric EQ bands, active EQ mode, microphone volume, noise filter, rotate-to-mute, mute LED brightness, inactive time, Bluetooth settings, and ANC startup/button modes per device across restarts for headsets that do not support hardware read-back (such as many Corsair models).
- **Safe Waybar Installer** — `headset-tui --install-waybar-config` atomically updates `~/.config/waybar/config.jsonc` as your normal user and saves a `.bak` backup.
- **Zero-Hardware Test Mode (`--test`)** — Run the TUI, CLI, and Waybar output against HeadsetControl's simulated device (`--test-device`) using isolated `.test` config and cache files.

---

## Screenshots

### Waybar Module & Hover Tooltip

<img src="docs/waybar-tooltip.png" alt="Waybar headset battery indicator module with multiline hover tooltip showing percentage, device name, remaining time, and microphone state" width="760" />

### Interactive TUI Views

<table>
  <tr>
    <td width="50%" align="center">
      <strong>Device Controls Modal (<code>m</code>)</strong><br />
      <sub>Lights, light color, sounds, Volume, volume limiter, ANC, equalizer hub/editors, Mic controls, power/Bluetooth controls, and Mic status</sub><br /><br />
      <img src="docs/tui-device-controls.png" alt="headset-tui device controls modal showing Lights, light color, notification sound, voice prompts, Volume, volume limiter, ANC, equalizer hub/editors, Microphone controls, power and Bluetooth controls, and Microphone status" />
    </td>
    <td width="50%" align="center">
      <strong>Verbose Status Mode (<code>v</code>)</strong><br />
      <sub>Battery state and voltage, capabilities, sidetone source, remaining time, and Chatmix</sub><br /><br />
      <img src="docs/tui-verbose.png" alt="headset-tui verbose status panel showing battery state and voltage, capabilities, sidetone source, remaining time, and Chatmix" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Configuration Editor (<code>c</code>)</strong><br />
      <sub>Live key capture, duplicate swapping, and sidetone presets</sub><br /><br />
      <img src="docs/tui-config.png" alt="headset-tui in-app configuration modal for editing default sidetone, presets, and keybindings" />
    </td>
    <td width="50%" align="center">
      <strong>Key Help Overlay (<code>?</code>)</strong><br />
      <sub>Fixed shortcuts and current configured bindings</sub><br /><br />
      <img src="docs/tui-help.png" alt="headset-tui dynamic key help overlay listing fixed shortcuts and configured keybindings" />
    </td>
  </tr>
</table>

### Equalizer Editor

<img src="docs/tui-equalizer.png" alt="headset-tui parametric equalizer editor showing colored side-by-side bands with per-band Hz labels and colored Freq, Gain, Q and Type fields" width="760" />

---

## Requirements

- **[HeadsetControl](https://github.com/Sapd/HeadsetControl)** installed and available in `PATH` (`headsetcontrol`) with udev permissions for your headset.
- **A [Nerd Font](https://www.nerdfonts.com/)** configured in your terminal emulator (and Waybar, if used) to display the headset and battery icons (`󰋎`, `󰂄`, `󱊣`, `󱊢`, `󱊡`).
- **Waybar** *(optional — only needed for status-bar integration; the TUI and CLI work standalone in any Linux terminal or desktop environment)*.

---

## Installation

### Arch Linux (AUR)

Install the stable release, pre-built binary, or latest `-git` package using your AUR helper:

```bash
# Stable release (built from source)
yay -S headset-tui

# Pre-built binary
yay -S headset-tui-bin

# Latest development snapshot
yay -S headset-tui-git
```

*(Works identically with `paru`.)*

The AUR packages also install the desktop launcher (`headset-tui.desktop`) and application icons under `/usr/share`, and never touch your Waybar config as root. After installing, you can run `headset-tui` directly — or, if you use Waybar, optionally add the bar module as your normal user:

```bash
headset-tui --install-waybar-config
```

Then restart or reload Waybar to apply the changes.

### AppImage (Any Linux Distribution)

Download the latest `headset-tui-v*.AppImage` from [GitHub Releases](https://github.com/Henriklmao/headset-tui/releases):

```bash
chmod +x headset-tui-v*.AppImage
./headset-tui-v*.AppImage --help
```

Desktop entry (`headset-tui.desktop`) and icon assets (`headset-tui.png`, `headset-tui.svg`) are attached alongside each release.

### Build from Source (Cargo)

Requires a Rust toolchain (`cargo` / `rustc`).

1. Clone the repository:

   ```bash
   git clone https://github.com/Henriklmao/headset-tui.git
   cd headset-tui
   ```

2. Build the release binary:

   ```bash
   cargo build --release
   ```

3. Install system-wide:

   ```bash
   sudo install -Dm 755 target/release/headset-tui /usr/bin/headset-tui
   # Optional: add Waybar module
   headset-tui --install-waybar-config
   ```

   Alternatively, run `./install.sh` to build and install to `~/.local/bin/headset-tui` instead of `/usr/bin`.

---

## Waybar Setup

> Waybar integration is **optional**. If you only want the interactive TUI or CLI controls, you can skip this section and launch `headset-tui` directly.

### Automatic Setup (Recommended)

Run the built-in config installer as your **normal user** (never with `sudo`):

```bash
headset-tui --install-waybar-config
```

- Searches `~/.config/waybar/` for `config.jsonc`, `config.json`, or `config`.
- Adds `"custom/headsetcontrol"` and appends it to `"modules-right"` if missing.
- Auto-detects `alacritty`, `kitty`, or `$TERMINAL` for `on-click`.
- Writes atomically and keeps a `.bak` backup next to the edited file without restarting Waybar.

*(In a source checkout, `./install-waybar-config.sh` wraps the same command.)*

### Manual Configuration

Add `"custom/headsetcontrol"` to your `~/.config/waybar/config.jsonc`:

```jsonc
{
  // Place in modules-left, modules-center, or modules-right
  "modules-right": ["custom/headsetcontrol"],

  "custom/headsetcontrol": {
    "exec": "/usr/bin/headset-tui --waybar-status",
    "return-type": "json",
    "interval": 10,
    "format": "{text}",
    "tooltip": true,
    "on-click": "kitty /usr/bin/headset-tui",
    "on-right-click": "bash -c '/usr/bin/headset-tui --toggle-sidetone &'",
    "on-scroll-up": "bash -c '/usr/bin/headset-tui --increase 1 &'",
    "on-scroll-down": "bash -c '/usr/bin/headset-tui --decrease 1 &'"
  }
}
```

### Waybar CSS Classes & Battery Thresholds

`headset-tui --waybar-status` returns JSON with semantic CSS classes so you can style `#custom-headsetcontrol` in `~/.config/waybar/style.css`:

| Battery State / Condition | CSS Class | Icon Color | Tooltip Content |
|---|---|---|---|
| Charging | `headset-charging` | `#0066ff` | `󰂄 Charging` + device, time to full, mic state |
| Good (`> 50%`) | `headset-good` | `#90ee90` | `󱊣 <level>%` + device, remaining time, mic state |
| Medium (`15%–50%`) | `headset-medium` | `#ffff00` | `󱊢 <level>%` + device, remaining time, mic state |
| Low (`< 15%`) | `headset-low` | `#ff0000` | `󱊡 <level>%` + device, remaining time, mic state |
| Unavailable | `headset-unavailable` | *(hidden)* | Empty `text` (hidden from bar) |
| Headset / mock not found | `headset-error` | `#ff0000` | `Headset not found` / `Test device not available` |

---

## Interactive TUI & Controls

Launch the TUI directly from any terminal (or by left-clicking the Waybar icon):

```bash
headset-tui
```

### Default Keybindings

| Key | Action | Config Key |
|---|---|---|
| `a` / `s` | Decrease sidetone by `1` / `10` | `keys.dec1` / `keys.dec10` |
| `d` / `w` | Increase sidetone by `1` / `10` | `keys.inc1` / `keys.inc10` |
| `f` / `e` | Set sidetone to full (`128`) / none (`0`) | `keys.full` / `keys.none` |
| `m` | Open Device Controls modal | `keys.device` |
| `p` | Open Headset Picker modal | `keys.device_select` |
| `v` | Toggle Verbose mode (state, voltage, capabilities, times, Chatmix) | `keys.verbose` |
| `c` | Open Configuration modal | `keys.config` |
| `?` | Show dynamic Key Help overlay | `keys.help` |
| `q` / `Esc` | Quit | `keys.quit` (`Esc` always quits main view) |

### Fixed Sidetone Shortcuts (Always Active)

| Key | Action |
|---|---|
| `←` / `h` / `-` | Decrease sidetone by `1` |
| `→` / `l` / `+` | Increase sidetone by `1` |
| `↓` / `j` | Decrease sidetone by `10` |
| `↑` / `k` | Increase sidetone by `10` |
| `1` – `5` | Jump to sidetone presets 1–5 (default `0, 32, 64, 96, 128`) |

> Keys `h`, `j`, `k`, `l`, `+`, `-`, and `1`–`5` are reserved for fixed shortcuts and cannot be assigned to other actions.

### Small Terminals and Key Help

The TUI needs at least `40x12` characters. Below that size it shows `Terminal too small — need at least 40x12` instead of a clipped or broken layout. Long prompts, messages and errors wrap inside their modals to the available panel width.

While any modal, popup or the Key Help overlay is open, the standard main-screen footer is replaced by centered dynamic hints for that exact state. Hints are packed into the rows that fit with `•` separators only between hints that share a row; when a hint or row wraps, continuation rows start cleanly without leading bullets, and a single long hint wraps by words without inserted mid-hint bullets. Optional navigation/details hints are dropped from the end first, while essential `Enter`/`Esc` hints stay visible on `40x12` and `40x16` terminals even with errors. The footer rows are reserved before the modal is centered, so overlays never cover the footer. The footer lists state-specific actions for the device list, edit buffers, light color picker grid/hex/error modes, ANC button modes, equalizer hub/editors/prompts/profile overlays, configuration capture/edit modes, headset picker, and help scrolling/closing.

The Key Help overlay grows with its content. On terminals too short to show every line, scroll it with `↑`/`↓`/`PgUp`/`PgDn`; a footer hint shows `↑/↓ scroll`, `PgUp/PgDn page`, and `Esc/?/Enter close` while scrollable, and a position indicator such as `1–19/22` shows the visible range inside the modal. `Esc`, `?`, or `Enter` closes the overlay (the configured `keys.help` binding also opens and closes it), while `Esc` quits from the main screen.

### Colors and Accessibility

The TUI uses your terminal's default colors through a semantic theme (accent for borders and titles, muted hints, semantic error/success/warning roles) instead of hardcoded RGB values, so it follows light and dark terminal palettes. Selected rows and parametric fields use reverse-video plus bold, selected equalizer bars stay bold in their band color while their labels, gains and headers use reverse-video bold, the parametric response curve uses the accent role, axes use the axis role, and selected-band curve markers stay bold in their band color. Equalizer bands use a reduced colorblind-friendly palette inspired by Okabe-Ito. The light color picker is the only view that emits explicit RGB colors: unselected `███` swatches paint the actual palette RGB in the foreground with a transparent background, the selected `▓▓▓` cell keeps the actual palette RGB with a contrasting background plus `REVERSED | BOLD` selection cues and a `›` gutter, and the wide preview swatch shows centered `#rrggbb` text on the palette color background with black or white contrasting text. Set `NO_COLOR` to any non-empty value (for example `NO_COLOR=1 headset-tui`) to disable colors: every role falls back to reset colors and keeps only modifier-based cues — bold headings/keys, reverse-video text selection, bold selected equalizer bars and curve markers, Braille/`◆` glyphs, and `DIM` on read-only rows, axes and separators. Under `NO_COLOR` the light color picker emits no RGB and keeps `███`/`▓▓▓` glyphs, the `›` gutter, reverse-video/bold selection, and plain `[#rrggbb]` preview text. Muted hints, footer labels and other plain labels have no color-independent modifier, so they become plain text under `NO_COLOR`.

### Device Controls Modal (`m`)

Shows the connected headset name and only the controls and sensors supported by that device, in a fixed order. Rows are grouped under non-selectable section headings — `Lights & sound`, `Audio`, `Microphone`, `Power & Bluetooth`, and `Status` — and only sections with at least one available row are shown. Rows that open a subview carry a trailing `›` marker, while read-only rows are marked `(read-only)` and dimmed when not selected; long labels are truncated so the marker stays visible at 40 columns. When the list scrolls, compact indicators such as `▲ 7` and `▼ 12` show how many control rows are hidden above or below (section headings are not counted; the same compact indicators appear in the picker and configuration modal).

While the device modal is open, the standard footer is replaced by dynamic hints for its current state. The list shows a context hint for the selected row (`Enter/Space: toggle`, `Enter/Space: cycle`, `Enter: open`, `Enter: edit volume 0-128`, `Enter: edit mic volume 0-128`, `Enter: edit inactive time 0-90`, `Enter: edit BT call volume 0-100`, `Enter/Space: choose light color`, `Read-only`, and so on), optional global navigation hints (`↑/↓/Tab select`, `PgUp/PgDn page`), and the essential `Esc close` hint. Numeric edit buffers show their edit label, `digits ...`, `Enter confirm`, and `Esc cancel edit`; the ANC button-modes subview shows `↑/↓/Tab select`, `Enter/Space toggle`, `F2 save`, and `Esc cancel`; the equalizer hub shows `↑/↓ select`, `Enter/Space choose`, and `Esc back`; the equalizer editors show `u undo`, `F2 apply`, and `Esc back` plus optional detail hints while they fit; profile prompts/overlays swap in `Enter save`/`Esc cancel`, `Enter/y overwrite`/`Esc/n cancel`, `Enter load`/`d delete`/`Esc close`, or `Enter/y delete`/`Esc/n cancel`. Prompts, confirmations, messages and errors remain inside their modal above the reserved footer.

- **Lights (`On` / `Off`)**: Press `Enter` or `Space` to toggle LEDs.
- **Light Color (`#rrggbb`)**: The row shows the current color (falling back to `#ffffff` when none is cached) and its action hint is `Enter/Space: choose light color`. Press `Enter` or `Space` to open the light color picker popup:
  - The popup shows an 8-column by 5-row palette: row 0 is grayscale (`#000000`, `#242424`, `#494949`, `#6d6d6d`, `#929292`, `#b6b6b6`, `#dbdbdb`, `#ffffff`), and rows 1–4 hold light (50% white), vivid, dark (35% black) and deep (65% black) variants of red, orange, yellow, green, cyan, blue, violet and magenta, rounded deterministically per channel. The current color starts on the nearest palette entry by squared RGB distance (ties pick first in row-major order), and the preview line shows that highlighted color.
  - The popup is larger when there is room: up to 60 columns wide and 13 rows tall, with a preview swatch up to 18 columns wide showing the centered `#rrggbb` text in black or white for contrast, a 3-cell `███` glyph for each unselected swatch and `▓▓▓` for the selected swatch, a `›` selection gutter, extra vertical padding and spacing on tall terminals, and a compact 9-row layout that still fits all five palette rows, preview and error line at `40x12`. Swatches are separated by single-column gaps; selected cells use reverse-video/bold in addition to their color.
  - Navigate the grid with `←`/`→`/`↑`/`↓` (wrapping), or `Home`/`End` to jump to the corners. `Enter` or `Space` applies the highlighted swatch and closes the popup; an unchanged color closes without writing. `Tab` switches to hex mode; `Esc` closes only the popup without closing the device modal; other keys and unsupported shortcut modifiers are ignored. The footer hints are `←→↑↓ select`, `Enter/Space apply`, `Tab hex`, `Esc cancel`, and `mouse click`.
  - Hex mode prefills the current highlighted color and shows `Hex #[rrggbb_]` with a live preview swatch as soon as the buffer parses. The first typed hex digit replaces the prefill; later hex digits are appended up to 6 characters, an optional leading `#` and non-hex characters are ignored, and `Backspace` deletes. `Enter` applies a valid 6-digit color (unchanged closes without writing); incomplete/invalid input keeps editing, shows `Light color must be 6 hex digits` inside the popup, and changes the footer to `Enter retry`. `Tab` returns to the grid, `Esc` closes the popup, and the footer hints are `Hex #RRGGBB`, `Enter apply`/`Enter retry`, `Tab grid`, and `Esc cancel`.
  - The TUI enables terminal mouse capture while running and restores it on exit (disabling mouse capture before raw-mode and alternate-screen cleanup on both success and error). In grid mode, hovering the mouse over a swatch updates the highlight and preview without writing, and a left click selects and applies that swatch; clicks outside the grid, other buttons, scroll events and releases are ignored. Hex mode ignores mouse hover and click events so the hex buffer, preview and grid highlight stay in sync. Other views ignore mouse events.
  - The picker layout is shared with pointer hit testing (including footer heights for grid, hex, and error states and the device modal's compact error footer), so rendered swatches and clicks stay aligned at every supported terminal size. Writing a color turns the lights on (HeadsetControl lets `--light-color` win over `-l`), so the Lights row and cache update to `On` after a successful write.
- **Notification Sound (`On` / `Off`)**: Press `Enter` or `Space` to toggle notification sounds (HeadsetControl `-n 0|1`).
- **Voice Prompts (`On` / `Off`)**: Press `Enter` or `Space` to toggle voice prompts (HeadsetControl `-v 0|1`).
- **Volume (`0–128`)**: Press `Enter` to enter digits (`Enter` confirms, `Esc` cancels). Prefers a live reading from the device when reported.
- **Volume limiter (`On` / `Off`)**: Press `Enter` or `Space` to toggle; defaults to `Off` when no cached value exists. Written with `--volume-limiter 0|1`.
- **ANC (`Off` / `Noise cancelling` / `Ambient`)**: Press `Enter` or `Space` to cycle modes.
- **Equalizer (`Equalizer: preset · flat (1/4)` / `Equalizer: custom (10 bands)` / `Equalizer: parametric (3 bands)`)**: A single row appears when the device supports at least one of the `equalizer preset`, `equalizer`, or `parametric equalizer` capabilities. It shows the cached active mode and its detail; the cached mode is used only when the device supports it, otherwise it falls back to `preset` when supported, else to the first available mode (and to `preset` only when no equalizer modes exist). Preset names fall back to `Preset 1..N` when no names are reported, and parametric shows `parametric (not configured)` until bands are cached. Press `Enter` or `Space` to open the equalizer hub:
  - The hub lists only the modes supported by the device, in order Preset, Custom, Parametric, with preset name/index/count, custom band count, or parametric band count. The active mode is marked with `*`, and the hub notes that HeadsetControl has no active-mode readback: the active mode comes only from the local cache and successful writes.
  - **Preset**: Press `Enter` or `Space` to cycle reported presets (falling back to `Preset 1..N` without names), write the selected preset, and set the active mode to `preset`. With multiple presets, activating Preset from another mode advances to the next preset; with a single preset it rewrites that preset to switch modes when needed, while a single preset is not rewritten when preset mode is already active.
  - **Custom**: Press `Enter` or `Space` to open the custom band editor.
  - **Parametric**: Press `Enter` or `Space` to open the structured parametric band editor.
  - Navigate with `↑`/`↓`, `Tab`/`Shift+Tab`, `Home`/`End`, or `PgUp`/`PgDn`; `Esc` returns to the device list with the same row selected, and other keys are ignored. When the current device has saved profiles, the hub also shows a `Saved profiles: N` count.
- **Mic volume (`0–128`, default display `64`)**: Press `Enter` to enter digits (`Enter` confirms, `Esc` cancels only the edit).
- **Mic noise filter (`Off` / `Low` / `High`, default `Off`)**: Press `Enter` or `Space` to cycle `Off -> Low -> High -> Off`.
- **Rotate to mute (`On` / `Off`, default `Off`)**: Press `Enter` or `Space` to toggle.
- **Mic mute LED (`0–3`, default display `1`)**: Press `Enter` or `Space` to cycle `0 -> 1 -> 2 -> 3 -> 0`.
- **Inactive Time (`0–90` min)**: Displays `Inactive time: <N> min` or `Inactive time: Never` for `0` (default `Never` when no value is cached). Press `Enter` to enter digits (`Enter` confirms, `Esc` cancels).
- **Bluetooth When Powered On (`On` / `Off`)**: Press `Enter` or `Space` to toggle (default `Off` when no value is cached).
- **Bluetooth Call Volume (`0–100`)**: Displays `BT call volume: <N>/100` (default `50/100` when no value is cached). Press `Enter` to enter digits (`Enter` confirms, `Esc` cancels).
- **ANC Startup Mode (`Off` / `Noise cancelling` / `Ambient` / `Mode at power off`)**: Press `Enter` or `Space` to cycle `0 → 1 → 2 → 3 → 0`; every change is written immediately.
- **ANC Button Modes**: Shows a summary such as `ANC button modes: Off, Noise cancelling`, or `Not configured` when no mode is set. Press `Enter` or `Space` to open the checkbox subview:
  - Three checkboxes: `[x] Off`, `[x] Noise cancelling`, `[x] Ambient`.
  - Navigate with `↑`/`↓` or `Tab`/`Shift+Tab` (also `Home`/`End`); press `Enter` or `Space` to toggle the selected mode.
  - Press `F2` to save and return to the list. An empty selection is rejected with a message (`Select at least one mode`) and no write is attempted.
  - Press `Esc` to discard changes and return to the list at the same selected row (it does not close the modal).
- **Microphone Status (read-only)**: Displays `Mic: muted` / `Mic: unmuted` and `Mic attached: yes` / `no` when reported.
- **Chatmix (read-only)**: Displayed in Verbose mode (`v`) when reported.

Numeric rows (`Volume`, `Mic volume`, `Inactive time`, and `BT call volume`) share the inline digit editor: the first typed digit replaces the prefilled value, `Backspace` deletes a digit, out-of-range input is rejected with a range message, `Enter` confirms, and `Esc` cancels only the edit. Toggle and cycle rows (`Lights`, `Notification sound`, `Voice prompts`, `ANC`, `Mic noise filter`, `Rotate to mute`, `Mic mute LED`, `Bluetooth when powered on`, `ANC startup mode`, and `ANC button modes`) use `Enter` or `Space`; `Light color` uses the picker popup described above, and `Equalizer` opens the equalizer hub. Navigate with `↑`/`↓` or `Tab`/`Shift+Tab`, page by 5 rows with `PgUp`/`PgDn` (clamped, no wrapping), jump with `Home`/`End`, and close with `Esc`. Unchanged values are skipped, failed writes keep cached state untouched, and background status refreshes pause while the modal (including subviews) is open. Display defaults (`64`, `Off`, `Off`, `1`, `Never`, `Off`, `50/100`) are used only until a value is written or loaded from the cache.

In a subview, `Esc` returns to the control list (discarding that subview's session edits, or just closing the equalizer hub) instead of closing the modal, and the list selection is preserved. In the equalizer editors, drafts with unsaved changes are marked in the header (`modified`, or `*` on narrow terminals); `Esc` on a modified draft warns with `Unsaved changes — F2 apply, Esc again to discard` and keeps the draft open, a second `Esc` while warned discards and returns to the list, and any other key resets the warning. Clean drafts close immediately. The `Equalizer` row shows the cached active mode and detail, and the hub marks the active mode with `*`.

#### Custom Equalizer Band Editor

Opened from the `Custom` entry in the equalizer hub (`Equalizer` row). Initial values come from the cached custom curve, otherwise from the curve of the currently cached preset, otherwise from the device baseline for every band. Missing bands are padded and extra bands are truncated to the device's band count.

Header shows `N bands · step X dB · range min..max` (reordered as `N bands · min..max dB · step X` on narrow terminals), adding ` · modified` while the draft differs from the values loaded on open (falling back to a ` *` suffix on narrow terminals), and a selected-band line such as `Band 3/10  +2.0 dB`; while gain numeric input is active that line shows the editable buffer instead, such as `Band 2/10  [1.5_]`, and the dynamic footer switches to numeric-edit hints (`Enter confirm`, `Esc cancel input`, with optional `Numeric edit`/`digits . -` details). All bands are drawn side by side as a vertical bar chart around the baseline, each with a distinct color from the colorblind-friendly band palette: positive and negative gains extend from the baseline, the selected band's bar stays bold in its band color without reverse video so its block glyphs are not inverted, while its label, gain and header use reverse-video bold styling for a non-color cue; wide terminals add a gain axis (`max`, baseline, `min`) plus per-band gain labels below the chart. On narrow terminals only the band index row is shown; on very short terminals a compact side-by-side band index row replaces the chart while the selected band's gain stays in the header line. Every band stays visible at once without a scrolling list. HeadsetControl's custom equalizer API reports only band count and gain range, not per-band center frequencies, so custom bands are labeled by index and keep the bar chart (no computed response); use the parametric editor for explicit Hz values and the frequency response curve. In the dynamic footer, essential `u undo`, `F2 apply`, and `Esc back` hints stay visible first, followed by optional `←/→ band`, `↑/↓ gain`, `PgUp/PgDn ±5`, `Home/End`, `Enter edit gain`, `r/R reset`, and `F5/F6 profiles` hints while rows fit, wrapping on narrow terminals and dropping optional hints from the end under pressure.

| Key | Action |
|---|---|
| `←` / `→` | Select previous / next band (wraps) |
| `↑` / `↓` | Increase / decrease selected gain by the device `step`, clamped to `min..=max` and snapped to the step relative to the baseline |
| `PgUp` / `PgDn` | Increase / decrease selected gain by 5 device steps, snapped relative to the baseline and clamped |
| `Home` / `End` | Select the first / last band |
| `Enter` | Start gain numeric input for the selected band, shown as `[buffer_]` in the band line: allowed characters are digits, one leading `-` and one decimal point; invalid characters are rejected with a message and `Backspace` deletes input. `Enter` confirms, parses and snaps to the device `step` around the baseline, and records an undo entry; `Esc` cancels only the input without a discard warning. While input is active, other keys are ignored |
| `r` | Reset selected band to the baseline |
| `R` | Reset all bands to the baseline |
| `u` | Undo the last change (up to 16 changes per editor session) |
| `F2` | Validate and write the curve (`-e 0,2,4,...`); return to the list after a successful write |
| `F5` | Save the current draft as a named profile with an inline prompt (`Enter` save, `Esc` cancel) |
| `F6` | Open the saved-profile overlay for this device (`Enter` load, `d` delete with confirmation, `Esc` close) |
| `Esc` | While typing, cancel only the numeric input; otherwise a clean draft returns to the list immediately and a modified draft first warns, second `Esc` discards and returns |
| `Tab` / `Shift+Tab`, `Space`, `a`, `d`, `Delete`, `s` | No-op in the custom editor |

Navigation keys and no-op keys do not mark the draft modified. `F2` validates that all gains are finite and that the band count matches the reported device band count, clamping to `min..=max` and snapping to `step`; a validation or backend/cache write error keeps the draft open and dirty with the error still visible for retry, and the header stays marked as modified. `u` undo restores the previous gains (including gain adjustments, confirmed numeric input and `r`/`R` resets), clears the discard warning and message, and recomputes the modified state, so undoing back to the loaded values removes the header marker and lets `Esc` close immediately; undo is a no-op when there is no history, and unchanged values, cancelled input, unchanged confirmations or resets that do not change the bands are not recorded. When `EqualizerInfo` metadata is unavailable the editor uses the conservative fallback described below.

#### Parametric Equalizer Editor

Opened from the `Parametric` entry in the equalizer hub (`Equalizer` row). Structured band editor (no raw `FREQ,GAIN,Q,TYPE` typing). Starts from the cached parametric draft, or a single default band (`1000 Hz`, the clamped baseline gain, `Q 1.0`, `peaking`; gain `0.0 dB` when metadata is missing) when nothing is cached. The header adds ` · modified` while the draft differs from the bands loaded on open (falling back to a ` *` suffix on narrow terminals). On wide enough terminals the main display is a computed frequency response curve drawn with Unicode Braille cells (2x4 subcells per character) for smooth curves: each band uses RBJ Audio EQ Cookbook biquad coefficients for `lowshelf`, `lowpass`, `peaking`, `highpass`, `highshelf` and `notch` (with `alpha = sin(w0) / (2 * Q)` and `A = 10^(gain_db / 40)` for peaking/shelf bands), and the cascade sums the per-band dB magnitudes at each sample frequency. The display uses a fixed 48 kHz sample rate (`DISPLAY_SAMPLE_RATE`) for visualization only; it never changes the CLI or write path. The frequency axis is logarithmic from 20 Hz to 20 kHz and the dB axis comes from the device `min..max` range with the baseline labeled (`max`, `baseline`, `min` in the axis gutter). A frequency label row shows `20 Hz`, `100 Hz`, `1 kHz`, `10 kHz` and `20 kHz`, dropping interior labels that would collide on narrower charts. The selected band is marked at its frequency with a bold `◆` in its band color on a marker row; its band number and frequency are shown there when space allows. The curve and axes use semantic theme roles (`accent`, `axis`, `band`), and under `NO_COLOR` the Braille curve and `◆` marker remain as non-color cues. On narrow terminals (inner width below 36 columns) or when too few rows remain, the editor falls back to the previous side-by-side band bar chart using the same semantic band palette with a gain axis and gain labels on wide fallbacks, per-band frequency labels where columns allow, or a compact band index row on very short terminals; removing footer hints from inside the modal leaves more rows for the chart, while `40x16` and `40x12` stay stable. Below the chart are a selected-band heading such as `Band 2/3 · peaking` and a two-row field grid for `Freq`, `Gain`, `Q` and `Type`. Each field uses a band-palette color; the selected field is highlighted with reverse-video bold styling, the selected band's bar/marker and heading use non-color bold/reverse cues plus band color, and long values/buffers are truncated to the cell width. The curve is calculated locally from the edited draft bands; there is still no active-mode or per-band device read-back, so the editor only displays cached/draft values until a successful write. In the dynamic footer, essential `u undo`, `F2 apply`, and `Esc back` hints stay visible first, followed by optional `←/→ band`, `Tab/ShiftTab field`, `↑/↓ adjust`, `PgUp/PgDn coarse`, `Home/End`, `Enter edit/type`, `Space type`, `a add`, `d del`, `s sort`, and `F5/F6 profiles` hints while rows fit; numeric input shows `Enter confirm`/`Esc cancel input` with optional `Numeric edit`/`digits . -` details, and the editor stays centered above the reserved footer.

| Key | Action |
|---|---|
| `←` / `→` | Select previous / next band (wraps) |
| `Tab` / `Shift+Tab` | Select field: Frequency, Gain, Q, Type (wraps) |
| `↑` / `↓` | Adjust the current field. Frequency steps by about 1/12 octave: multiply (`↑`) or divide (`↓`) by `2^(1/12)`, round to the nearest Hz, move at least ±1 Hz while inside the bounds, and clamp to `20–20000 Hz`; gain changes by ±`step` (device step or 0.5 dB fallback) snapped relative to the baseline; Q multiplies / divides by `1.1` and is normalized to two decimals within `0.1–20`; Type cycles to the next (`↑`) or previous (`↓`) of all six filter types |
| `PgUp` / `PgDn` | Coarse step: frequency doubles / halves with rounding, clamped to `20–20000 Hz`; gain moves by ±5 `step` snapped relative to the baseline; Q doubles / halves, normalized to two decimals and clamped to `0.1–20`; Type is unchanged |
| `Home` / `End` | Select the first / last band |
| `Enter` on a numeric field | Start precise numeric input; allowed characters are digits, one leading `-` and one decimal point. Invalid characters, a duplicate `.` or a mid-string `-` are rejected without altering the buffer and show a validation message; the next valid character clears it. `Enter` confirms (empty, `-`, `.`, invalid or non-finite values show `Invalid <Field> value` and stay editing), `Esc` cancels only the input. Valid values are clamped to the bounds; frequency rounds to whole Hz and gain snaps to `step` relative to the baseline like the custom editor. Other keys are ignored while input is active |
| `Enter` / `Space` on Type | Cycle to the next of the six filter types: `lowshelf`, `lowpass`, `peaking`, `highpass`, `highshelf`, `notch` |
| `a` / `A` | Insert a new band immediately after the selected band and select it (at most 16 bands; a message is shown when full). Its frequency is derived deterministically from the nearest frequency neighbor (ties prefer the lower frequency, then the earlier band) as the rounded geometric midpoint `sqrt(f_selected * f_neighbor)`, clamped to `20–20000 Hz`; duplicate frequencies or rounding that collapse onto the selected frequency shift one Hz toward the interior of the range. A single band with no neighbor falls back to `1000 Hz`. New bands use the clamped baseline gain (or `0.0 dB` without metadata), `Q 1.0` and `peaking` |
| `Delete` / `d` | Remove the selected band; the last remaining band cannot be removed (a message is shown) |
| `s` | Stable-sort bands ascending by frequency while the selected band keeps following the same band identity, including duplicate frequencies. Already sorted bands are a no-op without history or dirty state; undo restores the previous order and selection |
| `u` | Undo the last change (up to 16 changes per editor session) |
| `F2` | Validate and write the bands (`--parametric-equalizer "FREQ,GAIN,Q,TYPE;..."`); return to the list after a successful write |
| `F5` | Save the current draft as a named profile with an inline prompt (`Enter` save, `Esc` cancel) |
| `F6` | Open the saved-profile overlay for this device (`Enter` load, `d` delete with confirmation, `Esc` close) |
| `Esc` | While typing, cancel only the numeric input; otherwise a clean draft returns immediately and a modified draft first warns, second `Esc` discards and returns |
| `r` / `R` | No-op in the parametric editor |

The old `+`/`-` adjustment keys are not bound; use `↑`/`↓` for fine steps and `PgUp`/`PgDn` for coarse steps. Editor bounds: frequency `20–20000 Hz` (typed values round to whole Hz), gain within the reported `min..=max` (fallback `-12..12`; gain adjustments and confirmed numeric input snap to `step` around `baseline`, with fallback step `0.5` dB and baseline `0.0` dB when metadata is missing), Q `0.1–20` for editor steps (validation requires Q `> 0` and `<= 20`), at least 1 and at most 16 bands. Validation checks finite values before calling `headsetcontrol` and accepts any finite gain within `min..=max` without re-snapping, because `validate_parametric_bands` remains the hardware check; HeadsetControl performs the final hardware check and any validation or backend/cache write error keeps the draft open and dirty with the error still visible for retry, and the header stays marked as modified. `u` undo restores the previous bands and selected band (including field edits, confirmed numeric input, filter type cycles, add/delete operations, and sorting), clears the discard warning and message, and recomputes the modified state so undoing back to the loaded bands removes the header marker and lets `Esc` close immediately; failed adds/deletes and adjustments or sorting that leave values unchanged are not recorded, and undo is a no-op with empty history.

#### Equalizer Profiles (`F5` / `F6`)

Both equalizer editors can save and reload named profiles for the active device (keyed by its canonical USB ID such as `1038:12ad`, or `unknown` when no ID is reported). Profiles are stored separately from the device cache in `~/.config/headset-tui/profiles.toml` (or `~/.config/headset-tui/profiles.test.toml` with `--test`):

```toml
[devices."1038:12ad".profiles.Bass]
kind = "custom"
bands = [4.0, 2.0, 0.0]

[devices."1038:12ad".profiles.Vocal]
kind = "parametric"
bands = [{ freq = 250, gain = -2.0, q = 1.0, kind = "lowshelf" }]
```

- `F5` opens an inline `Profile name: [name_]` prompt in the editor; the prompt stays inside the modal while the dynamic footer shows `Enter save • Esc cancel`. Names are trimmed, must be non-empty, at most 32 characters, and cannot contain control characters; invalid input shows a message and keeps the prompt open. If the name already exists for this device, a second confirmation (`Overwrite profile "Name"?`, `Enter`/`y` to overwrite, `Esc`/`n` to cancel) is required and the footer switches to `Enter/y overwrite • Esc/n cancel`. Saving validates the draft first: custom profiles must match the device band count and are snapped/clamped with `validate_equalizer_curve`; parametric profiles are validated with `validate_parametric_bands` against the device gain limits. Errors name the profile and reason, and save/write failures are shown inline without closing the editor or crashing the TUI.
- `F6` opens a scrollable overlay listing all saved profiles for the current device in name order, with the selected row highlighted and incompatible profiles marked `!` and dimmed (for example a custom profile with the wrong band count or a profile of the other kind). The dynamic footer shows `↑/↓ select`, `Enter load`, `d delete`, and `Esc close`. `↑`/`↓`/`Tab`/`Shift+Tab` wrap the selection, `Home`/`End` jump, and `PgUp`/`PgDn` page. `Enter` loads a compatible profile into the draft and marks it modified (`Loaded profile "..."`); loading is recorded in the undo history, so `u` reverts the load to the previous draft. Entering an incompatible profile shows the profile name and reason without closing the overlay. `d` or `Delete` asks `Delete profile "Name"?` (`Enter`/`y` confirms, `Esc`/`n` cancels) and the footer shows `Enter/y delete • Esc/n cancel`; deleting updates the file atomically and keeps the overlay open. `Esc` closes the overlay.
- `F5` and `F6` are ignored while numeric decimal input is active; confirm or cancel the input first. On wide terminals the dynamic footer includes a combined `F5/F6 profiles` detail hint when space allows, while the essential `u undo`, `F2 apply`, and `Esc back` controls stay prioritized and optional hints are dropped from the end under pressure. Modifier shortcuts such as `Ctrl+Y`, `Ctrl+D`, or `Alt+x` are ignored while a profile prompt or overlay is active. Applying a draft to the headset remains `F2`.
- Profile loading is tolerant per entry: malformed or invalid profiles are skipped with warnings while valid profiles remain available; a completely unparseable or unreadable file behaves as empty with a warning, and a missing or empty/whitespace-only file is empty without warnings and remains writable. Warnings are shown in the device modal message, with untrusted names escaped. If loading produced any warning, the file is treated as read-only for the session: `F5` save and `F6` delete report an actionable error that names the profile, explain that the file is invalid or unreadable, and leave the existing file untouched. Fix or remove the file and reopen the device modal before saving profiles again. Saves create parent directories, write a fresh temporary file in the same directory without following existing temp paths, sync it, and rename it over the target so a failed write leaves the previous file intact.

Saved profiles are also available from the command line:

- `headset-tui --list-eq-profiles` lists the profiles for the device resolved from `--device` or `config.toml`. When neither sets a device, it probes HeadsetControl's status for the reported USB ID (so `--test` without `--device` lists the mock device's profiles, e.g. `f00b:a00c`) and falls back to `unknown` when probing fails or no USB ID is reported; when `--device` or `config.toml` sets a device it does not contact `headsetcontrol`. It prints one profile per line in name order as `name<TAB>kind<TAB>N bands` (for example `Bass<TAB>custom<TAB>10 bands` or `Vocal<TAB>parametric<TAB>3 bands`); an empty store prints nothing and exits with code 0. Skipped invalid entries or an unreadable/unparseable file produce `headset-tui: warning: ...` lines on stderr while valid profiles are still listed and the command still exits **0**, and the profiles file is never modified. With `--test`, it reads `profiles.test.toml` rather than `profiles.toml`.
- `headset-tui --eq-profile <name>` (also `--eq-profile=<name>`) applies a saved profile to the active headset. After resolving `--device`/`config.toml` and reading the headset status, the profile is looked up and the per-device cache is updated under the USB ID reported by HeadsetControl (`unknown` if none is reported), matching the TUI; the explicit `--device` only selects which headset is contacted. Names are validated like the TUI prompt (trimmed, non-empty, at most 32 characters, no control characters). Before writing, custom profiles require the `equalizer` capability and reported equalizer metadata (missing metadata is a clear error, not a panic) and are snapped/clamped to the device range; parametric profiles require the `parametric equalizer` capability and are validated against the device gain limits. The profile is written via HeadsetControl (`-e ...` or `--parametric-equalizer ...`) and updates `equalizer_mode`, `equalizer_curve` or `parametric_equalizer` in the per-device cache exactly like a successful editor apply in the TUI, then prints a success line such as `Applied equalizer profile "Bass" (custom, 3 bands)`. Load warnings are reported on stderr; valid profiles still apply when other entries warn.
- Both flags select a command and conflict with every other command (including each other) with exit code **2**. An unknown profile name, or a requested profile that cannot be found because the profiles file is unreadable or unparseable, exits with code **2** and a clear error. Unsupported equalizer capabilities, missing custom metadata, validation failures, headset/status errors, backend write failures and cache save failures exit with code **1** and leave the previous file/cache state untouched. `--test` uses `profiles.test.toml` and the isolated `.test` device cache.

#### Equalizer Metadata, Fallbacks and Limits

HeadsetControl's `equalizer` object supplies `bands`, `baseline`, `step`, `min` and `max` (numbers or numeric strings). Missing or invalid fields invalidate the metadata instead of the whole status document. When metadata is missing or invalid but the device reports the `equalizer` capability, the app falls back to `bands` taken from the length of the first non-empty preset curve (otherwise `10`), `baseline = 0`, `step = 1.0`, `min = -12` and `max = 12`; valid metadata only (`step > 0`, `min < max`, `bands >= 1`) is accepted. Without the `equalizer` capability no equalizer metadata is exposed. `equalizer_presets` names and curves are read in JSON object order so they stay aligned with `-p` indices; a missing or malformed curve yields an empty curve for that preset without rejecting the document.

There is no status read-back for the active equalizer configuration. The modal, equalizer hub and editors display the cached preset/custom/parametric values and active-mode marker until the next successful write, and `equalizer_mode` records which configuration was last written.

### Verbose Status Panel (`v`)

Verbose mode expands the status panel with diagnostics that are shown only in the TUI; Waybar output and tooltips stay unchanged:

- Battery voltage (`Voltage: 3650 mV`) when HeadsetControl reports it.
- Reported capabilities as a counted, comma-separated list (`Capabilities (25): ...`) wrapped to the panel width. Empty capability lists are omitted, long lists stay inside the panel on narrow terminals, and the main gauge and footer stay usable on small terminals.

### Headset Picker (`p`)

When multiple headsets are reported by HeadsetControl, press `p` to open the headset picker:

- Lists every reported device with the active device marked by `*`, product and vendor names, `[vid:pid]` (or `[no USB ID]` when missing), and battery state (for example `42% Medium`) when available.
- In `--test` mode the mock device is marked `[mock]`.
- Navigate with `↑`/`↓`, `Tab`/`Shift+Tab`, `PgUp`/`PgDn` (5-row page, clamped), or `Home`/`End`; press `Enter` to switch and `Esc` to close. A device without a USB ID cannot be selected (`Device has no USB ID`), and an empty list shows `No supported headset found`. Scrollable lists use compact `▲ N` / `▼ N` hidden-row indicators. While the picker is open, the dynamic footer shows `↑/↓/Tab select`, `PgUp/PgDn page`, `Enter select`, and `Esc close` (optional hints drop first on short terminals), while messages and errors stay inside the picker above the reserved footer.
- Selecting a device saves it as `device = "vid:pid"` in `config.toml` for future runs and switches the headset, sidetone behavior, and per-device cache for the current session. A `--device` CLI flag still overrides the config for that invocation, but picking a device in the TUI writes the choice into the config for later runs. Existing settings are preserved; if the config file is unreadable or invalid it is left untouched and never overwritten with defaults, and the error stays visible in the picker while the switch still applies for the session using default settings. If saving the config fails, the error also stays visible in the picker while the switch still applies for the session using the already loaded config settings.
- Background status refreshes pause while the picker is open.

---

## CLI Reference

| Command / Flag | Description |
|---|---|
| `headset-tui` | Launch the interactive TUI |
| `--waybar-status` | Print single-line Waybar JSON (`text`, `class`, `tooltip`) |
| `--toggle-sidetone` | Toggle sidetone between `0` and `default_sidetone` / remembered level |
| `--increase [N]` | Increase sidetone by `N` (`1–128`, default `1`; `--increase=N` supported) |
| `--decrease [N]` | Decrease sidetone by `N` (`1–128`, default `1`; `--decrease=N` supported) |
| `--set-sidetone <N>` | Set absolute sidetone level (`0–128`; `--set-sidetone=N` supported) |
| `--eq-profile <name>` | Validate and apply a saved equalizer profile for the active headset, updating the per-device cache (`--eq-profile=<name>` supported) |
| `--list-eq-profiles` | List saved equalizer profiles for the selected (or probed) device as `name<TAB>kind<TAB>N bands` |
| `--device <VID:PID>` | Target a specific headset by hex USB ID (e.g. `1038:12ad` or `0x1038:0x12ad`) |
| `--config` | Run interactive terminal configuration wizard |
| `--install-waybar-config` | Safely add `"custom/headsetcontrol"` to your Waybar config |
| `--test` | Run against HeadsetControl's simulated device (`--test-device`) |
| `-h`, `--help` | Show CLI usage and exit |

Unknown arguments, conflicting commands, invalid ranges, invalid or conflicting `--device` values and unknown equalizer profiles exit with code **2** instead of silently opening the TUI, making typos in Waybar `exec` lines immediately visible. For `--eq-profile`, a requested profile that cannot be found because the profiles file is unreadable or unparseable also exits with code **2**, while other valid profiles still apply when the file only produced warnings. Unsupported equalizer capabilities, missing equalizer metadata, validation failures, device/status errors, backend write failures and cache save failures exit with code **1**. `--list-eq-profiles` reports skipped entries or an unreadable/unparseable profiles file as warnings on stderr while listing valid profiles and still exits **0**. `--eq-profile` and `--list-eq-profiles` conflict with every other command; `--test` and `--device` remain modifiers.

### CLI Examples

```bash
# Waybar status JSON
headset-tui --waybar-status

# Adjust sidetone from scripts or media keys
headset-tui --increase 5
headset-tui --decrease=10
headset-tui --set-sidetone 64

# List and apply saved equalizer profiles
headset-tui --list-eq-profiles
headset-tui --eq-profile "Bass"

# Target one specific headset when multiple are connected
headset-tui --device 1038:12ad --waybar-status
headset-tui --device 0x1038:0x12ad --set-sidetone 64
headset-tui --device 1038:12ad --eq-profile "Vocal"
headset-tui --test --device f00b:a00c --list-eq-profiles
```

---

## Configuration

Configuration is stored at `~/.config/headset-tui/config.toml` and created automatically on first run. Named equalizer profiles are stored alongside it in `~/.config/headset-tui/profiles.toml` (see [Equalizer Profiles](#equalizer-profiles-f5--f6)).

Edit it in three ways:
1. **Inside the TUI** — Press `c` to open the Configuration modal (`↑`/`↓` or `Tab`/`Shift+Tab` to navigate, `PgUp`/`PgDn` to page by 5 rows, `Home`/`End` to jump, type a key or press `Enter` to capture `Space`/`Enter`/`F5`/`Ctrl+<key>`, `F2` to save, `Esc` to cancel; assigning a key already used by another action swaps both bindings). While the Configuration modal is open, the dynamic footer replaces the standard footer: the list shows `↑/↓ select`, `type a key to bind`, `Enter captures a key`, `Enter confirm`, `F2 save`, and `Esc cancel`; key capture shows `Press key`, `Esc cancel`, and `Alt/Super unsupported`; sidetone/preset editing shows `Enter confirm`, `Esc cancel edit`, and `F2 save`. Optional hints are dropped before the essential Enter/Esc hints on narrow or short terminals, and any prompts, messages, or save errors stay inside the modal above the footer.
2. **CLI wizard** — Run `headset-tui --config`.
3. **Manually** — Edit `~/.config/headset-tui/config.toml`:

```toml
default_sidetone = 64
presets = [0, 32, 64, 96, 128]
device = "1038:12ad" # Optional USB VID:PID (1-4 hex digits each, optional 0x prefix)

[keys]
dec1 = "a"
dec10 = "s"
inc1 = "d"
inc10 = "w"
full = "f"
none = "e"
config = "c"
device = "m"
device_select = "p"
verbose = "v"
help = "?"
quit = "q"
```

Selecting a headset with the picker (`p`) updates the `device` value above. Older config files without `device_select` keep working: they receive the default `p` binding when it is free, otherwise the first unused non-reserved lowercase letter so an existing legacy binding to `p` is not shadowed. An explicitly configured `device_select` is kept as-is, with conflicts reported as usual.

---

## Sidetone Persistence & Caching

Many headsets (including several Corsair models) support *writing* controls such as sidetone, lights, light color, notification sound, voice prompts, volume, volume limiter, ANC, EQ presets, custom and parametric equalizers, microphone controls, power-off time, Bluetooth settings, or ANC startup/button modes, but do not expose readable status back through HeadsetControl. `headset-tui` handles this transparently:

1. **Readable hardware state**: When HeadsetControl reports a `sidetone` or `headset_volume` object in `-o json`, the live device value is used and synced.
2. **Local state fallback**: Otherwise, `headset-tui` remembers the last successful value it wrote and restores sidetone on TUI startup:
   - `~/.cache/headset-tui-sidetone-level` — last set sidetone level
   - `~/.cache/headset-tui-sidetone-state` — Waybar `--toggle-sidetone` state
   - `~/.cache/headset-tui-device-state` — per-device TOML cache for `volume`, `anc`, `equalizer_preset`, `lights_on`, `volume_limiter`, `equalizer_curve`, `parametric_equalizer`, `equalizer_mode`, `light_color`, `notification_sound`, `voice_prompts`, `mic_volume`, `noise_filter`, `rotate_to_mute`, `mic_mute_led_brightness`, `inactive_time`, `bt_when_powered_on`, `bt_call_volume`, `anc_startup_mode`, and `anc_button_modes`
   - `~/.cache/headset-tui-lights-state` — legacy lights file, read only as a fallback for older caches and no longer written
3. **Per-device cache format**: `~/.cache/headset-tui-device-state` stores one table per headset keyed by its canonical USB ID (`vid:pid`), or `"unknown"` when the device reports no ID:

```toml
[devices."f00b:a00c"]
volume = 80
anc = 1
equalizer_preset = 2
lights_on = true
volume_limiter = true
equalizer_curve = [0.0, 2.0, 4.0, 2.0, 0.0, -2.0]
equalizer_mode = "custom"
parametric_equalizer = [
  { freq = 1000, gain = 2.0, q = 1.0, kind = "peaking" },
]
inactive_time = 15
bt_when_powered_on = true
bt_call_volume = 70
anc_startup_mode = 2
anc_button_modes = ["off", "anc"]
light_color = "1a2b3c"
notification_sound = true
voice_prompts = false
mic_volume = 64
noise_filter = 1
rotate_to_mute = false
mic_mute_led_brightness = 1
```

   `anc_startup_mode` is stored as a numeric index (`0` Off, `1` Noise cancelling, `2` Ambient, `3` Mode at power off). `anc_button_modes` is stored as the list of active mode names in the fixed order `off`, `anc`, `ambient`; an empty selection is rejected before any backend call, and unknown names are ignored when reading older or hand-edited files. `noise_filter` is stored as a numeric index (`0` = Off, `1` = Low, `2` = High), and colors are stored as lowercase hex without `#`.

   `equalizer_mode` is one of `preset`, `custom` or `parametric` and records what is currently active on the device; the stored `equalizer_curve` and `parametric_equalizer` entries are drafts that remain when switching modes. Old caches without `equalizer_mode` infer it on load: a present `equalizer_curve` means `custom`, otherwise a present `parametric_equalizer` means `parametric`, otherwise `preset`. Each write helper sets the corresponding mode only after a successful backend write (`write_equalizer_preset` sets `preset`, `write_equalizer_curve` sets `custom`, `write_parametric_equalizer` sets `parametric`), persists on success and rolls back on save failure; backend failures leave the cache unchanged.

   Older flat files (`volume`, `anc`, `equalizer_preset` at the top level) are migrated to the active device's entry on load and written back in the per-device format immediately at startup and on device switch, so later loads cannot migrate the old values to a different device; the migrated cache is also kept in memory and persisted on the next successful cache save if that immediate write fails. If an active device has no `lights_on` yet and the legacy `headset-tui-lights-state` file exists, its value is read as a fallback and persisted into the per-device cache on the next successful save. Missing or corrupt cache files fall back to defaults. Out-of-range values are clamped (`volume` and `mic_volume` to `0–128`, `mic_mute_led_brightness` to `0–3`, `inactive_time` to `0–90`, `bt_call_volume` to `0–100`), and invalid values, field types, or out-of-range enum indices are ignored per field without discarding the rest of the device entry or cache. The microphone fields, `light_color`, `notification_sound`, `voice_prompts`, `volume_limiter`, `equalizer_curve`, `parametric_equalizer`, and `equalizer_mode` use the same tolerant per-field handling, and malformed `anc_button_modes` values fall back to the unset default. Invalid or malformed equalizer fields become unset and mode inference still applies (custom curve, otherwise parametric draft, otherwise preset). Display defaults are not written until a successful write, and `--test` uses the same format with the `.test` suffix.
4. **Safety guard**: Devices without sidetone support are never written to, and failed writes leave cached state unchanged.

---

## Testing Without a Headset

Pass `--test` anywhere on the command line to run against HeadsetControl's simulated device (`--test-device`) without touching your real config or cache:

```bash
headset-tui --test                    # Launch TUI with simulated device
headset-tui --test --waybar-status    # Print Waybar JSON for simulated device
headset-tui --toggle-sidetone --test  # Toggle sidetone on simulated device
headset-tui --increase 5 --test       # Adjust sidetone on simulated device
headset-tui --config --test           # Edit isolated test config
headset-tui --test --device f00b:a00c --list-eq-profiles
headset-tui --test --device f00b:a00c --eq-profile "Bass"
```

| File / Target | Normal Mode | `--test` Mode |
|---|---|---|
| Headset | Real hardware | HeadsetControl mock (`--test-device`; accepts writes, does not persist device state) |
| Config | `~/.config/headset-tui/config.toml` | `~/.config/headset-tui/config.test.toml` |
| Equalizer profiles | `~/.config/headset-tui/profiles.toml` | `~/.config/headset-tui/profiles.test.toml` |
| Toggle state | `~/.cache/headset-tui-sidetone-state` | `~/.cache/headset-tui-sidetone-state.test` |
| Sidetone level | `~/.cache/headset-tui-sidetone-level` | `~/.cache/headset-tui-sidetone-level.test` |
| Lights state (legacy read-only fallback) | `~/.cache/headset-tui-lights-state` | `~/.cache/headset-tui-lights-state.test` |
| Device state (per device) | `~/.cache/headset-tui-device-state` | `~/.cache/headset-tui-device-state.test` |

- Requires a `headsetcontrol` build supporting `--test-device` (listed under `ADVANCED` in `headsetcontrol --help-all`).
- If real headsets are connected alongside the mock device, `headset-tui --test` automatically picks the mock device ID (e.g. `f00b:a00c`) unless `--device` or `device` in `config.test.toml` overrides it.
- In `--test` mode the picker (`p`) lists the devices reported by `--test-device` and marks the mock device `[mock]`; selecting a device persists it to `config.test.toml`.
- The simulated device accepts control writes (lights, light color, notification sound, voice prompts, volume, volume limiter, ANC, EQ presets, custom and parametric equalizers, mic volume, noise filter, rotate to mute, mute LED brightness, inactive time, Bluetooth when powered on, Bluetooth call volume, ANC startup mode, ANC button modes) and reports success, but it does not persist or read them back. `headset-tui` still stores successful writes in its isolated `.test` per-device cache, so the modal shows the last written values and nothing touches real hardware or real cache files; unit tests use `MockHeadset`, which records every call and can simulate write failures.

---

## Development

Hardware communication sits behind the `Headset` trait, allowing the entire UI and CLI to be tested deterministically with `headset::mock::MockHeadset`.

| Module | Responsibility |
|---|---|
| `src/cli.rs` | Argument parsing, `Mode` (`Normal`/`Test`), help output |
| `src/headset.rs` | HeadsetControl JSON protocol, `Headset` trait, real & mock backends |
| `src/waybar.rs` | Waybar JSON formatting, battery thresholds, multiline tooltips |
| `src/waybar_config.rs` | Safe, atomic JSONC Waybar config installer |
| `src/app.rs` | UI state, debounced sidetone writes, device writes, toggle & state persistence, equalizer profile apply |
| `src/equalizer.rs` | Equalizer metadata/preset parsing, argument formatting, validation |
| `src/eq_profiles.rs` | Named per-device equalizer profiles, tolerant loading, atomic saving |
| `src/config.rs` | Config/cache/profile paths, TOML serialization, `--config` wizard |
| `src/keybinding.rs` | Canonical keybinding parsing (`a`, `space`, `ctrl+n`, `f5`, `?`) |
| `src/input.rs` | Terminal key events to application actions |
| `src/config_editor.rs` | In-TUI configuration modal state & key capture |
| `src/device_editor.rs` | Capability-aware device controls modal state |
| `src/device_picker.rs` | Headset picker modal state |
| `src/color_picker.rs` | Light color palette, picker keyboard/mouse state, and shared layout/hit-test geometry |
| `src/ui/` | `ratatui` layout, gauges, overlays, modals, and dynamic footer hints (`footer.rs` builds prioritized footer rows) |
| `src/main.rs` | Entry point, CLI dispatch, and terminal event loop |

Run tests, clippy, and formatting checks:

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

---

## License

Licensed under the **GNU General Public License v3.0 or later** ([GPL-3.0-or-later](LICENSE)).
