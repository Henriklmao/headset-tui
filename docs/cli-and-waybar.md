# CLI & Waybar Reference

## CLI Flags

| Command / Flag | Description |
|---|---|
| `headset-tui` | Launch the interactive TUI |
| `--waybar-status` | Print single-line Waybar JSON (`text`, `class`, `tooltip`) |
| `--toggle-sidetone` | Toggle sidetone between `0` and `default_sidetone` / last level |
| `--increase [N]` | Increase sidetone by `N` (`1–128`, default `1`; `--increase=N` supported) |
| `--decrease [N]` | Decrease sidetone by `N` (`1–128`, default `1`; `--decrease=N` supported) |
| `--set-sidetone <N>` | Set sidetone to `N` (`0–128`; `--set-sidetone=N` supported) |
| `--eq-profile <name>` | Validate and apply a saved equalizer profile (`--eq-profile=<name>` supported) |
| `--list-eq-profiles` | List saved equalizer profiles as `name<TAB>kind<TAB>N bands` |
| `--device <VID:PID>` | Modifier: target a headset by hex USB ID (e.g. `1038:12ad` or `0x1038:0x12ad`) |
| `--config` | Run interactive terminal configuration wizard |
| `--install-waybar-config` | Atomically add `custom/headsetcontrol` to your Waybar config |
| `--test` | Modifier: run against HeadsetControl's simulated device (`--test-device`) |
| `-h`, `--help` | Show CLI usage and exit |

`--test` and `--device` are modifiers and can appear anywhere. All other flags select one command and conflict with each other.

### Exit Codes

| Code | Meaning |
|---|---|
| `0` | Success (including `--list-eq-profiles` when empty or reporting warnings) |
| `1` | Device/status error, missing capability or custom EQ metadata, validation failure, write failure, or cache save failure |
| `2` | Unknown argument, conflicting commands, invalid range/device, or `--eq-profile` not found (including unreadable/unparseable profiles file) |

### Examples

```bash
# Waybar JSON output
headset-tui --waybar-status

# Adjust sidetone from keybindings or scripts
headset-tui --increase 5
headset-tui --decrease=10
headset-tui --set-sidetone 64

# Equalizer profiles
headset-tui --list-eq-profiles
headset-tui --eq-profile "Bass"

# Target a specific headset
headset-tui --device 1038:12ad --waybar-status
headset-tui --device 1038:12ad --eq-profile "Vocal"

# Simulated device
headset-tui --test --device f00b:a00c --list-eq-profiles
```

### Equalizer Profile CLI Notes

- `--list-eq-profiles` resolves the device from `--device` or `config.toml`. When neither is set, it probes HeadsetControl for the reported USB ID (falling back to `unknown`). Warnings print to stderr; valid profiles still print and exit `0`.
- `--eq-profile <name>` probes the active headset, validates the profile against its capabilities and EQ metadata, writes it via HeadsetControl, updates the per-device cache under the USB ID reported by HeadsetControl, and prints e.g. `Applied equalizer profile "Bass" (custom, 3 bands)`.

## Waybar Integration

<img src="images/waybar-tooltip.png" alt="Waybar headset battery module with multiline hover tooltip" width="760" />

### Automatic Setup

Run as your normal user (never with `sudo`):

```bash
headset-tui --install-waybar-config
```

Searches `~/.config/waybar/` for `config.jsonc`, `config.json`, or `config`, appends `custom/headsetcontrol` to `modules-right` if missing, auto-detects `alacritty`/`kitty`/`$TERMINAL`, writes atomically, and keeps a `.bak` backup. Reload Waybar to apply. (`./install-waybar-config.sh` wraps the same command.)

### Manual JSONC Snippet

```jsonc
{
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

### CSS Classes & Battery Thresholds

Style `#custom-headsetcontrol` in `~/.config/waybar/style.css`:

| State / Level | CSS Class | Icon Color | Tooltip |
|---|---|---|---|
| Charging | `headset-charging` | `#0066ff` | `󰂄 Charging` + device, time to full, mic state |
| Good (`> 50%`) | `headset-good` | `#90ee90` | `󱊣 <level>%` + device, remaining time, mic state |
| Medium (`15–50%`) | `headset-medium` | `#ffff00` | `󱊢 <level>%` + device, remaining time, mic state |
| Low (`< 15%`) | `headset-low` | `#ff0000` | `󱊡 <level>%` + device, remaining time, mic state |
| Unavailable | `headset-unavailable` | *(hidden)* | Empty `text` |
| Not found | `headset-error` | `#ff0000` | `Headset not found` / `Test device not available` |
