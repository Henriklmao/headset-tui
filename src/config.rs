//! Configuration and file locations.

use crate::cli::Mode;
use crate::headset::{DeviceId, SIDETONE_MAX};
use crate::keybinding::{KeyBinding, SpecialKey};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

/// Keybindings.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct KeyConfig {
    pub dec1: KeyBinding,
    pub dec10: KeyBinding,
    pub inc1: KeyBinding,
    pub inc10: KeyBinding,
    pub full: KeyBinding,
    pub none: KeyBinding,
    pub quit: KeyBinding,
    pub config: KeyBinding,
    pub device: KeyBinding,
    pub device_select: KeyBinding,
    pub verbose: KeyBinding,
    pub help: KeyBinding,
}

/// Raw keybindings used to fill missing fields from defaults.
#[derive(Deserialize)]
struct RawKeyConfig {
    dec1: Option<KeyBinding>,
    dec10: Option<KeyBinding>,
    inc1: Option<KeyBinding>,
    inc10: Option<KeyBinding>,
    full: Option<KeyBinding>,
    none: Option<KeyBinding>,
    quit: Option<KeyBinding>,
    config: Option<KeyBinding>,
    device: Option<KeyBinding>,
    device_select: Option<KeyBinding>,
    verbose: Option<KeyBinding>,
    help: Option<KeyBinding>,
}

impl<'de> Deserialize<'de> for KeyConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = RawKeyConfig::deserialize(deserializer)?;
        let defaults = KeyConfig::default();
        let mut keys = KeyConfig {
            dec1: raw.dec1.unwrap_or(defaults.dec1),
            dec10: raw.dec10.unwrap_or(defaults.dec10),
            inc1: raw.inc1.unwrap_or(defaults.inc1),
            inc10: raw.inc10.unwrap_or(defaults.inc10),
            full: raw.full.unwrap_or(defaults.full),
            none: raw.none.unwrap_or(defaults.none),
            quit: raw.quit.unwrap_or(defaults.quit),
            config: raw.config.unwrap_or(defaults.config),
            device: raw.device.unwrap_or(defaults.device),
            device_select: raw.device_select.unwrap_or(defaults.device_select),
            verbose: raw.verbose.unwrap_or(defaults.verbose),
            help: raw.help.unwrap_or(defaults.help),
        };

        if raw.device_select.is_none() {
            keys.device_select = default_device_select(&keys, defaults.device_select);
        }

        Ok(keys)
    }
}

/// Choose the default `device_select` binding without shadowing an existing
/// legacy binding.
fn default_device_select(keys: &KeyConfig, preferred: KeyBinding) -> KeyBinding {
    let used = |candidate: KeyBinding| {
        let candidate = candidate.normalised();
        KeyField::ALL
            .into_iter()
            .filter(|field| *field != KeyField::DeviceSelect)
            .any(|field| field.get(keys).normalised() == candidate)
    };

    let preferred = preferred.normalised();
    if !is_reserved_binding(preferred) && !used(preferred) {
        return preferred;
    }

    for byte in b'a'..=b'z' {
        let candidate = KeyBinding::Char(char::from(byte));
        if !is_reserved_binding(candidate) && !used(candidate) {
            return candidate;
        }
    }

    preferred
}

impl Default for KeyConfig {
    fn default() -> Self {
        Self {
            dec1: KeyBinding::Char('a'),
            dec10: KeyBinding::Char('s'),
            inc1: KeyBinding::Char('d'),
            inc10: KeyBinding::Char('w'),
            full: KeyBinding::Char('f'),
            none: KeyBinding::Char('e'),
            quit: KeyBinding::Char('q'),
            config: KeyBinding::Char('c'),
            device: KeyBinding::Char('m'),
            device_select: KeyBinding::Char('p'),
            verbose: KeyBinding::Char('v'),
            help: KeyBinding::Char('?'),
        }
    }
}

/// One configurable keybinding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyField {
    Dec1,
    Dec10,
    Inc1,
    Inc10,
    Full,
    None,
    Config,
    Device,
    DeviceSelect,
    Verbose,
    Help,
    Quit,
}

impl KeyField {
    /// Every keybinding, in the order the dialogs list them.
    pub const ALL: [KeyField; 12] = [
        KeyField::Dec1,
        KeyField::Dec10,
        KeyField::Inc1,
        KeyField::Inc10,
        KeyField::Full,
        KeyField::None,
        KeyField::Config,
        KeyField::Device,
        KeyField::DeviceSelect,
        KeyField::Verbose,
        KeyField::Help,
        KeyField::Quit,
    ];

    /// Human readable description, matching the key binding dialogs.
    pub fn label(self) -> &'static str {
        match self {
            KeyField::Dec1 => "Decrease sidetone by 1",
            KeyField::Dec10 => "Decrease sidetone by 10",
            KeyField::Inc1 => "Increase sidetone by 1",
            KeyField::Inc10 => "Increase sidetone by 10",
            KeyField::Full => "Set sidetone to full (128)",
            KeyField::None => "Set sidetone to none (0)",
            KeyField::Config => "Open configuration menu",
            KeyField::Device => "Open device controls",
            KeyField::DeviceSelect => "Select headset",
            KeyField::Verbose => "Toggle verbose mode",
            KeyField::Help => "Show key help",
            KeyField::Quit => "Quit the application",
        }
    }

    /// Name used in the TOML file and in conflict messages.
    pub fn name(self) -> &'static str {
        match self {
            KeyField::Dec1 => "dec1",
            KeyField::Dec10 => "dec10",
            KeyField::Inc1 => "inc1",
            KeyField::Inc10 => "inc10",
            KeyField::Full => "full",
            KeyField::None => "none",
            KeyField::Config => "config",
            KeyField::Device => "device",
            KeyField::DeviceSelect => "device_select",
            KeyField::Verbose => "verbose",
            KeyField::Help => "help",
            KeyField::Quit => "quit",
        }
    }

    /// The binding currently assigned to this field.
    pub fn get(self, keys: &KeyConfig) -> KeyBinding {
        match self {
            KeyField::Dec1 => keys.dec1,
            KeyField::Dec10 => keys.dec10,
            KeyField::Inc1 => keys.inc1,
            KeyField::Inc10 => keys.inc10,
            KeyField::Full => keys.full,
            KeyField::None => keys.none,
            KeyField::Config => keys.config,
            KeyField::Device => keys.device,
            KeyField::DeviceSelect => keys.device_select,
            KeyField::Verbose => keys.verbose,
            KeyField::Help => keys.help,
            KeyField::Quit => keys.quit,
        }
    }

    /// Bind `value` to this field.
    pub fn set(self, keys: &mut KeyConfig, value: KeyBinding) {
        match self {
            KeyField::Dec1 => keys.dec1 = value,
            KeyField::Dec10 => keys.dec10 = value,
            KeyField::Inc1 => keys.inc1 = value,
            KeyField::Inc10 => keys.inc10 = value,
            KeyField::Full => keys.full = value,
            KeyField::None => keys.none = value,
            KeyField::Config => keys.config = value,
            KeyField::Device => keys.device = value,
            KeyField::DeviceSelect => keys.device_select = value,
            KeyField::Verbose => keys.verbose = value,
            KeyField::Help => keys.help = value,
            KeyField::Quit => keys.quit = value,
        }
    }
}

/// Whether a binding is reserved for a built-in fixed shortcut.
pub fn is_reserved_binding(binding: KeyBinding) -> bool {
    match binding.normalised() {
        KeyBinding::Char(character) => {
            matches!(character, 'h' | 'j' | 'k' | 'l' | '+' | '-' | '1'..='5')
        }
        KeyBinding::Special(key) => matches!(
            key,
            SpecialKey::Left
                | SpecialKey::Right
                | SpecialKey::Up
                | SpecialKey::Down
                | SpecialKey::Esc
        ),
        KeyBinding::Ctrl(_) => false,
    }
}

/// Why a key cannot be assigned to a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyConflict {
    /// The binding is reserved for a fixed shortcut.
    Reserved { field: KeyField, key: KeyBinding },
    /// Another action already uses the binding.
    Duplicate {
        field: KeyField,
        key: KeyBinding,
        other: KeyField,
    },
}

impl fmt::Display for KeyConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyConflict::Reserved { field, key } => {
                write!(
                    f,
                    "{}: '{key}' is reserved for a fixed shortcut",
                    field.name()
                )
            }
            KeyConflict::Duplicate { field, key, other } => {
                write!(
                    f,
                    "{}: '{key}' is already bound to {}",
                    field.name(),
                    other.name()
                )
            }
        }
    }
}

