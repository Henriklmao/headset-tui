# Configuration & Caching

Settings live at `~/.config/headset-tui/config.toml` and are created automatically on first run. Named equalizer profiles live alongside it in `~/.config/headset-tui/profiles.toml` (see [Device Controls & Equalizer](device-controls.md#saved-equalizer-profiles-f5--f6)).

Edit settings via the TUI (`c`), the CLI wizard (`headset-tui --config`), or directly in TOML.

<img src="images/tui-config.png" alt="headset-tui configuration modal for default sidetone, presets, and keybindings" width="760" />

## `config.toml`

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

- In the `c` modal, navigate with `↑`/`↓`, `Tab`/`Shift+Tab`, `PgUp`/`PgDn`, or `Home`/`End`. Type a key or press `Enter` to capture (`Space`, `Enter`, `F5`, `Ctrl+<key>`; `Alt`/`Super` are unsupported). Assigning a key already in use swaps both bindings. Press `F2` to save or `Esc` to cancel.
- Older configs missing `device_select` default to `p` when free, otherwise the first unused non-reserved lowercase letter.
- Reserved fixed keys cannot be reassigned: `h`, `j`, `k`, `l`, `+`, `-`, and `1`–`5`.

## Key Help & Headset Picker

<table>
  <tr>
    <td width="50%" align="center">
      <strong>Key Help Overlay (<code>?</code>)</strong><br />
      <img src="images/tui-help.png" alt="headset-tui key help overlay listing fixed and configured shortcuts" />
    </td>
    <td width="50%" align="center">
      <strong>Headset Picker (<code>p</code>)</strong><br />
      <img src="images/tui-picker.png" alt="headset-tui headset picker showing Test Device and Corsair HS70 Pro" />
    </td>
  </tr>
</table>

- **Key Help (`?`):** shows fixed shortcuts and active bindings; scrolls on short terminals. Close with `Esc`, `?`, or `Enter`.
- **Headset Picker (`p`):** lists reported devices with `*` on the active headset, `[vid:pid]`, battery state, and `[mock]` in `--test` mode. The cursor starts on the active device. Selecting a device updates `device` in `config.toml` while keeping other settings intact (`--device` still overrides for a single run; `--test` always starts on the mock device unless `--device` is passed). If the config is unreadable or invalid, it is left untouched and the switch applies for the current session only.

## Terminal Size, Dynamic Footer & Colors

- Minimum terminal size is `40x12`; smaller windows show `Terminal too small — need at least 40x12`.
- When any modal, popup, or Key Help overlay is open, the main footer is replaced by centered, state-specific dynamic hints reserved below the modal (optional hints drop from the end on narrow/short terminals so essential `Enter`/`Esc` hints stay visible without wrapping bullets).
- The TUI uses standard ANSI terminal colors through a semantic theme (accent, heading, muted, read-only, error/success/warning, axis, and an Okabe-Ito-inspired 6-color equalizer band palette) so it works on both light and dark themes. Only the light color picker emits explicit RGB colors.
- Set `NO_COLOR=1` (any non-empty value) to disable all colors while keeping bold, dim, reverse-video, Braille, `◆`, and picker swatch glyph cues.
- Terminal mouse capture is enabled while the TUI runs (used by the light color picker grid mode) and restored before raw-mode and alternate-screen cleanup on exit.

## Per-Device State Cache

Many headsets accept writes without exposing readable status back through HeadsetControl. When live read-back (`sidetone`, `headset_volume`) is unavailable, `headset-tui` remembers the last successful value locally:

| File | Purpose |
|---|---|
| `~/.cache/headset-tui-sidetone-level` | Last set sidetone level |
| `~/.cache/headset-tui-sidetone-state` | Waybar `--toggle-sidetone` state |
| `~/.cache/headset-tui-device-state` | Per-device TOML cache for controls and EQ drafts |
| `~/.cache/headset-tui-lights-state` | Legacy read-only lights fallback (no longer written) |

Example `~/.cache/headset-tui-device-state` entry (keyed by canonical `vid:pid` or `unknown`):

```toml
[devices."f00b:a00c"]
volume = 80
anc = 1
equalizer_preset = 2
lights_on = true
volume_limiter = true
light_color = "1a2b3c"
notification_sound = true
voice_prompts = false
mic_volume = 64
noise_filter = 1
rotate_to_mute = false
mic_mute_led_brightness = 1
inactive_time = 15
bt_when_powered_on = true
bt_call_volume = 70
anc_startup_mode = 2
anc_button_modes = ["off", "anc"]
equalizer_mode = "custom"
equalizer_curve = [0.0, 2.0, 4.0, 2.0, 0.0, -2.0]
parametric_equalizer = [
  { freq = 1000, gain = 2.0, q = 1.0, kind = "peaking" },
]
```

- `noise_filter`: `0` Off, `1` Low, `2` High.
- `anc_startup_mode`: `0` Off, `1` Noise cancelling, `2` Ambient, `3` Mode at power off.
- `equalizer_mode`: `preset`, `custom`, or `parametric` (inferred from saved drafts on older caches).
- Out-of-range values are clamped, malformed fields are ignored individually without dropping the rest of the device entry, and legacy flat files migrate automatically on load.

## Test Mode (`--test`)

Pass `--test` with any command to use HeadsetControl's simulated device (`--test-device`, listed under `ADVANCED` in `headsetcontrol --help-all`) with isolated files:

| Target | Normal Mode | `--test` Mode |
|---|---|---|
| Config | `~/.config/headset-tui/config.toml` | `~/.config/headset-tui/config.test.toml` |
| EQ profiles | `~/.config/headset-tui/profiles.toml` | `~/.config/headset-tui/profiles.test.toml` |
| Toggle state | `~/.cache/headset-tui-sidetone-state` | `~/.cache/headset-tui-sidetone-state.test` |
| Sidetone level | `~/.cache/headset-tui-sidetone-level` | `~/.cache/headset-tui-sidetone-level.test` |
| Device state | `~/.cache/headset-tui-device-state` | `~/.cache/headset-tui-device-state.test` |
| Lights fallback | `~/.cache/headset-tui-lights-state` | `~/.cache/headset-tui-lights-state.test` |

If real headsets are connected alongside the mock device, `--test` automatically selects the mock device (e.g. `f00b:a00c`) and hides the connected devices from the device list and picker, even if `config.test.toml` names another device; pass `--device` explicitly to target a different device with the test files. The mock device accepts writes without persisting them and keeps reporting its initial sidetone reading, so `headset-tui` remembers the last level set in the `.test` cache instead of overwriting it from device reads.
