# headset-tui

[HeadsetControl](https://github.com/Sapd/HeadsetControl) integration for [Waybar](https://github.com/Alexays/Waybar).

A simple Rust and [ratatui](https://ratatui.rs/) based integration of HeadsetControl features into Waybar. Shows wireless headphone battery status with colored icons and provides an interactive TUI for sidetone control.

![Screenshot of TUI interface](docs/TUI.png "Interactive TUI for sidetone control")

> Only works with headphones supported by HeadsetControl. See: [the official repo](https://github.com/Sapd/HeadsetControl/tree/master?tab=readme-ov-file#supported-devices)

## Features

- **Battery Display** - Shows battery percentage with color-coded icons (green >50%, yellow 15-50%, red <15%) and optional remaining/full-charge time when reported by HeadsetControl
- **Battery Time Details** - The TUI battery line appends the compact remaining time (`2h 24m left`) and the verbose panel lists `Remaining:`/`Full in:`; the Waybar tooltip is multiline with battery status, device name and available times
- **Sidetone Control** - Interactive TUI to adjust sidetone levels (0-128); held
  keys update the gauge immediately and send only the final level to the device
- **Sidetone Presets** - Keys `1`-`5` jump to five configurable presets
  (default `0, 32, 64, 96, 128`), editable in the config modal or `--config`
- **CLI & Waybar Scroll** - `--increase`, `--decrease` and `--set-sidetone`
  adjust the sidetone from scripts or Waybar scroll handlers
- **Device Selection** - `--device VID:PID` or the `device` field in
  `config.toml` selects a headset when several are connected; `--device`
  overrides the config
- **Persistent Sidetone** - The last level set through the app is remembered and restored on the next start
- **In-TUI Configuration** - Press `c` to rebind keys and edit the default sidetone and presets in a modal
- **Device Controls** - Press `m` to open a capability-aware modal for lights,
  volume, ANC and equalizer presets, plus read-only microphone status when the
  headset reports it
- **Key Help** - Press `?` for an overlay with all fixed and configured shortcuts;
  `Esc`, `?` or `Enter` close it
- **Verbose Mode** - Press `v` to show the battery state, remaining/full time, sidetone source, mode, read-only chatmix (when reported) and key status
- **Test Mode** - `--test` runs the whole tool against HeadsetControl's simulated device, no headset required
- Automatically hidden from your waybar when no headphones are connected. Tui can still be launched from your terminal.

## Sidetone persistence

Many headsets (including several Corsair models) can only *write* the sidetone
level: HeadsetControl reports `This headset doesn't support sidetone-status`
when the level is read. The app therefore never depends on reading the level
back:

- If the headset can report its sidetone (HeadsetControl exposes a `sidetone`
  object in `-o json`), that level is used and kept in sync.
- Otherwise the app remembers the last level it set in
  `~/.cache/headset-tui-sidetone-level` and applies it again when the TUI
  starts, so the sidetone survives restarts and headset power cycles.
- When neither is available, `default_sidetone` from the config is used.

The Waybar toggle (`--toggle-sidetone`) uses `default_sidetone` when it is
non-zero and falls back to the remembered level otherwise. The
`--increase`, `--decrease` and `--set-sidetone` commands use the same
precedence (reported level, then remembered level, then `default_sidetone`),
persist successful writes and update the toggle state.

Changing sidetone outside the app on a headset that cannot report it cannot be
detected; setting it once through the app (or the Waybar toggle) makes that
level the remembered one.

If HeadsetControl does not report sidetone support at all, the TUI shows the
sidetone controls as unavailable and never sends a sidetone write.

## Installation

Make sure that you have a [Nerdfont](https://www.nerdfonts.com/) installed and configured in Waybar to see the icons.

### [AUR](https://aur.archlinux.org/packages/headset-tui-git)

```bash
yay -S headset-tui-git
# or
paru -S headset-tui-git
```

The package hook never modifies Waybar and never runs anything as root. After installation, add the module as your normal user:

```bash
headset-tui --install-waybar-config
```

Then restart Waybar to apply the change. A backup of the edited config is saved next to it.

The AUR packages also install a desktop launcher (`headset-tui.desktop`) and the application icons under `/usr/share`.

### Manual Build

1. Clone the repository:

```bash
git clone https://github.com/Henriklmao/headset-tui.git
cd headset-tui
```

2. Build with Cargo:

```bash
cargo build --release
```

3. Install the binary:

```bash
sudo install -Dm 755 target/release/headset-tui /usr/bin/headset-tui
```

## Configuration

### Waybar

You can modify the position in your waybar manually here `~/.config/waybar/config.jsonc`:

> The following can be added to your Waybar config by running `headset-tui --install-waybar-config` as your normal user (never with sudo). It edits the config atomically, keeps a `.bak` backup and does not restart Waybar. In a source checkout, `./install-waybar-config.sh` is a wrapper for the same command.

```jsonc
{
  "modules-right": ["custom/headsetcontrol"], # You can use modules-left or modules-center instead if you prefer.

  "custom/headsetcontrol": {
      "exec": "/home/$USER/.local/bin/headset-tui/headset-tui --waybar-status", #
      "return-type": "json",
      "interval": 10,
      "format": "{text}",
      "tooltip": true,
      "on-click": "kitty /home/$USER/.local/bin/headset-tui/headset-tui", # You can set any terminal of your choice, however only kitty and alacritty are tested.
      "on-right-click": "bash -c '/home/$USER/.local/bin/headset-tui/headset-tui --toggle-sidetone &'",
      "on-scroll-up": "bash -c '/home/$USER/.local/bin/headset-tui/headset-tui --increase 1 &'",
      "on-scroll-down": "bash -c '/home/$USER/.local/bin/headset-tui/headset-tui --decrease 1 &'"
    },
}
```

The Waybar tooltip shows the existing glyph and battery status on its first
line. When HeadsetControl provides them, extra lines list the device name, the
estimated remaining time (`Remaining: 2h 24m left`) or time to full
(`Full in: 45m`), and the microphone state (`Mic: muted` or `Mic: unmuted`);
missing values are omitted.

### Keybindings & Settings

Configuration is automatically created at `~/.config/headset-tui/config.toml`.

To configure interactively, either:

- Run: `headset-tui --config`, which accepts the default sidetone, five
  comma-separated presets (0-128 each) and canonical binding strings such as
  `a`, `space`, `ctrl+n`, `enter`, `f5` or `?`.
- Or press `c` inside the TUI. This opens a configuration modal without leaving
  the interface:
  - `↑`/`↓` or `Tab`/`Shift+Tab` select a row.
  - Type a key while a binding row is selected to rebind it immediately, or
    press `Enter` on a binding row to capture the next key; special keys,
    function keys and `Ctrl+<key>` combinations are supported. `Esc` cancels
    capture, and Alt/Super combinations are rejected.
  - Binding a key that another action already uses swaps the two bindings.
  - Type digits while the default sidetone row is selected, then `Enter` to
    confirm.
  - Select `Sidetone presets (1-5)` and type a digit (or press `Enter` to edit
    the current list as comma-separated text such as `0,32,64,96,128`). Exactly
    five values between 0 and 128 are required; `Enter` commits and `Esc`
    cancels the edit.
  - `F2` saves and closes; `Esc` cancels.

Default keybindings:

- **a/s** - Decrease sidetone by 1/10
- **d/w** - Increase sidetone by 1/10
- **f** - Set sidetone to full (128)
- **e** - Set sidetone to none (0)
- **c** - Open the configuration modal
- **m** - Open the device controls modal
- **?** - Show key help; the overlay closes with `Esc`, `?` or `Enter`
- **v** - Toggle verbose mode (battery state, sidetone source, mode, read-only chatmix when reported, and whether the keys are customized)
- **q/ESC** - Quit

Fixed sidetone shortcuts, always available:

- **← / h / -** - Decrease sidetone by 1
- **→ / l / +** - Increase sidetone by 1
- **↓ / j** - Decrease sidetone by 10
- **↑ / k** - Increase sidetone by 10
- **1–5** - Set sidetone to preset 1–5 (default `0, 32, 64, 96, 128`)

`h`, `j`, `k`, `l`, `+`, `-`, and `1`–`5` are reserved for these shortcuts and
cannot be assigned to another action. Keybindings must also be unique; both the
configuration modal and the `--config` dialog reject a key that is already in
use.

Presets are stored in `config.toml` as `presets = [0, 32, 64, 96, 128]`.
Hand-edited values above 128 are clamped to 128 when the preset is applied.
The device controls shortcut is stored as `keys.device` (default `m`); older
config files without it keep working and default to `m`.

### Device Controls Modal

Press `m` to open the device controls modal. It shows the device name and only
the rows the connected headset supports:

- `Lights: On` / `Lights: Off` when the `lights` capability is reported;
  `Enter` or `Space` toggles the lights and writes the new state.
- `Volume: <value>/128` when the `headset volume` capability is reported or a
  volume reading is present. `Enter` starts a digit edit (0-128, `Enter`
  confirms, `Esc` cancels the edit).
  Values above 128 are rejected with a message. A device volume reading takes
  precedence over the locally remembered value in the display.
- `ANC: Off` / `ANC: Noise cancelling` / `ANC: Ambient` when the `anc`
  capability is reported; `Enter` or `Space` cycles `0 -> 1 -> 2 -> 0` and
  writes the selected mode.
- `EQ preset: <Name> (i/N)` when the `equalizer preset` capability is
  reported; `Enter` or `Space` cycles through the presets and writes the
  selected index. Preset names come from `equalizer_presets` in `-p` index
  order, falling back to `Preset 1..N` when the device reports no names.
- `Mic: muted` / `Mic: unmuted` when microphone mute status is reported or the
  `microphone mute status` capability is present (read-only).
- `Mic attached: yes` / `Mic attached: no` when attachment status is reported
  or the `microphone attachment status` capability is present (read-only).

Chatmix is read-only in HeadsetControl (it reports the physical dial position);
when reported it is shown in the verbose status panel instead of the modal.

Use `↑`/`↓`, `Tab`/`Shift+Tab` to move between rows, `Home`/`End` to jump, and
`Esc` to close the modal. Arrow keys always move the selection, so the list
stays scrollable on every row. Values that did not change are
not written to the device. Devices without any available controls show
`No device controls available`. Write errors are shown in the modal and on the
main screen, the remembered value stays unchanged, and status refreshes pause
while the modal owns the keyboard.

Lights, volume, ANC and equalizer presets have no reliable read-back from
HeadsetControl, so the app caches the values it set. Lights use
`~/.cache/headset-tui-lights-state` (`.test` suffix in test mode; a missing
file means off). Volume, ANC and equalizer preset are stored together in
`~/.cache/headset-tui-device-state` as TOML with optional `volume`, `anc` and
`equalizer_preset` fields; a missing or corrupt file falls back to defaults.
Both cache files are updated only after a successful write, and failed writes
leave the remembered values unchanged. Many headsets, including the Corsair
HS70 and several other Corsair models, only support lights and microphone
status; unsupported controls are simply not shown.

To preselect a headset, add its USB vendor and product ID to `config.toml`:

```toml
device = "1038:12ad"
```

Each ID is hex with 1-4 digits and an optional `0x` prefix (`"0x1038:0x12ad"`
also works). The `--device` command line option overrides this setting for a
single run without changing the file.

The help overlay is built from the current configuration plus the fixed
shortcuts above and the current preset values, so rebound keys are shown with
their new bindings. In the TUI footer, the compact shortcut line still fits a
100-column terminal.

## Usage

Launch the interactive TUI:

> Same as left click on the waybar symbol, but you can also run it directly in the terminal.

```bash
headset-tui
```

Get battery status for Waybar:

> This prints the exact output thats routed into your waybar

```bash
headset-tui --waybar-status
```

Adjust sidetone from the command line (for Waybar scroll handlers, media keys
or scripts):

```bash
headset-tui --increase        # Increase by 1 (same as --increase 1)
headset-tui --increase 5      # Increase by 5 (valid range 1-128)
headset-tui --decrease 10     # Decrease by 10 (valid range 1-128)
headset-tui --set-sidetone 64 # Set an absolute level (valid range 0-128)
```

The `=` form works as well (`--increase=5`, `--set-sidetone=64`). Values are
clamped to 0-128, an unchanged level exits successfully without writing the
device, and devices without sidetone support are never written to. Invalid or
missing values exit with code 2.

Select a specific headset when several are connected:

```bash
headset-tui --device 1038:12ad --waybar-status
headset-tui --device 0x1038:0x12ad --set-sidetone 64
```

`--device` works with every command, also accepts the `--device=VID:PID` form,
and overrides the `device` field in `config.toml`. The vendor and product IDs
are hex values with 1-4 digits each; repeating the same device is harmless,
while different values are rejected with exit code 2.

Show all options:

```bash
headset-tui --help
```

## Testing without a headset

`--test` runs the whole tool simulated, so any feature can be tried without
hardware and without touching your real setup. It works with every command and
in any position:

```bash
headset-tui --test                    # TUI with the simulated device
headset-tui --test --waybar-status    # Waybar JSON from the simulated device
headset-tui --toggle-sidetone --test  # Toggle sidetone on the simulated device
headset-tui --increase 5 --test       # Adjust sidetone on the simulated device
headset-tui --config --test           # Edit the test configuration
```

What `--test` changes:

| | Normal | `--test` |
|---|---|---|
| Headset | real device | HeadsetControl mock (`--test-device`) |
| Config | `~/.config/headset-tui/config.toml` | `~/.config/headset-tui/config.test.toml` |
| Sidetone toggle state | `~/.cache/headset-tui-sidetone-state` | `~/.cache/headset-tui-sidetone-state.test` |
| Last set sidetone | `~/.cache/headset-tui-sidetone-level` | `~/.cache/headset-tui-sidetone-level.test` |
| Lights state | `~/.cache/headset-tui-lights-state` | `~/.cache/headset-tui-lights-state.test` |
| Device state (volume, ANC, EQ preset) | `~/.cache/headset-tui-device-state` | `~/.cache/headset-tui-device-state.test` |

The mock device reports a battery level of 42%, advertises sidetone support
(including a readable sidetone level of 85), reports volume 77 plus four named
equalizer presets, and does not keep modifications between invocations, so the
TUI starts from the values reported by the mock.

Notes:

- `--test` requires a HeadsetControl build that ships `--test-device`
  (`headsetcontrol --help-all` lists it under `ADVANCED`).
- `--test-device` can list the mock device together with real headsets, in
  which case HeadsetControl rejects writes without `-d` ("Multiple devices").
  Without an explicit `--device` (or `device` in `config.test.toml`), the app
  reads the mock ID from the first status device (for example `f00b:a00c`) and
  passes `-d f00b:a00c` to subsequent commands. Use `--device` to pick another
  device explicitly in test mode as well.
- The interactive config dialog (`--config --test` and the `c` key inside the
  TUI) edits the test config, so experiments never leak into your real
  keybindings or default sidetone.
- Unknown arguments and conflicting commands are rejected with exit code 2
  instead of silently starting the TUI, which keeps typos in a Waybar `exec`
  visible.

## Development

The code is split into small modules so everything can be exercised without a
headset:

| Module | Responsibility |
|---|---|
| `src/cli.rs` | argument parsing, `Mode` (normal/test), help text |
| `src/headset.rs` | HeadsetControl protocol, `Headset` trait and the real backend |
| `src/waybar.rs` | Waybar JSON output |
| `src/app.rs` | UI state, key actions, sidetone toggle persistence |
| `src/config.rs` | config/state paths, reading/writing TOML, config dialog |
| `src/keybinding.rs` | canonical key binding strings (`a`, `space`, `ctrl+n`, `f5`) |
| `src/input.rs` | key events to actions |
| `src/config_editor.rs` | configuration modal state and key handling |
| `src/device_editor.rs` | device controls modal state and key handling |
| `src/ui.rs` | ratatui rendering |
| `src/main.rs` | wiring and the terminal event loop |

Run the test suite and lints:

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Device access sits behind the `Headset` trait, so tests use
`headset::mock::MockHeadset` instead of invoking `headsetcontrol`.