impl std::error::Error for KeyConflict {}

impl KeyConfig {
    /// Check whether `key` can be assigned to `field`.
    pub fn binding_available(&self, field: KeyField, key: KeyBinding) -> Result<(), KeyConflict> {
        let key = key.normalised();

        if is_reserved_binding(key) {
            return Err(KeyConflict::Reserved { field, key });
        }

        for other in KeyField::ALL {
            if other != field && other.get(self).normalised() == key {
                return Err(KeyConflict::Duplicate { field, key, other });
            }
        }

        Ok(())
    }

    /// Assign `key` to `field`, swapping with the field that already uses it.
    ///
    /// Returns the field that received the old binding of `field`, if any.
    /// Reserved bindings are rejected without changing anything; assigning a
    /// field's own binding is a no-op.
    pub fn assign_or_swap(
        &mut self,
        field: KeyField,
        key: KeyBinding,
    ) -> Result<Option<KeyField>, KeyConflict> {
        match self.binding_available(field, key) {
            Ok(()) => {
                let key = key.normalised();
                if field.get(self).normalised() == key {
                    return Ok(None);
                }
                field.set(self, key);
                Ok(None)
            }
            Err(KeyConflict::Reserved { field, key }) => Err(KeyConflict::Reserved { field, key }),
            Err(KeyConflict::Duplicate { field, key, other }) => {
                let old = field.get(self).normalised();
                other.set(self, old);
                field.set(self, key);
                Ok(Some(other))
            }
        }
    }

    /// The first conflicting binding in the configuration, if any.
    pub fn conflict(&self) -> Option<KeyConflict> {
        let mut seen: Vec<(KeyBinding, KeyField)> = Vec::new();

        for field in KeyField::ALL {
            let key = field.get(self).normalised();

            if is_reserved_binding(key) {
                return Some(KeyConflict::Reserved { field, key });
            }

            if let Some((_, other)) = seen.iter().find(|(seen_key, _)| *seen_key == key) {
                return Some(KeyConflict::Duplicate {
                    field,
                    key,
                    other: *other,
                });
            }

            seen.push((key, field));
        }

        None
    }
}

/// Default sidetone values assigned to the fixed `1`-`5` shortcuts.
pub const DEFAULT_PRESETS: [u8; 5] = [0, 32, 64, 96, 128];

/// Serde default for [`Config::presets`].
pub fn default_presets() -> [u8; 5] {
    DEFAULT_PRESETS
}

/// Message shown when a comma-separated preset list is invalid.
const INVALID_PRESETS: &str = "Presets must be 5 numbers between 0 and 128";

/// Parse exactly five comma-separated preset values, each 0-128.
pub fn parse_presets(input: &str) -> Result<[u8; 5], &'static str> {
    let parts: Vec<&str> = input.split(',').collect();

    if parts.len() != DEFAULT_PRESETS.len() {
        return Err(INVALID_PRESETS);
    }

    let mut presets = DEFAULT_PRESETS;

    for (slot, part) in presets.iter_mut().zip(parts) {
        let trimmed = part.trim();

        if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(INVALID_PRESETS);
        }

        match trimmed.parse::<u16>() {
            Ok(value) if value <= u16::from(SIDETONE_MAX) => *slot = value as u8,
            _ => return Err(INVALID_PRESETS),
        }
    }

    Ok(presets)
}

/// Format presets as a comma-separated list.
pub fn format_presets(presets: &[u8; 5]) -> String {
    presets
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Persisted configuration.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    pub keys: KeyConfig,
    pub default_sidetone: u8,
    #[serde(default = "default_presets")]
    pub presets: [u8; 5],
    /// Optional headset selected by USB vendor/product ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceId>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            keys: KeyConfig::default(),
            default_sidetone: 0,
            presets: default_presets(),
            device: None,
        }
    }
}

/// Effective device for a run: a `--device` value overrides `config.device`.
pub fn resolve_device(cli_device: Option<DeviceId>, config: &Config) -> Option<DeviceId> {
    cli_device.or(config.device)
}

/// `~/.config/headset-tui`.
pub fn config_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join(".config/headset-tui")
}

/// `~/.cache`.
pub fn cache_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(".cache")
}

/// Path builder for a config file inside `dir`.
pub fn config_path_in(dir: &Path, mode: Mode) -> PathBuf {
    dir.join(format!("config{}.toml", mode.suffix()))
}

/// Path builder for a sidetone state file inside `dir`.
pub fn state_path_in(dir: &Path, mode: Mode) -> PathBuf {
    dir.join(format!("headset-tui-sidetone-state{}", mode.suffix()))
}

/// Path builder for the last-set sidetone level inside `dir`.
pub fn level_path_in(dir: &Path, mode: Mode) -> PathBuf {
    dir.join(format!("headset-tui-sidetone-level{}", mode.suffix()))
}

/// Legacy file path builder for the remembered lights state.
///
/// Only used as a read-only fallback; new writes go into the per-device state
/// file from [`device_state_path_in`].
pub fn lights_state_path_in(dir: &Path, mode: Mode) -> PathBuf {
    dir.join(format!("headset-tui-lights-state{}", mode.suffix()))
}

/// Path builder for the per-device state cache inside `dir`.
pub fn device_state_path_in(dir: &Path, mode: Mode) -> PathBuf {
    dir.join(format!("headset-tui-device-state{}", mode.suffix()))
}

/// Path builder for the named equalizer profiles file inside `dir`.
#[allow(dead_code)]
pub fn profiles_path_in(dir: &Path, mode: Mode) -> PathBuf {
    dir.join(format!("profiles{}.toml", mode.suffix()))
}

/// Config file used at runtime.
///
/// Test mode uses `config.test.toml`, so `--config --test` never touches the
/// real configuration.
pub fn config_path(mode: Mode) -> PathBuf {
    config_path_in(&config_dir(), mode)
}

/// Named equalizer profiles file used at runtime.
///
/// Test mode uses `profiles.test.toml`, mirroring [`config_path`].
#[allow(dead_code)]
pub fn profiles_path(mode: Mode) -> PathBuf {
    profiles_path_in(&config_dir(), mode)
}

/// Sidetone toggle state file used at runtime.
pub fn state_path(mode: Mode) -> PathBuf {
    state_path_in(&cache_dir(), mode)
}

/// File that remembers the sidetone level this app set last.
pub fn level_path(mode: Mode) -> PathBuf {
    level_path_in(&cache_dir(), mode)
}

/// Legacy file that remembered whether the headset lights were last set on.
///
/// Only read as a fallback when migrating to the per-device cache; new writes
/// store `lights_on` in [`device_state_path`].
pub fn lights_state_path(mode: Mode) -> PathBuf {
    lights_state_path_in(&cache_dir(), mode)
}

/// Cache file for per-device values (volume, ANC, equalizer preset, lights).
pub fn device_state_path(mode: Mode) -> PathBuf {
    device_state_path_in(&cache_dir(), mode)
}

/// Load the configuration, creating it with defaults when it does not exist.
pub fn load(mode: Mode) -> Config {
    load_or_create(&config_path(mode))
}

/// Load a config file, creating it with defaults when it does not exist yet.
///
/// An existing but unreadable config is left untouched and defaults are used
/// for this run, so a typo never destroys the user's bindings.
pub fn load_or_create(path: &Path) -> Config {
    if path.exists() {
        return read(path).unwrap_or_default();
    }

    let config = Config::default();
    let _ = save_to_path(path, &config);
    config
}

/// Read a config file, or `None` when it is missing or invalid.
pub fn read(path: &Path) -> Option<Config> {
    let content = fs::read_to_string(path).ok()?;
    toml::from_str(&content).ok()
}

/// Write a config file, creating its directory when missing.
pub fn save_to_path(path: &Path, config: &Config) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let content = toml::to_string_pretty(config).map_err(io::Error::other)?;

    fs::write(path, content)
}

