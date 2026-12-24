# Device Controls & Equalizer

Press `m` (configurable via `keys.device`) to open the device controls modal. Only controls and read-only sensors reported by the active headset appear, grouped in fixed sections: **Lights & sound**, **Audio**, **Microphone**, **Power & Bluetooth**, and **Status**.

<img src="images/tui-device-controls.png" alt="headset-tui device controls modal showing grouped controls and footer hints" width="760" />

Background status refreshes pause while the modal or any subview is open. Long lists display compact `▲ N` / `▼ N` hidden-row counts.

## Controls

| Section | Control | Input | Notes |
|---|---|---|---|
| Lights & sound | Lights | `Enter` / `Space` | Toggle `On` / `Off` |
| Lights & sound | Light color | `Enter` / `Space` | Opens RGB palette picker (`Tab` toggles `#RRGGBB` hex); mouse hover/click in grid mode; writing turns Lights `On` |
| Lights & sound | Notification sound | `Enter` / `Space` | Toggle (`-n 0\|1`) |
| Lights & sound | Voice prompts | `Enter` / `Space` | Toggle (`-v 0\|1`) |
| Audio | Volume | `Enter` | Digit edit `0–128`; prefers live device reading |
| Audio | Volume limiter | `Enter` / `Space` | Toggle (`--volume-limiter 0\|1`, default `Off`) |
| Audio | ANC | `Enter` / `Space` | Cycle `Off` → `Noise cancelling` → `Ambient` |
| Audio | Equalizer | `Enter` / `Space` | Opens the equalizer hub |
| Microphone | Mic volume | `Enter` | Digit edit `0–128` (default display `64`) |
| Microphone | Mic noise filter | `Enter` / `Space` | Cycle `Off` → `Low` → `High` |
| Microphone | Rotate to mute | `Enter` / `Space` | Toggle (default `Off`) |
| Microphone | Mic mute LED | `Enter` / `Space` | Cycle `0` → `1` → `2` → `3` |
| Power & Bluetooth | Inactive time | `Enter` | Digit edit `0–90` min (`0` displays `Never`) |
| Power & Bluetooth | BT when powered on | `Enter` / `Space` | Toggle (default `Off`) |
| Power & Bluetooth | BT call volume | `Enter` | Digit edit `0–100` (default `50/100`) |
| Power & Bluetooth | ANC startup mode | `Enter` / `Space` | Cycle `Off` → `Noise cancelling` → `Ambient` → `Mode at power off` |
| Power & Bluetooth | ANC button modes | `Enter` / `Space` | Checkbox subview; `F2` saves (at least one required), `Esc` discards |
| Status | Mic / Mic attached | Read-only | Shown dimmed when reported |

Navigation inside the modal: `↑`/`↓` or `Tab`/`Shift+Tab` move rows, `PgUp`/`PgDn` jump 5 rows, `Home`/`End` jump to ends, and `Esc` closes the modal (or cancels an active edit / returns from a subview).

Unchanged values skip backend writes, and failed writes leave the cache unchanged. Chatmix is shown in Verbose mode (`v`).

## Light Color Picker

<img src="images/tui-color-picker.png" alt="headset-tui interactive RGB light color picker with 8x5 palette grid and live preview swatch" width="760" />

Opened from **Light color** with `Enter` or `Space` (defaults to `#ffffff` when uncached). The popup shows an 8×5 RGB palette: grayscale on row 0, and light, vivid, dark, and deep variants of red, orange, yellow, green, cyan, blue, violet, and magenta on rows 1–4.

- **Grid mode:** navigate with `←`/`→`/`↑`/`↓` (wraps) or `Home`/`End`; hover updates the preview without writing, and left-click selects and applies. `Enter`/`Space` applies, `Tab` switches to hex mode, and `Esc` closes only the popup.
- **Hex mode:** prefills the highlighted color (`Hex #[rrggbb_]`). Typing a hex digit replaces the prefill; `Backspace` deletes, `Enter` applies a valid 6-digit color, `Tab` returns to the grid, and `Esc` cancels. Mouse events are ignored in hex mode so the buffer and preview stay in sync.
- **Side effect & `NO_COLOR`:** writing a color also turns Lights `On` (HeadsetControl prioritizes `--light-color` over `-l`). Under `NO_COLOR`, no RGB sequences are emitted and the picker keeps `███`/`▓▓▓` glyphs, the `›` gutter, reverse-video/bold selection, and `[#rrggbb]` preview text.

## Equalizer Hub

The `Equalizer` row appears when the headset supports `equalizer preset`, `equalizer`, or `parametric equalizer`. It shows the cached active mode (`preset`, `custom`, or `parametric`) because HeadsetControl has no active-mode read-back.

