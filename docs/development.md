# Development

Hardware calls sit behind the `Headset` trait in `src/headset.rs`, so the CLI and TUI can be tested deterministically using `headset::mock::MockHeadset` without physical hardware.

## Module Map

| Module | Responsibility |
|---|---|
| `src/cli.rs` | Argument parsing, `Mode` (`Normal` / `Test`), help text |
| `src/headset.rs` | HeadsetControl JSON protocol, `Headset` trait, real & mock backends |
| `src/waybar.rs` | Waybar JSON output, battery thresholds, multiline tooltips |
| `src/waybar_config.rs` | Atomic JSONC Waybar config installer |
| `src/app.rs` | App state, debounced sidetone writes, device writes, state cache |
| `src/equalizer.rs` | Equalizer metadata/presets, validation, RBJ biquad response math |
| `src/eq_profiles.rs` | Named per-device equalizer profiles, tolerant loading, atomic writes |
| `src/config.rs` | Config/cache/profile paths (`HOME`), TOML I/O, `--config` wizard |
| `src/keybinding.rs` | Canonical keybinding parsing (`a`, `space`, `ctrl+n`, `f5`, `?`) |
| `src/input.rs` | Terminal key events mapped to app actions |
| `src/config_editor.rs` | Configuration modal state and live key capture |
| `src/device_editor.rs` | Device controls modal, EQ hub/editors, and profile overlays |
| `src/device_picker.rs` | Headset picker modal state |
| `src/color_picker.rs` | Light color palette, keyboard/mouse state, and shared hit-test geometry |
| `src/ui/` | `ratatui` renderers: main view, dynamic footer (`footer.rs`), modals, charts, theme (`NO_COLOR`) |
| `src/tui.rs` | Terminal setup, mouse capture handling, and safe cleanup |
| `src/main.rs` | Entry point, CLI dispatch, and terminal event loop |

## Checks

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Updating Screenshots & Demo GIF

When TUI layout, footer hints, theme colors, equalizer charts, modal controls, or Waybar tooltips change, recapture the assets under `docs/images/` directly from `target/release/headset-tui --test` with an isolated `HOME` (no fake window chrome or title bars).