/// Update the selected device in `path`, preserving every other setting.
///
/// Returns the config to use for the current session and an optional error
/// message when persistence failed. An existing config that cannot be read or
/// parsed is left untouched, so a malformed file is never overwritten with
/// defaults; the session falls back to defaults in that case. A missing file
/// is created with defaults plus the selected device. When only saving fails,
/// the session keeps the already loaded settings (such as `default_sidetone`)
/// instead of dropping them.
pub fn persist_device_selection(path: &Path, device: DeviceId) -> (Config, Option<String>) {
    let mut config = if path.exists() {
        match read(path) {
            Some(config) => config,
            None => {
                let message = format!(
                    "Could not read configuration {}: file is unreadable or invalid; left untouched",
                    path.display()
                );
                let fallback = Config {
                    device: Some(device),
                    ..Config::default()
                };
                return (fallback, Some(message));
            }
        }
    } else {
        Config::default()
    };

    config.device = Some(device);
    match save_to_path(path, &config) {
        Ok(()) => (config, None),
        Err(err) => (
            config,
            Some(format!(
                "Could not save configuration {}: {err}",
                path.display()
            )),
        ),
    }
}

/// Interactively edit the configuration for `mode`.
pub fn interactive_config(
    mode: Mode,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> io::Result<()> {
    interactive_config_at(&config_path(mode), input, output)
}

/// Interactively edit the configuration stored at `path`.
///
/// Reads answers line by line, so the whole dialog can be exercised in tests.
/// End of input discards the changes instead of looping forever.
pub fn interactive_config_at(
    path: &Path,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> io::Result<()> {
    let mut config = read(path).unwrap_or_default();

    writeln!(output, "\n=== Headset Control Configuration ===\n")?;

    loop {
        write!(
            output,
            "Default sidetone level (0-128): [{}] ",
            config.default_sidetone
        )?;
        output.flush()?;

        let Some(line) = read_line(input)? else {
            writeln!(output, "\nInput closed, changes discarded")?;
            return Ok(());
        };

        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }

        match trimmed.parse::<u8>() {
            Ok(level) if level <= SIDETONE_MAX => {
                config.default_sidetone = level;
                break;
            }
            Ok(_) => writeln!(output, "Please enter a value between 0 and 128")?,
            Err(_) => writeln!(output, "Invalid input")?,
        }
    }

    loop {
        write!(
            output,
            "Sidetone presets (1-5): [{}] ",
            format_presets(&config.presets)
        )?;
        output.flush()?;

        let Some(line) = read_line(input)? else {
            writeln!(output, "\nInput closed, changes discarded")?;
            return Ok(());
        };

        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }

        match parse_presets(trimmed) {
            Ok(presets) => {
                config.presets = presets;
                break;
            }
            Err(message) => writeln!(output, "{message}")?,
        }
    }

    writeln!(output, "\n=== Key Bindings ===\n")?;

    loop {
        for field in KeyField::ALL {
            write!(
                output,
                "{} ({}): [{}] ",
                field.label(),
                field.name(),
                field.get(&config.keys)
            )?;
            output.flush()?;

            loop {
                let Some(line) = read_line(input)? else {
                    writeln!(output, "\nInput closed, changes discarded")?;
                    return Ok(());
                };

                let raw = line.trim_end_matches(['\r', '\n']);
                let binding_text = if raw == " " {
                    Some("space")
                } else {
                    let trimmed = raw.trim();
                    (!trimmed.is_empty()).then_some(trimmed)
                };

                let Some(text) = binding_text else {
                    break;
                };

                match text.parse::<KeyBinding>() {
                    Ok(binding) => {
                        field.set(&mut config.keys, binding);
                        break;
                    }
                    Err(err) => {
                        writeln!(output, "{err}")?;
                        write!(
                            output,
                            "{} ({}): [{}] ",
                            field.label(),
                            field.name(),
                            field.get(&config.keys)
                        )?;
                        output.flush()?;
                    }
                }
            }
        }

        match config.keys.conflict() {
            Some(conflict) => {
                writeln!(output, "\nInvalid keybindings: {conflict}")?;
                writeln!(
                    output,
                    "Please enter a different key for the conflicting binding (Ctrl+D discards)."
                )?;
            }
            None => break,
        }
    }

    writeln!(output, "\nSave changes? (w - write, esc - discard)")?;

    loop {
        write!(output, "> ")?;
        output.flush()?;

        let Some(line) = read_line(input)? else {
            writeln!(output, "Changes discarded")?;
            return Ok(());
        };

        match line.trim().to_lowercase().as_str() {
            "w" => {
                save_to_path(path, &config)?;
                writeln!(output, "Configuration saved to {}", path.display())?;
                return Ok(());
            }
            "" | "esc" => {
                writeln!(output, "Changes discarded")?;
                return Ok(());
            }
            _ => {}
        }
    }
}

