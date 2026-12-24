<div align="center">

<img src="assets/icon.svg" alt="headset-tui logo" width="80" height="80" />

# headset-tui

**Linux wireless headset battery monitor and terminal UI for HeadsetControl, with optional Waybar integration**

[![Release](https://img.shields.io/github/v/release/Henriklmao/headset-tui?style=flat-square&color=0891b2)](https://github.com/Henriklmao/headset-tui/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/Henriklmao/headset-tui/rust.yml?style=flat-square&label=CI)](https://github.com/Henriklmao/headset-tui/actions/workflows/rust.yml)
[![AUR](https://img.shields.io/aur/version/headset-tui?style=flat-square&color=1793d1)](https://aur.archlinux.org/packages/headset-tui)
[![AUR git](https://img.shields.io/aur/version/headset-tui-git?style=flat-square&label=AUR%20git&color=1793d1)](https://aur.archlinux.org/packages/headset-tui-git)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/License-GPL--3.0--or--later-blue?style=flat-square)](LICENSE)

Control **sidetone, volume, ANC, custom and parametric equalizers, equalizer profiles, microphone settings, RGB lights, voice prompts, and Bluetooth options** from a fast **Rust + ratatui** TUI — standalone in any Linux terminal or paired with **Waybar** (Hyprland, Sway, River).

[Features](#features) · [Screenshots](#screenshots) · [Install](#install) · [Waybar](#waybar-setup) · [Usage](#quick-usage) · [Docs](#documentation)

<br />

<img src="docs/images/demo.gif" alt="headset-tui in action adjusting sidetone, toggling verbose diagnostics, opening device controls, picking an RGB light color, editing a parametric EQ Braille response curve, and switching to the custom 10-band equalizer" width="880" />

</div>

---

Works with USB and wireless gaming headsets supported by [HeadsetControl](https://github.com/Sapd/HeadsetControl#supported-devices), including Corsair, SteelSeries, Logitech, HyperX, Razer, and Roccat. Try every view without hardware using `headset-tui --test`.

## Features

- **Real-time sidetone gauge (`0–128`)** — smooth debounced writes with 5 configurable presets (`1`–`5`).
- **Capability-aware device controls (`m`)** — lights, interactive RGB light color picker (palette + `#RRGGBB` hex, keyboard & mouse), notification sound, voice prompts, volume, volume limiter, ANC modes, mic volume, noise filter, rotate-to-mute, mute LED, inactive timer, Bluetooth settings, ANC startup/button modes, and read-only mic status. Unsupported controls stay hidden.
- **Custom & parametric equalizers** — 10-band bar chart and structured RBJ biquad parametric editor with a live Unicode Braille frequency response curve.
- **Saved equalizer profiles (`F5`/`F6`, CLI)** — per-device profiles stored in `profiles.toml`, with `--list-eq-profiles` and `--eq-profile <name>` for scripts.
- **Multi-device support (`p`, `--device`)** — switch headsets interactively or pin a USB `VID:PID`.
- **Optional Waybar module** — color-coded Nerd Font battery icon, multiline hover tooltip, scroll-wheel sidetone, and right-click toggle.
- **In-app keybindings & diagnostics (`c`, `?`, `v`)** — live key capture, duplicate swapping, scrollable key help, battery voltage, Chatmix, and capability list.
- **Local state cache & `NO_COLOR`** — remembers write-only controls per device across restarts and follows your terminal palette.

## Screenshots

### Waybar Module & Tooltip

<img src="docs/images/waybar-tooltip.png" alt="Waybar battery indicator module with multiline hover tooltip showing percentage, device name, remaining time, and mic mute state" width="760" />

### TUI Views

<table>
  <tr>
    <td width="50%" align="center">
      <strong>Main View</strong><br />
      <img src="docs/images/tui-main.png" alt="headset-tui main view showing battery status, remaining time, sidetone gauge, and wide footer" />
    </td>
    <td width="50%" align="center">
      <strong>Device Controls (<code>m</code>)</strong><br />
      <img src="docs/images/tui-device-controls.png" alt="headset-tui device controls modal grouped into Lights and sound, Audio, Microphone, and Power and Bluetooth sections" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Parametric Equalizer</strong><br />
      <img src="docs/images/tui-equalizer-parametric.png" alt="headset-tui parametric equalizer editor showing a live Unicode Braille frequency response curve and Freq, Gain, Q, and Type fields" />
    </td>
    <td width="50%" align="center">
      <strong>Custom Equalizer</strong><br />
      <img src="docs/images/tui-equalizer-custom.png" alt="headset-tui custom 10-band equalizer bar chart editor with colorblind-friendly band colors" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Light Color Picker</strong><br />
      <img src="docs/images/tui-color-picker.png" alt="headset-tui interactive RGB light color picker showing an 8x5 palette grid, live hex preview swatch, and mouse support" />
    </td>
    <td width="50%" align="center">
      <strong>Verbose Status (<code>v</code>)</strong><br />
      <img src="docs/images/tui-verbose.png" alt="headset-tui verbose status panel showing battery voltage, sidetone source, Chatmix, and wrapped capabilities" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Configuration (<code>c</code>)</strong><br />
      <img src="docs/images/tui-config.png" alt="headset-tui configuration modal for default sidetone, presets, and keybindings" />
    </td>
    <td width="50%" align="center">
      <strong>Key Help (<code>?</code>)</strong><br />
      <img src="docs/images/tui-help.png" alt="headset-tui dynamic key help overlay listing fixed shortcuts and configured bindings" />
    </td>
  </tr>
</table>

See [Headset Picker](docs/images/tui-picker.png) as well.

## Requirements

- [HeadsetControl](https://github.com/Sapd/HeadsetControl) in `PATH` with udev rules for your headset.
- A [Nerd Font](https://www.nerdfonts.com/) in your terminal (and Waybar, if used) for headset and battery icons.
- Waybar *(optional — the TUI and CLI run standalone on any Linux desktop)*.

## Install

### Arch Linux (AUR)

```bash
yay -S headset-tui       # source build
yay -S headset-tui-bin   # prebuilt binary
yay -S headset-tui-git   # latest git commit
```

`paru` works identically. AUR packages install the binary, desktop entry, and icons without touching your Waybar config.

### AppImage (any Linux distro)

Download the latest `headset-tui-v*.AppImage` from [GitHub Releases](https://github.com/Henriklmao/headset-tui/releases):

```bash
chmod +x headset-tui-v*.AppImage
./headset-tui-v*.AppImage --help
```

### Build from source (Cargo)

```bash
git clone https://github.com/Henriklmao/headset-tui.git
cd headset-tui
cargo build --release
sudo install -Dm 755 target/release/headset-tui /usr/bin/headset-tui
```

Run `./install.sh` instead of `sudo install` to install to `~/.local/bin/headset-tui`.

## Waybar Setup

Run the built-in installer as your **normal user** (never with `sudo`):

```bash
headset-tui --install-waybar-config
```

It edits `~/.config/waybar/config.jsonc` (or `config.json` / `config`) atomically, keeps a `.bak` backup, detects `alacritty`/`kitty`/`$TERMINAL`, and adds `custom/headsetcontrol` to `modules-right`. Reload Waybar afterward.

For manual JSONC config, CSS classes, and battery thresholds, see [docs/cli-and-waybar.md](docs/cli-and-waybar.md).

## Quick Usage

```bash
headset-tui                     # Launch interactive TUI
headset-tui --test              # Try with HeadsetControl's simulated device
headset-tui --waybar-status     # Print Waybar JSON
headset-tui --increase 5        # Raise sidetone (1-128)
headset-tui --toggle-sidetone   # Toggle sidetone on/off
headset-tui --list-eq-profiles  # List saved EQ profiles
headset-tui --eq-profile Bass   # Apply a saved EQ profile
```

| Keys | Action |
|---|---|
| `←`/`→` or `h`/`l` or `-`/`+` or `a`/`d` | Sidetone `±1` |
| `↑`/`↓` or `k`/`j` or `w`/`s` | Sidetone `±10` |
| `1`–`5`, `f`, `e` | Presets, full (`128`), none (`0`) |
| `m` / `p` / `v` | Device controls / headset picker / verbose status |
| `c` / `?` / `q` or `Esc` | Config / key help / quit |

## Documentation

- [Device Controls & Equalizer](docs/device-controls.md) — controls modal, custom and parametric EQ editors, saved profiles (`F5`/`F6`), and metadata fallbacks.
- [CLI & Waybar Reference](docs/cli-and-waybar.md) — all flags, exit codes, EQ profile CLI, Waybar JSONC config, CSS classes, and battery thresholds.
- [Configuration & Caching](docs/configuration.md) — `config.toml`, keybindings, `NO_COLOR`, small terminals, per-device state cache, and `--test` mode.
- [Development](docs/development.md) — module map, `MockHeadset`, tests, linting, and screenshot guidelines.

## License

[GPL-3.0-or-later](LICENSE)
