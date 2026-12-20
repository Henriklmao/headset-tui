<div align="center">

<img src="assets/icon.svg" alt="headset-tui logo" width="84" height="84" />

# headset-tui

**Wireless headset battery indicator & interactive Linux headset TUI powered by HeadsetControl, with optional Waybar support**

[![Release](https://img.shields.io/github/v/release/Henriklmao/headset-tui?style=flat-square&color=0891b2)](https://github.com/Henriklmao/headset-tui/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/Henriklmao/headset-tui/rust.yml?style=flat-square&label=CI)](https://github.com/Henriklmao/headset-tui/actions/workflows/rust.yml)
[![AUR](https://img.shields.io/aur/version/headset-tui?style=flat-square&color=1793d1)](https://aur.archlinux.org/packages/headset-tui)
[![AUR git](https://img.shields.io/aur/version/headset-tui-git?style=flat-square&label=AUR%20git&color=1793d1)](https://aur.archlinux.org/packages/headset-tui-git)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/License-GPL--3.0--or--later-blue?style=flat-square)](LICENSE)

Monitor wireless gaming headset battery status and control **sidetone, volume, ANC, equalizer presets, microphone controls, RGB lights, light color, notification sounds, and voice prompts** from a fast **Rust + ratatui** terminal UI — standalone in any Linux terminal or optionally integrated into **Waybar** (Hyprland, Sway, River, and other Wayland compositors).

[Features](#features) • [Screenshots](#screenshots) • [Installation](#installation) • [Waybar Setup](#waybar-setup) • [TUI & Controls](#interactive-tui--controls) • [CLI Reference](#cli-reference) • [Configuration](#configuration) • [Development](#development)

<br />

<img src="docs/TUI.png" alt="headset-tui interactive terminal UI showing wireless headset battery status, remaining time, and sidetone gauge" width="860" />

</div>

---

## Overview

**headset-tui** provides a fast, keyboard-driven frontend for [HeadsetControl](https://github.com/Sapd/HeadsetControl) in your Linux terminal — with optional **Waybar** integration. Instead of running one-off CLI commands to check battery percentage or adjust sidetone, you get:

1. **An interactive terminal UI (TUI)** built with Rust and [ratatui](https://ratatui.rs/) for real-time battery monitoring, sidetone control, configurable presets, capability-aware device controls (lights, light color, notification sound, voice prompts, volume, ANC, equalizer presets, microphone controls, power/Bluetooth settings, mic status), a headset picker, and in-app keybinding configuration.
2. **Optional Waybar module support** with color-coded Nerd Font battery icons, rich multiline hover tooltips (device name, remaining battery time, time to full charge, and microphone mute state), scroll-wheel sidetone adjustment, and right-click sidetone toggling.

> **Hardware support:** Works with all USB and wireless headsets supported by [HeadsetControl](https://github.com/Sapd/HeadsetControl#supported-devices) (including Corsair, SteelSeries, Logitech, HyperX, Razer, Roccat, and more). You can also try every feature without hardware using `--test`.

---

## Features

- **Optional Waybar Battery Status & Tooltip** — Color-coded Nerd Font icon in Waybar (blue while charging, green >50%, yellow 15–50%, red <15%) with a multiline tooltip showing battery percentage, device name, remaining/full-charge time, and mic mute state. Automatically hides from Waybar when no headset is available.
- **Interactive Sidetone Gauge (`0–128`)** — Smooth real-time adjustment with debounced device writes: held keys update the TUI immediately and send only the final level to your headset.
- **5 Configurable Sidetone Presets** — Jump instantly with keys `1`–`5` (default `0, 32, 64, 96, 128`), customizable in the TUI or via `--config`.
- **Capability-Aware Device Controls (`m`)** — Toggle **lights**, set the **light color** (`#RRGGBB`), toggle **notification sound** and **voice prompts**, set **volume** (`0–128`), cycle **ANC** modes (`Off` → `Noise cancelling` → `Ambient`), switch **equalizer presets**, set **microphone volume** (`0–128`), cycle the **microphone noise filter** (`Off` → `Low` → `High`), toggle **rotate to mute**, set **microphone mute LED brightness** (`0–3`), set **inactive time** (`0–90` min), toggle **Bluetooth when powered on**, set **Bluetooth call volume** (`0–100`), cycle **ANC startup mode**, edit **ANC button modes** in a checkbox subview, and view read-only **microphone mute / attachment status**. Unsupported controls are hidden automatically.
- **Verbose Diagnostics (`v`)** — View battery state, voltage when reported, active mode, sidetone support and source, remaining/full time, key status, read-only **Chatmix** dial position, and a wrapped list of reported capabilities when available.
- **In-TUI Configuration & Key Help (`c` / `?`)** — Rebind keys interactively with live key capture, automatic duplicate swapping, and a dynamic key-help overlay.
- **Waybar Scroll & Script CLI** — `--increase`, `--decrease`, `--set-sidetone`, and `--toggle-sidetone` for Waybar scroll handlers, keybindings, and automation scripts.
- **Multi-Device Selection (`p` / `--device`)** — Pick a connected headset in the TUI with `p`; the choice is saved to `config.toml`. You can also target a specific headset by USB `VID:PID` via `--device` or `config.toml`.
- **Per-Device Sidetone & State Persistence** — Remembers sidetone globally and lights, light color, notification sound, voice prompts, volume, ANC, EQ preset, microphone volume, noise filter, rotate-to-mute, mute LED brightness, inactive time, Bluetooth settings, and ANC startup/button modes per device across restarts for headsets that do not support hardware read-back (such as many Corsair models).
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
      <sub>Lights, light color, sounds, Volume, ANC, EQ presets, Mic controls, power/Bluetooth controls, and Mic status</sub><br /><br />
      <img src="docs/tui-device-controls.png" alt="headset-tui device controls modal showing Lights, light color, notification sound, voice prompts, Volume, ANC, Equalizer Preset, Microphone controls, power and Bluetooth controls, and Microphone status" />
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

### Device Controls Modal (`m`)

Shows the connected headset name and only the controls and sensors supported by that device:

- **Lights (`On` / `Off`)**: Press `Enter` or `Space` to toggle LEDs.
- **Light Color (`#rrggbb`)**: Press `Enter` to edit the hex color. The current value is prefilled and the first typed hex digit replaces it; an optional leading `#` and non-hex characters are ignored while typing, `Backspace` deletes, `Enter` confirms, and `Esc` cancels the edit (a second `Esc` closes the modal). Incomplete input shows `Light color must be 6 hex digits (RRGGBB)` and keeps editing; unchanged colors are not written. Writing a color turns the lights on (HeadsetControl lets `--light-color` win over `-l`), so the Lights row and cache update to `On` after a successful write. The display falls back to `#ffffff` when no color is cached.
- **Notification Sound (`On` / `Off`)**: Press `Enter` or `Space` to toggle notification sounds (HeadsetControl `-n 0|1`).
- **Voice Prompts (`On` / `Off`)**: Press `Enter` or `Space` to toggle voice prompts (HeadsetControl `-v 0|1`).
- **Volume (`0–128`)**: Press `Enter` to enter digits (`Enter` confirms, `Esc` cancels). Prefers a live reading from the device when reported.
- **ANC (`Off` / `Noise cancelling` / `Ambient`)**: Press `Enter` or `Space` to cycle modes.
- **Equalizer Preset (`<Name> (i/N)`)**: Press `Enter` or `Space` to cycle reported preset names (falls back to `Preset 1..N`).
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

Numeric rows (`Volume`, `Mic volume`, `Inactive time`, and `BT call volume`) share the inline digit editor: the first typed digit replaces the prefilled value, `Backspace` deletes a digit, out-of-range input is rejected with a range message, `Enter` confirms, and `Esc` cancels only the edit. Toggle and cycle rows (`Lights`, `Notification sound`, `Voice prompts`, `ANC`, `Equalizer preset`, `Mic noise filter`, `Rotate to mute`, `Mic mute LED`, `Bluetooth when powered on`, `ANC startup mode`, and `ANC button modes`) use `Enter` or `Space`; `Light color` uses the separate hex editor described above. Navigate with `↑`/`↓` or `Tab`/`Shift+Tab`, jump with `Home`/`End`, and close with `Esc`. Unchanged values are skipped, failed writes keep cached state untouched, and background status refreshes pause while the modal (including subviews) is open. Display defaults (`64`, `Off`, `Off`, `1`, `Never`, `Off`, `50/100`) are used only until a value is written or loaded from the cache.

### Verbose Status Panel (`v`)

Verbose mode expands the status panel with diagnostics that are shown only in the TUI; Waybar output and tooltips stay unchanged:

- Battery voltage (`Voltage: 3650 mV`) when HeadsetControl reports it.
- Reported capabilities as a counted, comma-separated list (`Capabilities (25): ...`) wrapped to the panel width. Empty capability lists are omitted, long lists stay inside the panel on narrow terminals, and the main gauge and footer stay usable on small terminals.

### Headset Picker (`p`)

When multiple headsets are reported by HeadsetControl, press `p` to open the headset picker:

- Lists every reported device with the active device marked by `*`, product and vendor names, `[vid:pid]` (or `[no USB ID]` when missing), and battery state (for example `42% Medium`) when available.
- In `--test` mode the mock device is marked `[mock]`.
- Navigate with `↑`/`↓`, `Tab`/`Shift+Tab`, or `Home`/`End`; press `Enter` to switch and `Esc` to close. A device without a USB ID cannot be selected (`Device has no USB ID`), and an empty list shows `No supported headset found`.
- Selecting a device saves it as `device = "vid:pid"` in `config.toml` for future runs and switches the headset, sidetone behavior, and per-device cache for the current session. A `--device` CLI flag still overrides the config for that invocation, but picking a device in the TUI writes the choice into the config for later runs. If saving the config fails, the error stays visible in the picker while the switch still applies for the session.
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
| `--device <VID:PID>` | Target a specific headset by hex USB ID (e.g. `1038:12ad` or `0x1038:0x12ad`) |
| `--config` | Run interactive terminal configuration wizard |
| `--install-waybar-config` | Safely add `"custom/headsetcontrol"` to your Waybar config |
| `--test` | Run against HeadsetControl's simulated device (`--test-device`) |
| `-h`, `--help` | Show CLI usage and exit |

Unknown arguments, conflicting commands, invalid ranges, and conflicting `--device` values exit with code **2** instead of silently opening the TUI, making typos in Waybar `exec` lines immediately visible.

### CLI Examples

```bash
# Waybar status JSON
headset-tui --waybar-status

# Adjust sidetone from scripts or media keys
headset-tui --increase 5
headset-tui --decrease=10
headset-tui --set-sidetone 64

# Target one specific headset when multiple are connected
headset-tui --device 1038:12ad --waybar-status
headset-tui --device 0x1038:0x12ad --set-sidetone 64
```

---

## Configuration

Configuration is stored at `~/.config/headset-tui/config.toml` and created automatically on first run.

Edit it in three ways:
1. **Inside the TUI** — Press `c` to open the Configuration modal (`↑`/`↓` or `Tab`/`Shift+Tab` to navigate, type a key or press `Enter` to capture `Space`/`Enter`/`F5`/`Ctrl+<key>`, `F2` to save, `Esc` to cancel; assigning a key already used by another action swaps both bindings).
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

Selecting a headset with the picker (`p`) updates the `device` value above. Older config files without `device_select` keep working and receive the default `p` binding.

---

## Sidetone Persistence & Caching

Many headsets (including several Corsair models) support *writing* controls such as sidetone, lights, light color, notification sound, voice prompts, volume, ANC, EQ presets, microphone controls, power-off time, Bluetooth settings, or ANC startup/button modes, but do not expose readable status back through HeadsetControl. `headset-tui` handles this transparently:

1. **Readable hardware state**: When HeadsetControl reports a `sidetone` or `headset_volume` object in `-o json`, the live device value is used and synced.
2. **Local state fallback**: Otherwise, `headset-tui` remembers the last successful value it wrote and restores sidetone on TUI startup:
   - `~/.cache/headset-tui-sidetone-level` — last set sidetone level
   - `~/.cache/headset-tui-sidetone-state` — Waybar `--toggle-sidetone` state
   - `~/.cache/headset-tui-device-state` — per-device TOML cache for `volume`, `anc`, `equalizer_preset`, `lights_on`, `inactive_time`, `bt_when_powered_on`, `bt_call_volume`, `anc_startup_mode`, `anc_button_modes`, `light_color`, `notification_sound`, `voice_prompts`, `mic_volume`, `noise_filter`, `rotate_to_mute`, and `mic_mute_led_brightness`
   - `~/.cache/headset-tui-lights-state` — legacy lights file, read only as a fallback for older caches and no longer written
3. **Per-device cache format**: `~/.cache/headset-tui-device-state` stores one table per headset keyed by its canonical USB ID (`vid:pid`), or `"unknown"` when the device reports no ID:

```toml
[devices."f00b:a00c"]
volume = 80
anc = 1
equalizer_preset = 2
lights_on = true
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

   `anc_startup_mode` is stored as a numeric index (`0` Off, `1` Noise cancelling, `2` Ambient, `3` Mode at power off). `anc_button_modes` is stored as the list of active mode names in the fixed order `off`, `anc`, `ambient`; an empty selection is rejected before any backend call, and unknown names are ignored when reading older or hand-edited files. `noise_filter` is stored as a numeric index (`0` = Off, `1` = Low, `2` = High), and colors are stored as lowercase hex without `#`. Older flat files (`volume`, `anc`, `equalizer_preset` at the top level) are migrated to the active device's entry on load. If an active device has no `lights_on` yet and the legacy `headset-tui-lights-state` file exists, its value is read as a fallback and persisted into the per-device cache on the next successful save. Missing or corrupt cache files fall back to defaults. Out-of-range values are clamped (`volume` and `mic_volume` to `0–128`, `mic_mute_led_brightness` to `0–3`, `inactive_time` to `0–90`, `bt_call_volume` to `0–100`), and invalid values, field types, or out-of-range enum indices are ignored per field without discarding the rest of the device entry or cache. The microphone fields and `light_color` use the same tolerant per-field handling, and malformed `anc_button_modes` values fall back to the unset default. Display defaults are not written until a successful write, and `--test` uses the same format with the `.test` suffix.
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
```

| File / Target | Normal Mode | `--test` Mode |
|---|---|---|
| Headset | Real hardware | HeadsetControl mock (`--test-device`; accepts writes, does not persist device state) |
| Config | `~/.config/headset-tui/config.toml` | `~/.config/headset-tui/config.test.toml` |
| Toggle state | `~/.cache/headset-tui-sidetone-state` | `~/.cache/headset-tui-sidetone-state.test` |
| Sidetone level | `~/.cache/headset-tui-sidetone-level` | `~/.cache/headset-tui-sidetone-level.test` |
| Lights state (legacy read-only fallback) | `~/.cache/headset-tui-lights-state` | `~/.cache/headset-tui-lights-state.test` |
| Device state (per device) | `~/.cache/headset-tui-device-state` | `~/.cache/headset-tui-device-state.test` |

- Requires a `headsetcontrol` build supporting `--test-device` (listed under `ADVANCED` in `headsetcontrol --help-all`).
- If real headsets are connected alongside the mock device, `headset-tui --test` automatically picks the mock device ID (e.g. `f00b:a00c`) unless `--device` or `device` in `config.test.toml` overrides it.
- In `--test` mode the picker (`p`) lists the devices reported by `--test-device` and marks the mock device `[mock]`; selecting a device persists it to `config.test.toml`.
- The simulated device accepts control writes (lights, light color, notification sound, voice prompts, volume, ANC, EQ presets, mic volume, noise filter, rotate to mute, mute LED brightness, inactive time, Bluetooth when powered on, Bluetooth call volume, ANC startup mode, ANC button modes) and reports success, but it does not persist or read them back. `headset-tui` still stores successful writes in its isolated `.test` per-device cache, so the modal shows the last written values and nothing touches real hardware or real cache files; unit tests use `MockHeadset`, which records every call and can simulate write failures.

---

## Development

Hardware communication sits behind the `Headset` trait, allowing the entire UI and CLI to be tested deterministically with `headset::mock::MockHeadset`.

| Module | Responsibility |
|---|---|
| `src/cli.rs` | Argument parsing, `Mode` (`Normal`/`Test`), help output |
| `src/headset.rs` | HeadsetControl JSON protocol, `Headset` trait, real & mock backends |
| `src/waybar.rs` | Waybar JSON formatting, battery thresholds, multiline tooltips |
| `src/waybar_config.rs` | Safe, atomic JSONC Waybar config installer |
| `src/app.rs` | UI state, debounced sidetone writes, toggle & state persistence |
| `src/config.rs` | Config/cache paths, TOML serialization, `--config` wizard |
| `src/keybinding.rs` | Canonical keybinding parsing (`a`, `space`, `ctrl+n`, `f5`, `?`) |
| `src/input.rs` | Terminal key events to application actions |
| `src/config_editor.rs` | In-TUI configuration modal state & key capture |
| `src/device_editor.rs` | Capability-aware device controls modal state |
| `src/device_picker.rs` | Headset picker modal state |
| `src/ui.rs` | `ratatui` layout, gauges, overlays, and modals |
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