/// Read one line; `None` signals end of input.
fn read_line(input: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();

    if input.read_line(&mut line)? == 0 {
        Ok(None)
    } else {
        Ok(Some(line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Mode;
    use crate::keybinding::normalise_char;
    use std::fs;
    use std::io::Cursor;
    use tempfile::tempdir;

    /// One empty answer for each of the twelve key prompts.
    const EMPTY_KEYS: [&str; 12] = [""; 12];

    const FULL_TOML: &str = "\
default_sidetone = 37

[keys]
dec1 = \"z\"
dec10 = \"y\"
inc1 = \"x\"
inc10 = \"w\"
full = \"v\"
none = \"u\"
config = \"t\"
verbose = \"s\"
quit = \"r\"
";

    fn ch(character: char) -> KeyBinding {
        KeyBinding::Char(character)
    }

    fn custom_keys() -> KeyConfig {
        KeyConfig {
            dec1: ch('z'),
            dec10: ch('y'),
            inc1: ch('x'),
            inc10: ch('w'),
            full: ch('v'),
            none: ch('u'),
            config: ch('t'),
            device: ch('m'),
            device_select: ch('p'),
            verbose: ch('s'),
            help: ch('?'),
            quit: ch('r'),
        }
    }

    /// Feed `lines` to the dialog as newline-terminated answers.
    fn dialog_input(lines: &[&str]) -> Vec<u8> {
        let mut input = String::new();

        for line in lines {
            input.push_str(line);
            input.push('\n');
        }

        input.into_bytes()
    }

    /// Run the dialog and return everything it printed.
    fn run_dialog(path: &Path, lines: &[&str]) -> String {
        let mut input = Cursor::new(dialog_input(lines));
        let mut output = Vec::new();

        interactive_config_at(path, &mut input, &mut output).expect("dialog should return Ok");

        String::from_utf8(output).expect("dialog output is UTF-8")
    }

    /// Answers that keep every current value and then write the file.
    fn keep_all_then<'a>(sidetone: &'a str, save: &'a str) -> Vec<&'a str> {
        let mut lines = vec![sidetone, ""];
        lines.extend(EMPTY_KEYS);
        lines.push(save);
        lines
    }

    // ---------------------------------------------------------------- paths

    #[test]
    fn config_path_in_normal_mode_uses_plain_file_name() {
        let dir = tempdir().unwrap();
        let path = config_path_in(dir.path(), Mode::Normal);

        assert_eq!(path.file_name().unwrap(), "config.toml");
        assert_eq!(path, dir.path().join("config.toml"));
    }

    #[test]
    fn config_path_in_test_mode_uses_test_suffix() {
        let dir = tempdir().unwrap();
        let path = config_path_in(dir.path(), Mode::Test);

        assert_eq!(path.file_name().unwrap(), "config.test.toml");
        assert_eq!(path, dir.path().join("config.test.toml"));
    }

    #[test]
    fn config_path_in_stays_inside_given_directory() {
        let dir = tempdir().unwrap();

        for mode in [Mode::Normal, Mode::Test] {
            let path = config_path_in(dir.path(), mode);

            assert!(path.starts_with(dir.path()));
            assert_eq!(path.parent(), Some(dir.path()));
        }
    }

    #[test]
    fn state_path_in_normal_mode_uses_plain_file_name() {
        let dir = tempdir().unwrap();
        let path = state_path_in(dir.path(), Mode::Normal);

        assert_eq!(path.file_name().unwrap(), "headset-tui-sidetone-state");
        assert_eq!(path, dir.path().join("headset-tui-sidetone-state"));
    }

    #[test]
    fn state_path_in_test_mode_uses_test_suffix() {
        let dir = tempdir().unwrap();
        let path = state_path_in(dir.path(), Mode::Test);

        assert_eq!(path.file_name().unwrap(), "headset-tui-sidetone-state.test");
        assert_eq!(path, dir.path().join("headset-tui-sidetone-state.test"));
    }

    #[test]
    fn state_path_in_stays_inside_given_directory() {
        let dir = tempdir().unwrap();

        for mode in [Mode::Normal, Mode::Test] {
            let path = state_path_in(dir.path(), mode);

            assert!(path.starts_with(dir.path()));
            assert_eq!(path.parent(), Some(dir.path()));
        }
    }

    #[test]
    fn level_path_in_normal_mode_uses_plain_file_name() {
        let dir = tempdir().unwrap();
        let path = level_path_in(dir.path(), Mode::Normal);

        assert_eq!(path.file_name().unwrap(), "headset-tui-sidetone-level");
        assert_eq!(path, dir.path().join("headset-tui-sidetone-level"));
    }

    #[test]
    fn level_path_in_test_mode_uses_test_suffix() {
        let dir = tempdir().unwrap();
        let path = level_path_in(dir.path(), Mode::Test);

        assert_eq!(path.file_name().unwrap(), "headset-tui-sidetone-level.test");
        assert_eq!(path, dir.path().join("headset-tui-sidetone-level.test"));
    }

    #[test]
    fn level_path_in_stays_inside_given_directory() {
        let dir = tempdir().unwrap();

        for mode in [Mode::Normal, Mode::Test] {
            let path = level_path_in(dir.path(), mode);

            assert!(path.starts_with(dir.path()));
            assert_eq!(path.parent(), Some(dir.path()));
        }
    }

    #[test]
    fn lights_state_path_in_normal_mode_uses_plain_file_name() {
        let dir = tempdir().unwrap();
        let path = lights_state_path_in(dir.path(), Mode::Normal);

        assert_eq!(path.file_name().unwrap(), "headset-tui-lights-state");
        assert_eq!(path, dir.path().join("headset-tui-lights-state"));
    }

    #[test]
    fn lights_state_path_in_test_mode_uses_test_suffix() {
        let dir = tempdir().unwrap();
        let path = lights_state_path_in(dir.path(), Mode::Test);

        assert_eq!(path.file_name().unwrap(), "headset-tui-lights-state.test");
        assert_eq!(path, dir.path().join("headset-tui-lights-state.test"));
    }

    #[test]
    fn lights_state_path_in_stays_inside_given_directory() {
        let dir = tempdir().unwrap();

        for mode in [Mode::Normal, Mode::Test] {
            let path = lights_state_path_in(dir.path(), mode);

            assert!(path.starts_with(dir.path()));
            assert_eq!(path.parent(), Some(dir.path()));
        }
    }

    #[test]
    fn device_state_path_in_normal_mode_uses_plain_file_name() {
        let dir = tempdir().unwrap();
        let path = device_state_path_in(dir.path(), Mode::Normal);

        assert_eq!(path.file_name().unwrap(), "headset-tui-device-state");
        assert_eq!(path, dir.path().join("headset-tui-device-state"));
    }

    #[test]
    fn device_state_path_in_test_mode_uses_test_suffix() {
        let dir = tempdir().unwrap();
        let path = device_state_path_in(dir.path(), Mode::Test);

        assert_eq!(path.file_name().unwrap(), "headset-tui-device-state.test");
        assert_eq!(path, dir.path().join("headset-tui-device-state.test"));
    }

    #[test]
    fn device_state_path_in_stays_inside_given_directory() {
        let dir = tempdir().unwrap();

        for mode in [Mode::Normal, Mode::Test] {
            let path = device_state_path_in(dir.path(), mode);

            assert!(path.starts_with(dir.path()));
            assert_eq!(path.parent(), Some(dir.path()));
        }
    }

    #[test]
    fn normal_and_test_paths_are_distinct() {
        let dir = tempdir().unwrap();

        assert_ne!(
            config_path_in(dir.path(), Mode::Normal),
            config_path_in(dir.path(), Mode::Test)
        );
        assert_ne!(
            state_path_in(dir.path(), Mode::Normal),
            state_path_in(dir.path(), Mode::Test)
        );
        assert_ne!(
            level_path_in(dir.path(), Mode::Normal),
            level_path_in(dir.path(), Mode::Test)
        );
        assert_ne!(
            lights_state_path_in(dir.path(), Mode::Normal),
            lights_state_path_in(dir.path(), Mode::Test)
        );
        assert_ne!(
            device_state_path_in(dir.path(), Mode::Normal),
            device_state_path_in(dir.path(), Mode::Test)
        );
        assert_ne!(
            profiles_path_in(dir.path(), Mode::Normal),
            profiles_path_in(dir.path(), Mode::Test)
        );
    }

    #[test]
    fn profiles_path_in_uses_test_suffix_and_stays_inside_directory() {
        let dir = tempdir().unwrap();

        assert_eq!(
            profiles_path_in(dir.path(), Mode::Normal),
            dir.path().join("profiles.toml")
        );
        assert_eq!(
            profiles_path_in(dir.path(), Mode::Test),
            dir.path().join("profiles.test.toml")
        );
        for mode in [Mode::Normal, Mode::Test] {
            let path = profiles_path_in(dir.path(), mode);
            assert!(path.starts_with(dir.path()));
            assert_eq!(path.parent(), Some(dir.path()));
        }
        assert!(profiles_path(Mode::Normal).ends_with("profiles.toml"));
        assert!(profiles_path(Mode::Test).ends_with("profiles.test.toml"));
    }

    // ------------------------------------------------------------- defaults

    #[test]
    fn key_config_default_has_expected_bindings() {
        let keys = KeyConfig::default();

        assert_eq!(keys.dec1, ch('a'));
        assert_eq!(keys.dec10, ch('s'));
        assert_eq!(keys.inc1, ch('d'));
        assert_eq!(keys.inc10, ch('w'));
        assert_eq!(keys.full, ch('f'));
        assert_eq!(keys.none, ch('e'));
        assert_eq!(keys.quit, ch('q'));
        assert_eq!(keys.config, ch('c'));
        assert_eq!(keys.device, ch('m'));
        assert_eq!(keys.device_select, ch('p'));
        assert_eq!(keys.verbose, ch('v'));
        assert_eq!(keys.help, ch('?'));
    }

    #[test]
    fn config_default_uses_default_keys_presets_and_zero_sidetone() {
        let config = Config::default();

        assert_eq!(config.keys, KeyConfig::default());
        assert_eq!(config.default_sidetone, 0);
        assert_eq!(config.presets, [0, 32, 64, 96, 128]);
        assert_eq!(config.presets, DEFAULT_PRESETS);
        assert_eq!(config.device, None);
    }

    #[test]
    fn parse_presets_accepts_five_values() {
        assert_eq!(parse_presets("0,32,64,96,128"), Ok([0, 32, 64, 96, 128]));
        assert_eq!(
            parse_presets(" 1 , 20, 30 , 40,  128 "),
            Ok([1, 20, 30, 40, 128])
        );
    }

    #[test]
    fn parse_presets_rejects_invalid_lists() {
        for input in [
            "",
            "1,2,3,4",
            "1,2,3,4,5,6",
            "1,2,3,4,129",
            "1,2,3,4,-1",
            "1,2,3,4,x",
            "1,2,3,4,",
            "1,,3,4,5",
            "1,2,3,4,256",
            "1 2,3,4,5,6",
        ] {
            assert_eq!(
                parse_presets(input),
                Err("Presets must be 5 numbers between 0 and 128"),
                "{input:?}"
            );
        }
    }

    #[test]
    fn format_presets_joins_with_commas() {
        assert_eq!(format_presets(&[0, 32, 64, 96, 128]), "0,32,64,96,128");
        assert_eq!(format_presets(&[1, 2, 3, 4, 5]), "1,2,3,4,5");
    }

    // ------------------------------------------------------------ key fields

    #[test]
    fn key_fields_cover_every_binding() {
        let mut keys = KeyConfig::default();

        for (index, field) in KeyField::ALL.iter().enumerate() {
            let value = ch(char::from(b'a' + index as u8));
            field.set(&mut keys, value);
            assert_eq!(field.get(&keys), value, "{field:?}");
        }
    }

    #[test]
    fn key_fields_have_unique_names_and_non_empty_labels() {
        let mut names: Vec<&str> = KeyField::ALL.iter().map(|field| field.name()).collect();
        names.sort_unstable();
        let unique = {
            let mut sorted = names.clone();
            sorted.dedup();
            sorted
        };

        assert_eq!(names, unique);
        for field in KeyField::ALL {
            assert!(!field.label().is_empty(), "{field:?}");
        }
    }

    #[test]
    fn key_fields_include_device_select_in_the_table() {
        assert_eq!(KeyField::ALL.len(), 12);
        assert!(KeyField::ALL.contains(&KeyField::DeviceSelect));
        assert_eq!(KeyField::DeviceSelect.name(), "device_select");
        assert_eq!(KeyField::DeviceSelect.label(), "Select headset");
    }

    #[test]
    fn key_field_labels_and_names_are_stable() {
        for (field, label, name) in [
            (KeyField::Dec1, "Decrease sidetone by 1", "dec1"),
            (KeyField::Dec10, "Decrease sidetone by 10", "dec10"),
            (KeyField::Inc1, "Increase sidetone by 1", "inc1"),
            (KeyField::Inc10, "Increase sidetone by 10", "inc10"),
            (KeyField::Full, "Set sidetone to full (128)", "full"),
            (KeyField::None, "Set sidetone to none (0)", "none"),
            (KeyField::Config, "Open configuration menu", "config"),
            (KeyField::Device, "Open device controls", "device"),
            (KeyField::DeviceSelect, "Select headset", "device_select"),
            (KeyField::Verbose, "Toggle verbose mode", "verbose"),
            (KeyField::Help, "Show key help", "help"),
            (KeyField::Quit, "Quit the application", "quit"),
        ] {
            assert_eq!(field.label(), label, "{field:?}");
            assert_eq!(field.name(), name, "{field:?}");
        }
    }

    // ------------------------------------------------------- key conflicts

    #[test]
    fn normalise_char_lowercases() {
        assert_eq!(normalise_char('A'), 'a');
        assert_eq!(normalise_char('z'), 'z');
        assert_eq!(normalise_char('Ä'), 'ä');
    }

    #[test]
    fn default_bindings_have_no_conflict() {
        assert_eq!(KeyConfig::default().conflict(), None);
    }

    #[test]
    fn duplicate_bindings_are_detected() {
        let keys = KeyConfig {
            dec10: ch('a'),
            ..KeyConfig::default()
        };

        assert_eq!(
            keys.conflict(),
            Some(KeyConflict::Duplicate {
                field: KeyField::Dec10,
                key: ch('a'),
                other: KeyField::Dec1,
            })
        );
    }

    #[test]
    fn uppercase_duplicates_are_detected() {
        let keys = KeyConfig {
            dec1: KeyBinding::Char('A'),
            dec10: ch('a'),
            ..KeyConfig::default()
        };

        assert_eq!(
            keys.conflict(),
            Some(KeyConflict::Duplicate {
                field: KeyField::Dec10,
                key: ch('a'),
                other: KeyField::Dec1,
            })
        );
    }

    #[test]
    fn device_select_duplicates_are_detected() {
        let keys = KeyConfig {
            device_select: ch('a'),
            ..KeyConfig::default()
        };

        assert_eq!(
            keys.conflict(),
            Some(KeyConflict::Duplicate {
                field: KeyField::DeviceSelect,
                key: ch('a'),
                other: KeyField::Dec1,
            })
        );
    }

    #[test]
    fn device_select_rejects_reserved_bindings() {
        for key in reserved_bindings() {
            assert_eq!(
                KeyConfig::default().binding_available(KeyField::DeviceSelect, key),
                Err(KeyConflict::Reserved {
                    field: KeyField::DeviceSelect,
                    key: key.normalised(),
                }),
                "reserved key {key}"
            );
        }
    }

    fn reserved_bindings() -> Vec<KeyBinding> {
        let mut bindings: Vec<KeyBinding> = ['h', 'j', 'k', 'l', '+', '-', '1', '2', '3', '4', '5']
            .into_iter()
            .map(KeyBinding::Char)
            .collect();
        bindings.extend([
            KeyBinding::Special(SpecialKey::Left),
            KeyBinding::Special(SpecialKey::Right),
            KeyBinding::Special(SpecialKey::Up),
            KeyBinding::Special(SpecialKey::Down),
            KeyBinding::Special(SpecialKey::Esc),
        ]);
        bindings
    }

    #[test]
    fn reserved_bindings_are_detected() {
        for key in reserved_bindings() {
            let keys = KeyConfig {
                quit: key,
                ..KeyConfig::default()
            };

            assert_eq!(
                keys.conflict(),
                Some(KeyConflict::Reserved {
                    field: KeyField::Quit,
                    key: key.normalised(),
                }),
                "reserved key {key}"
            );
        }
    }

    #[test]
    fn binding_available_accepts_an_unused_key() {
        assert_eq!(
            KeyConfig::default().binding_available(KeyField::Dec1, ch('z')),
            Ok(())
        );
    }

    #[test]
    fn binding_available_rejects_another_fields_key() {
        assert_eq!(
            KeyConfig::default().binding_available(KeyField::Quit, ch('a')),
            Err(KeyConflict::Duplicate {
                field: KeyField::Quit,
                key: ch('a'),
                other: KeyField::Dec1,
            })
        );
    }

    #[test]
    fn binding_available_rejects_reserved_keys() {
        for key in reserved_bindings() {
            assert_eq!(
                KeyConfig::default().binding_available(KeyField::Dec1, key),
                Err(KeyConflict::Reserved {
                    field: KeyField::Dec1,
                    key: key.normalised(),
                }),
                "reserved key {key}"
            );
        }
    }

    #[test]
    fn binding_available_allows_the_fields_own_key() {
        let keys = KeyConfig::default();

        assert_eq!(keys.binding_available(KeyField::Dec1, ch('a')), Ok(()));
        assert_eq!(
            keys.binding_available(KeyField::Dec1, KeyBinding::Char('A')),
            Ok(())
        );
    }

    #[test]
    fn conflict_display_messages_are_stable() {
        assert_eq!(
            KeyConflict::Reserved {
                field: KeyField::Quit,
                key: ch('j'),
            }
            .to_string(),
            "quit: 'j' is reserved for a fixed shortcut"
        );
        assert_eq!(
            KeyConflict::Duplicate {
                field: KeyField::Quit,
                key: ch('a'),
                other: KeyField::Dec1,
            }
            .to_string(),
            "quit: 'a' is already bound to dec1"
        );
    }

    // ---------------------------------------------------------------- reads

    #[test]
    fn read_returns_none_for_missing_file() {
        let dir = tempdir().unwrap();

        assert_eq!(read(&dir.path().join("absent.toml")), None);
    }

    #[test]
    fn read_returns_none_for_invalid_toml() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "default_sidetone = \n").unwrap();

        assert_eq!(read(&path), None);
    }

    #[test]
    fn read_returns_none_for_directory() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::create_dir(&path).unwrap();

        assert_eq!(read(&path), None);
    }

    #[test]
    fn read_parses_all_fields() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, FULL_TOML).unwrap();

        assert_eq!(
            read(&path),
            Some(Config {
                keys: custom_keys(),
                default_sidetone: 37,
                presets: DEFAULT_PRESETS,
                device: None,
            })
        );
    }

    #[test]
    fn read_parses_configured_device_in_hex() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "device = \"0x1038:0x12AD\"\n").unwrap();

        let config = read(&path).expect("configured device should load");

        assert_eq!(config.device, Some(DeviceId::new(0x1038, 0x12ad)));
        assert_eq!(config.keys, KeyConfig::default());
    }

    #[test]
    fn old_config_without_device_has_no_device() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, FULL_TOML).unwrap();

        let config = read(&path).expect("old config without device should load");

        assert_eq!(config.device, None);
    }

    #[test]
    fn read_rejects_invalid_device_strings() {
        for value in ["\"bogus\"", "\"12345:1\"", "1234"] {
            let dir = tempdir().unwrap();
            let path = dir.path().join("config.toml");
            fs::write(&path, format!("device = {value}\n")).unwrap();

            assert_eq!(read(&path), None, "{value}");
        }
    }

    #[test]
    fn cli_device_overrides_config_device() {
        let config_device = DeviceId::new(0x1038, 0x12ad);
        let cli_device = DeviceId::new(0xf00b, 0xa00c);
        let config = Config {
            device: Some(config_device),
            ..Config::default()
        };

        assert_eq!(resolve_device(Some(cli_device), &config), Some(cli_device));
        assert_eq!(resolve_device(None, &config), Some(config_device));
        assert_eq!(resolve_device(None, &Config::default()), None);
    }

    #[test]
    fn old_config_without_presets_uses_default_presets() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, FULL_TOML).unwrap();

        let config = read(&path).expect("old config without presets should load");

        assert_eq!(config.presets, DEFAULT_PRESETS);
    }

    #[test]
    fn read_parses_configured_presets() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "default_sidetone = 37\npresets = [1, 20, 30, 40, 128]\n",
        )
        .unwrap();

        let config = read(&path).expect("explicit presets should load");

        assert_eq!(config.presets, [1, 20, 30, 40, 128]);
        assert_eq!(config.keys, KeyConfig::default());
    }

    #[test]
    fn old_config_without_help_binds_question_mark() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, FULL_TOML).unwrap();

        let config = read(&path).expect("old config without help should load");

        assert_eq!(config.keys.help, ch('?'));
        assert_eq!(config.keys, custom_keys());
    }

    #[test]
    fn old_config_without_device_binds_m() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, FULL_TOML).unwrap();

        let config = read(&path).expect("old config without device should load");

        assert_eq!(config.keys.device, ch('m'));
        assert_eq!(config.keys, custom_keys());
    }

    #[test]
    fn old_config_without_device_select_binds_p() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, FULL_TOML).unwrap();

        let config = read(&path).expect("old config without device_select should load");

        assert_eq!(config.keys.device_select, ch('p'));
        assert_eq!(config.keys, custom_keys());
    }

    #[test]
    fn read_defaults_missing_sidetone_to_zero() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "[keys]\ndec1 = \"z\"\ndec10 = \"y\"\ninc1 = \"x\"\ninc10 = \"w\"\n\
             full = \"v\"\nnone = \"u\"\nconfig = \"t\"\nverbose = \"s\"\nquit = \"r\"\n",
        )
        .unwrap();

        let config = read(&path).expect("valid config");

        assert_eq!(config.default_sidetone, 0);
        assert_eq!(config.keys, custom_keys());
    }

    #[test]
    fn read_fills_missing_key_fields_from_defaults() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[keys]\ndec1 = \"z\"\ndec10 = \"y\"\n").unwrap();

        let config = read(&path).expect("partial key section should load");

        assert_eq!(config.keys.dec1, ch('z'));
        assert_eq!(config.keys.dec10, ch('y'));
        assert_eq!(config.keys.inc1, ch('d'));
        assert_eq!(config.keys.quit, ch('q'));
        assert_eq!(config.keys.verbose, ch('v'));
    }

    #[test]
    fn read_fills_a_missing_keys_section_from_defaults() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "default_sidetone = 42\n").unwrap();

        let config = read(&path).expect("config without keys should load");

        assert_eq!(config.default_sidetone, 42);
        assert_eq!(config.keys, KeyConfig::default());
    }

    #[test]
    fn read_accepts_canonical_binding_strings() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "[keys]\nfull = \"space\"\nnone = \"ctrl+n\"\nverbose = \"f5\"\nquit = \"+\"\n",
        )
        .unwrap();

        let config = read(&path).expect("canonical binding strings should load");

        assert_eq!(config.keys.full, KeyBinding::Special(SpecialKey::Space));
        assert_eq!(config.keys.none, KeyBinding::Ctrl('n'));
        assert_eq!(config.keys.verbose, KeyBinding::Special(SpecialKey::F(5)));
        assert_eq!(config.keys.quit, KeyBinding::Char('+'));
        assert_eq!(config.keys.dec1, ch('a'));
    }

    #[test]
    fn read_rejects_invalid_binding_strings() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[keys]\ndec1 = \"alt+n\"\n").unwrap();

        assert_eq!(read(&path), None);
    }

    #[test]
    fn old_config_without_device_select_avoids_a_legacy_p_binding() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[keys]\nverbose = \"p\"\n").unwrap();

        let config = read(&path).expect("legacy config should load");

        assert_eq!(config.keys.verbose, ch('p'));
        assert_ne!(config.keys.device_select, ch('p'));
        assert_eq!(config.keys.conflict(), None);
        assert!(!is_reserved_binding(config.keys.device_select));
        assert!(!matches!(config.keys.device_select, KeyBinding::Special(_)));
        let fallback = config.keys.device_select.to_string();
        assert_eq!(fallback.len(), 1);
        assert!(fallback.chars().next().unwrap().is_ascii_lowercase());
        // Unrelated missing fields still use their defaults.
        assert_eq!(config.keys.device, ch('m'));
        assert_eq!(config.keys.help, ch('?'));
    }

    #[test]
    fn old_config_without_device_select_avoids_uppercase_p_binding() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[keys]\nverbose = \"P\"\n").unwrap();

        let config = read(&path).expect("legacy config should load");

        assert_eq!(config.keys.verbose, ch('p'));
        assert_ne!(config.keys.device_select, ch('p'));
        assert_eq!(config.keys.conflict(), None);
    }

    #[test]
    fn explicit_device_select_conflicts_still_report_a_duplicate() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[keys]\nverbose = \"p\"\ndevice_select = \"p\"\n").unwrap();

        let config = read(&path).expect("explicit bindings should load");

        assert_eq!(config.keys.verbose, ch('p'));
        assert_eq!(config.keys.device_select, ch('p'));
        assert_eq!(
            config.keys.conflict(),
            Some(KeyConflict::Duplicate {
                field: KeyField::Verbose,
                key: ch('p'),
                other: KeyField::DeviceSelect,
            })
        );
    }

    #[test]
    fn read_tolerates_unknown_fields() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "default_sidetone = 12\nfuture_option = \"ignored\"\n\n\
             [keys]\ndec1 = \"a\"\ndec10 = \"s\"\ninc1 = \"d\"\ninc10 = \"w\"\n\
             full = \"f\"\nnone = \"e\"\nconfig = \"c\"\nverbose = \"v\"\nquit = \"q\"\n\
             future_key = \"nope\"\n",
        )
        .unwrap();

        let config = read(&path).expect("unknown fields should be tolerated");

        assert_eq!(config.default_sidetone, 12);
        assert_eq!(config.keys, KeyConfig::default());
    }

    // ---------------------------------------------------------------- saves

    #[test]
    fn save_and_read_roundtrip_preserves_values() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let config = Config {
            keys: custom_keys(),
            default_sidetone: 77,
            presets: [1, 2, 3, 4, 5],
            device: Some(DeviceId::new(0x1038, 0x12ad)),
        };

        save_to_path(&path, &config).unwrap();

        assert_eq!(read(&path), Some(config));
    }

    #[test]
    fn save_write_device_only_when_configured() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");

        save_to_path(&path, &Config::default()).unwrap();
        let content = fs::read_to_string(&path).unwrap();
        let document: toml::Value = toml::from_str(&content).unwrap();
        assert!(document.get("device").is_none());
        assert!(document["keys"].get("device").is_some());

        let configured = Config {
            device: Some(DeviceId::new(0xf00b, 0xa00c)),
            ..Config::default()
        };
        save_to_path(&path, &configured).unwrap();
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("device = \"f00b:a00c\""));
        assert_eq!(read(&path), Some(configured));
    }

    #[test]
    fn save_creates_nested_parent_directories() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("nested/deeper/config.toml");
        let config = Config {
            keys: KeyConfig::default(),
            default_sidetone: 3,
            ..Config::default()
        };

        assert!(!path.parent().unwrap().exists());

        save_to_path(&path, &config).unwrap();

        assert!(path.exists());
        assert!(path.parent().unwrap().is_dir());
        assert_eq!(read(&path), Some(config));
    }

    #[test]
    fn save_writes_valid_toml_with_expected_sections() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let config = Config {
            keys: custom_keys(),
            default_sidetone: 21,
            ..Config::default()
        };

        save_to_path(&path, &config).unwrap();

        let content = fs::read_to_string(&path).unwrap();

        assert!(content.contains("[keys]"));
        assert!(content.contains("default_sidetone"));
        assert!(content.contains("presets"));
        assert_eq!(toml::from_str::<Config>(&content).unwrap(), config);
    }

    #[test]
    fn save_overwrites_existing_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "this is not valid toml = \n").unwrap();

        let config = Config {
            keys: KeyConfig::default(),
            default_sidetone: 10,
            ..Config::default()
        };

        save_to_path(&path, &config).unwrap();

        assert_eq!(read(&path), Some(config));
    }

    // --------------------------------------------------------- load_or_create

    #[test]
    fn load_or_create_writes_defaults_when_missing() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("sub/config.toml");

        assert!(!path.exists());

        let config = load_or_create(&path);

        assert_eq!(config, Config::default());
        assert!(path.exists());
        assert_eq!(read(&path), Some(Config::default()));
    }

    #[test]
    fn load_or_create_keeps_existing_config() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let stored = Config {
            keys: custom_keys(),
            default_sidetone: 55,
            ..Config::default()
        };
        save_to_path(&path, &stored).unwrap();
        let before = fs::read_to_string(&path).unwrap();

        let loaded = load_or_create(&path);

        assert_eq!(loaded, stored);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn load_or_create_keeps_an_invalid_config_on_disk() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let broken = "default_sidetone = \"not a number\"\n";
        fs::write(&path, broken).unwrap();

        let loaded = load_or_create(&path);

        // Defaults are used for this run, but the broken file is preserved so a
        // typo never destroys the user's own bindings.
        assert_eq!(loaded, Config::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        assert_eq!(read(&path), None);
    }

    #[test]
    fn load_or_create_keeps_a_config_that_is_not_utf8() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let broken = [0xff_u8, 0xfe, 0x00, 0x01];
        fs::write(&path, broken).unwrap();

        let loaded = load_or_create(&path);

        assert_eq!(loaded, Config::default());
        assert_eq!(fs::read(&path).unwrap(), broken);
    }

    // ------------------------------------------------- persist_device_selection

    #[test]
    fn persist_device_selection_preserves_existing_settings() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let stored = Config {
            keys: custom_keys(),
            default_sidetone: 55,
            presets: [1, 2, 3, 4, 5],
            device: None,
        };
        save_to_path(&path, &stored).unwrap();
        let device = DeviceId::new(0xf00b, 0xa00c);

        let (saved, error) = persist_device_selection(&path, device);
        assert_eq!(error, None);

        let expected = Config {
            device: Some(device),
            ..stored
        };
        assert_eq!(saved, expected);
        assert_eq!(read(&path), Some(expected));
    }

    #[test]
    fn persist_device_selection_creates_missing_config_with_device() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("nested/config.toml");
        let device = DeviceId::new(0x1038, 0x12ad);

        let (saved, error) = persist_device_selection(&path, device);
        assert_eq!(error, None);

        assert_eq!(
            saved,
            Config {
                device: Some(device),
                ..Config::default()
            }
        );
        assert_eq!(read(&path), Some(saved));
    }

    #[test]
    fn persist_device_selection_leaves_invalid_config_untouched() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let device = DeviceId::new(0xf00b, 0xa00c);

        for broken in [
            b"default_sidetone = \"not a number\"\n".to_vec(),
            vec![0xff_u8, 0xfe, 0x00, 0x01],
        ] {
            fs::write(&path, &broken).unwrap();

            let (fallback, error) = persist_device_selection(&path, device);
            assert!(error.is_some());
            assert_eq!(
                fallback,
                Config {
                    device: Some(device),
                    ..Config::default()
                }
            );
            assert_eq!(fs::read(&path).unwrap(), broken);
            assert_eq!(read(&path), None);
        }
    }

    #[test]
    fn persist_device_selection_reports_save_failure() {
        let dir = tempdir().unwrap();
        let device = DeviceId::new(0xf00b, 0xa00c);

        let directory_path = dir.path().join("config-dir");
        fs::create_dir(&directory_path).unwrap();
        let (fallback, error) = persist_device_selection(&directory_path, device);
        assert!(error.is_some());
        assert_eq!(
            fallback,
            Config {
                device: Some(device),
                ..Config::default()
            }
        );
        assert!(directory_path.is_dir());

        let blocker = dir.path().join("blocker");
        fs::write(&blocker, "not a directory").unwrap();
        let blocked_path = blocker.join("config.toml");
        let (fallback, error) = persist_device_selection(&blocked_path, device);
        assert!(error.is_some());
        assert_eq!(
            fallback,
            Config {
                device: Some(device),
                ..Config::default()
            }
        );
        assert!(!blocked_path.exists());
        assert_eq!(fs::read_to_string(&blocker).unwrap(), "not a directory");
    }

    #[cfg(unix)]
    #[test]
    fn persist_device_selection_keeps_loaded_config_when_save_fails() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let stored = Config {
            keys: custom_keys(),
            default_sidetone: 77,
            presets: [1, 2, 3, 4, 5],
            device: None,
        };
        save_to_path(&path, &stored).unwrap();
        let before = fs::read_to_string(&path).unwrap();

        let read_only_dir = tempdir().unwrap();
        let locked_dir = read_only_dir.path().join("locked");
        fs::create_dir(&locked_dir).unwrap();
        let locked_path = locked_dir.join("config.toml");
        fs::copy(&path, &locked_path).unwrap();
        fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o555)).unwrap();

        let result = persist_device_selection(&locked_path, DeviceId::new(0xf00b, 0xa00c));

        // Root ignores directory permissions; only assert when the write was
        // actually denied.
        if result.1.is_some() {
            let device = DeviceId::new(0xf00b, 0xa00c);
            assert_eq!(
                result.0,
                Config {
                    device: Some(device),
                    ..stored.clone()
                }
            );
            assert_eq!(fs::read_to_string(&locked_path).unwrap(), before);
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                before,
                "original config must remain untouched"
            );
        }

        fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(read(&path), Some(stored));
    }

    // -------------------------------------------------------------- dialogs

    #[test]
    fn dialog_saves_sidetone_and_keys_on_w() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");

        let output = run_dialog(&path, &keep_all_then("64", "w"));

        let config = read(&path).expect("dialog should write the file");
        assert_eq!(config.default_sidetone, 64);
        assert_eq!(config.keys, KeyConfig::default());
        assert!(output.contains(&format!("Configuration saved to {}", path.display())));
    }

    #[test]
    fn dialog_rejects_non_numeric_then_accepts_valid_sidetone() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["not-a-number", "64", ""];
        lines.extend(EMPTY_KEYS);
        lines.push("w");

        let output = run_dialog(&path, &lines);

        assert!(output.contains("Invalid input"));
        assert_eq!(read(&path).unwrap().default_sidetone, 64);
    }

    #[test]
    fn dialog_rejects_out_of_range_then_accepts_valid_sidetone() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["129", "64", ""];
        lines.extend(EMPTY_KEYS);
        lines.push("w");

        let output = run_dialog(&path, &lines);

        assert!(output.contains("Please enter a value between 0 and 128"));
        assert_eq!(read(&path).unwrap().default_sidetone, 64);
    }

    #[test]
    fn dialog_empty_sidetone_keeps_existing_value() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let stored = Config {
            keys: KeyConfig::default(),
            default_sidetone: 42,
            ..Config::default()
        };
        save_to_path(&path, &stored).unwrap();

        run_dialog(&path, &keep_all_then("", "w"));

        assert_eq!(read(&path).unwrap().default_sidetone, 42);
    }

    #[test]
    fn dialog_saves_presets() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["64", "1, 20,30,40,120"];
        lines.extend(EMPTY_KEYS);
        lines.push("w");

        run_dialog(&path, &lines);

        let config = read(&path).expect("dialog should write the file");
        assert_eq!(config.default_sidetone, 64);
        assert_eq!(config.presets, [1, 20, 30, 40, 120]);
    }

    #[test]
    fn dialog_rejects_invalid_presets_and_reprompts() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["64", "1,2,3", "1,2,3,4,129", "0,16,32,64,128"];
        lines.extend(EMPTY_KEYS);
        lines.push("w");

        let output = run_dialog(&path, &lines);

        assert!(output.contains("Presets must be 5 numbers between 0 and 128"));
        let config = read(&path).expect("dialog should write the file");
        assert_eq!(config.presets, [0, 16, 32, 64, 128]);
    }

    #[test]
    fn dialog_empty_presets_keep_existing_value() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let stored = Config {
            presets: [1, 2, 3, 4, 5],
            ..Config::default()
        };
        save_to_path(&path, &stored).unwrap();

        run_dialog(&path, &keep_all_then("", "w"));

        assert_eq!(read(&path).unwrap().presets, [1, 2, 3, 4, 5]);
    }

    #[test]
    fn dialog_parses_canonical_key_bindings() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let lines = [
            "50", "", "ctrl+a", "f5", "space", "enter", "tab", "backtab", "ctrl+n", "delete", "p",
            "?", "m", "z", "w",
        ];

        let output = run_dialog(&path, &lines);

        let config = read(&path).expect("dialog should write the file");
        assert_eq!(config.default_sidetone, 50);
        assert_eq!(
            config.keys,
            KeyConfig {
                dec1: KeyBinding::Ctrl('a'),
                dec10: KeyBinding::Special(SpecialKey::F(5)),
                inc1: KeyBinding::Special(SpecialKey::Space),
                inc10: KeyBinding::Special(SpecialKey::Enter),
                full: KeyBinding::Special(SpecialKey::Tab),
                none: KeyBinding::Special(SpecialKey::BackTab),
                config: KeyBinding::Ctrl('n'),
                device: KeyBinding::Special(SpecialKey::Delete),
                device_select: ch('p'),
                verbose: ch('?'),
                help: ch('m'),
                quit: ch('z'),
            }
        );
        assert!(!output.contains("Changes discarded"));
    }

    #[test]
    fn dialog_accepts_a_literal_space_as_binding() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["50", ""];
        lines.extend(["", "", " ", "", "", "", "", "", "", "", "", ""]);
        lines.push("w");

        run_dialog(&path, &lines);

        let config = read(&path).expect("dialog should write the file");
        assert_eq!(config.keys.inc1, KeyBinding::Special(SpecialKey::Space));
    }

    #[test]
    fn dialog_normalizes_uppercase_binding_strings() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let lines = [
            "50", "", "A", "CTRL+N", "F", "W", "E", "C", "M", "V", "P", "Q", "?", "Z", "w",
        ];

        run_dialog(&path, &lines);

        let config = read(&path).expect("dialog should write the file");
        assert_eq!(config.keys.dec1, ch('a'));
        assert_eq!(config.keys.dec10, KeyBinding::Ctrl('n'));
        assert_eq!(config.keys.quit, ch('z'));
    }

    #[test]
    fn dialog_rejects_invalid_binding_and_reprompts() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["50", "", "alt+n", "z"];
        lines.extend(["", "", "", "", "", "", "", "", "", "", ""]);
        lines.push("w");

        let output = run_dialog(&path, &lines);

        assert!(output.contains("invalid key binding 'alt+n'"));
        assert!(output.contains("only Ctrl is supported as a modifier"));
        assert_eq!(read(&path).unwrap().keys.dec1, ch('z'));
    }

    #[test]
    fn dialog_trims_whitespace_around_answers() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let lines = [
            " 64 ", "", " Z ", " y ", " x ", " w ", " v ", " u ", " t ", " M ", " P ", " s ",
            " ? ", " r ", " W ",
        ];

        run_dialog(&path, &lines);

        let config = read(&path).expect("dialog should write the file");
        assert_eq!(config.default_sidetone, 64);
        assert_eq!(config.keys, custom_keys());
    }

    #[test]
    fn dialog_empty_line_discards_changes() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");

        let output = run_dialog(&path, &keep_all_then("64", ""));

        assert!(!path.exists());
        assert!(output.contains("Changes discarded"));
    }

    #[test]
    fn dialog_esc_discards_changes_case_insensitively() {
        for answer in ["esc", "ESC", "Esc"] {
            let dir = tempdir().unwrap();
            let path = dir.path().join("config.toml");

            let output = run_dialog(&path, &keep_all_then("64", answer));

            assert!(!path.exists(), "{answer:?} should discard");
            assert!(output.contains("Changes discarded"));
        }
    }

    #[test]
    fn dialog_discard_leaves_existing_file_unchanged() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let stored = Config {
            keys: custom_keys(),
            default_sidetone: 42,
            ..Config::default()
        };
        save_to_path(&path, &stored).unwrap();
        let before = fs::read_to_string(&path).unwrap();

        let mut lines = vec!["10", ""];
        lines.extend(["b", "c", "d", "e", "g", "i", "m", "f", "n", "o", "p", "q"]);
        lines.push("esc");
        run_dialog(&path, &lines);

        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert_eq!(read(&path), Some(stored));
    }

    #[test]
    fn dialog_rejects_duplicate_bindings_and_reprompts() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["50", ""];

        // First pass: dec1 collides with the default dec10 binding.
        lines.extend(["s", "", "", "", "", "", "", "", "", "", "", ""]);
        // Second pass: move dec1 to a free key.
        lines.extend(["b", "", "", "", "", "", "", "", "", "", "", ""]);
        lines.push("w");

        let output = run_dialog(&path, &lines);

        assert!(output.contains("Invalid keybindings: dec10: 's' is already bound to dec1"));
        let config = read(&path).expect("dialog should write the file");
        assert_eq!(config.keys.dec1, ch('b'));
        assert_eq!(config.keys.dec10, ch('s'));
    }

    #[test]
    fn dialog_rejects_reserved_bindings_and_reprompts() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["50", ""];

        // First pass: h is reserved for the fixed sidetone shortcut.
        lines.extend(["h", "", "", "", "", "", "", "", "", "", "", ""]);
        // Second pass: use a free key.
        lines.extend(["b", "", "", "", "", "", "", "", "", "", "", ""]);
        lines.push("w");

        let output = run_dialog(&path, &lines);

        assert!(output.contains("Invalid keybindings: dec1: 'h' is reserved for a fixed shortcut"));
        assert_eq!(read(&path).unwrap().keys.dec1, ch('b'));
    }

    #[test]
    fn dialog_rejects_plus_as_reserved_and_reprompts() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["50", ""];
        lines.extend(["+", "", "", "", "", "", "", "", "", "", "", ""]);
        lines.extend(["b", "", "", "", "", "", "", "", "", "", "", ""]);
        lines.push("w");

        let output = run_dialog(&path, &lines);

        assert!(output.contains("Invalid keybindings: dec1: '+' is reserved for a fixed shortcut"));
        assert_eq!(read(&path).unwrap().keys.dec1, ch('b'));
    }

    #[test]
    fn dialog_allows_swapping_two_bindings_in_one_pass() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["50", ""];
        lines.extend(["s", "a", "", "", "", "", "", "", "", "", "", ""]);
        lines.push("w");

        run_dialog(&path, &lines);

        let config = read(&path).expect("dialog should write the file");
        assert_eq!(config.keys.dec1, ch('s'));
        assert_eq!(config.keys.dec10, ch('a'));
    }

    #[test]
    fn dialog_unknown_save_answer_then_writes() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["64", ""];
        lines.extend(EMPTY_KEYS);
        lines.extend(["maybe", "w"]);

        let output = run_dialog(&path, &lines);

        assert!(path.exists());
        assert!(output.contains("Configuration saved to"));
        assert_eq!(read(&path).unwrap().default_sidetone, 64);
    }

    #[test]
    fn dialog_eof_at_sidetone_prompt_discards() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");

        let output = run_dialog(&path, &[]);

        assert!(!path.exists());
        assert!(output.contains("Input closed, changes discarded"));
    }

    #[test]
    fn dialog_eof_at_presets_prompt_discards() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");

        let output = run_dialog(&path, &["64"]);

        assert!(!path.exists());
        assert!(output.contains("Input closed, changes discarded"));
    }

    #[test]
    fn dialog_eof_at_key_prompt_discards() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");

        let output = run_dialog(&path, &["64", ""]);

        assert!(!path.exists());
        assert!(output.contains("Input closed, changes discarded"));
    }

    #[test]
    fn dialog_eof_at_save_prompt_discards() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut lines = vec!["64", ""];
        lines.extend(EMPTY_KEYS);

        let output = run_dialog(&path, &lines);

        assert!(!path.exists());
        assert!(output.contains("Changes discarded"));
    }

    #[test]
    fn dialog_output_contains_prompts_and_sections() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");

        let output = run_dialog(&path, &keep_all_then("64", "w"));

        for expected in [
            "=== Headset Control Configuration ===",
            "Default sidetone level (0-128):",
            "Sidetone presets (1-5):",
            "=== Key Bindings ===",
            "Decrease sidetone by 1 (dec1):",
            "Decrease sidetone by 10 (dec10):",
            "Increase sidetone by 1 (inc1):",
            "Increase sidetone by 10 (inc10):",
            "Set sidetone to full (128) (full):",
            "Set sidetone to none (0) (none):",
            "Open configuration menu (config):",
            "Open device controls (device):",
            "Toggle verbose mode (verbose):",
            "Show key help (help):",
            "Quit the application (quit):",
            "Save changes? (w - write, esc - discard)",
            "> ",
            "Configuration saved to",
        ] {
            assert!(output.contains(expected), "missing prompt: {expected:?}");
        }
    }

    #[test]
    fn dialog_uses_existing_config_as_starting_values() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let stored = Config {
            keys: KeyConfig {
                dec1: ch('z'),
                ..KeyConfig::default()
            },
            default_sidetone: 42,
            ..Config::default()
        };
        save_to_path(&path, &stored).unwrap();

        let output = run_dialog(&path, &keep_all_then("", "esc"));

        assert!(output.contains("Default sidetone level (0-128): [42]"));
        assert!(output.contains("Sidetone presets (1-5): [0,32,64,96,128]"));
        assert!(output.contains("Decrease sidetone by 1 (dec1): [z]"));
        assert!(output.contains("Decrease sidetone by 10 (dec10): [s]"));
    }
}