Inside the hub:
- **Preset** — cycles reported preset names (falls back to `Preset 1..N`) and writes immediately.
- **Custom** — opens the custom multi-band bar chart editor.
- **Parametric** — opens the structured parametric band editor.
- Shows `Saved profiles: N` when the device has saved profiles.

## Custom Equalizer Editor

<img src="images/tui-equalizer-custom.png" alt="headset-tui custom 10-band equalizer bar chart editor" width="760" />

Initializes from the cached custom curve, then the cached preset curve, then the device baseline. Missing/extra bands are padded/truncated to the reported band count. Unsaved drafts display `modified` (or `*` when narrow); the first `Esc` warns and a second `Esc` discards.

| Key | Action |
|---|---|
| `←` / `→` | Previous / next band (wraps) |
| `↑` / `↓` | Gain `±step`, snapped to baseline and clamped to `min..=max` |
| `PgUp` / `PgDn` | Gain `±5` steps |
| `Home` / `End` | First / last band |
| `Enter` | Numeric gain edit (`digits`, leading `-`, `.`; `Esc` cancels input) |
| `r` / `R` | Reset selected band / all bands to baseline |
| `u` | Undo (up to 16 steps) |
| `F2` | Validate and apply (`-e ...`) |
| `F5` / `F6` | Save draft as named profile / load or delete saved profile |
| `Esc` | Cancel input, or return (warns if modified) |

## Parametric Equalizer Editor

<img src="images/tui-equalizer-parametric.png" alt="headset-tui parametric equalizer editor with Unicode Braille frequency response curve" width="760" />

Draws a live Unicode Braille frequency response curve (`20 Hz – 20 kHz` log axis, device `min..max` dB axis) by cascading RBJ Audio EQ Cookbook biquads at a 48 kHz display sample rate. The selected band is marked with a bold `◆`. Narrow terminals (`< 36` inner columns) or short heights fall back to a bar chart.

| Key | Action |
|---|---|
| `←` / `→` | Previous / next band (wraps) |
| `Tab` / `Shift+Tab` | Cycle field: `Freq`, `Gain`, `Q`, `Type` |
| `↑` / `↓` | Adjust field (Freq ~1/12 oct, Gain `±step`, Q `×/÷ 1.1`, Type cycle) |
| `PgUp` / `PgDn` | Coarse step (Freq & Q double/halve, Gain `±5` steps) |
| `Home` / `End` | First / last band |
| `Enter` | Edit numeric field, or cycle filter `Type` |
| `Space` | Cycle filter `Type` (`lowshelf`, `lowpass`, `peaking`, `highpass`, `highshelf`, `notch`) |
| `a` / `A` | Add band after selection at geometric midpoint (max 16) |
| `d` / `Delete` | Remove selected band (min 1) |
| `s` | Sort bands ascending by frequency (keeps selection identity) |
| `u` | Undo (up to 16 steps) |
| `F2` | Validate and apply (`--parametric-equalizer "FREQ,GAIN,Q,TYPE;..."`) |
| `F5` / `F6` | Save profile / open profile list |
| `Esc` | Cancel input, or return (warns if modified) |

Bounds: frequency `20–20000 Hz`, Q `0.1–20` (validation `> 0 && <= 20`), gain `min..=max` (fallback `-12..12`, step `0.5`, baseline `0.0`).

## Saved Equalizer Profiles (`F5` / `F6`)

Profiles are stored per device (USB `vid:pid` or `unknown`) in `~/.config/headset-tui/profiles.toml` (`profiles.test.toml` with `--test`):

```toml
[devices."1038:12ad".profiles.Bass]
kind = "custom"
bands = [4.0, 2.0, 0.0]

[devices."1038:12ad".profiles.Vocal]
kind = "parametric"
bands = [{ freq = 250, gain = -2.0, q = 1.0, kind = "lowshelf" }]
```

- **`F5`** opens an inline name prompt (trimmed, `1–32` chars, no control chars). Existing names require overwrite confirmation (`Enter`/`y`).
- **`F6`** lists saved profiles for the active device. Incompatible profiles are marked `!` and dimmed. Press `Enter` to load (undoable with `u`), `d`/`Delete` to delete (with confirmation), or `Esc` to close.
- **Tolerant loading:** malformed entries are skipped with warnings while valid entries remain available. If loading produced warnings, the file becomes read-only for the session so existing data is never overwritten; fix or remove the file and reopen the modal.
- **Atomic writes:** saves write to a temporary file in the same directory, sync, and rename over the target.

## Equalizer Metadata & Fallbacks

HeadsetControl's `equalizer` object supplies `bands`, `baseline`, `step`, `min`, and `max`. When metadata is missing or invalid on a device with the `equalizer` capability, defaults apply: `bands` from the first non-empty preset curve (else `10`), `baseline = 0`, `step = 1.0`, `min = -12`, `max = 12`. Preset names and curves preserve JSON object order so they stay aligned with `-p` indices.
