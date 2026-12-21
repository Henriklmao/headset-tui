//! HeadsetControl protocol: device status, errors and backends.

use crate::cli::Mode;
use crate::equalizer::{
    EqualizerInfo, ParametricBand, equalizer_arg, parametric_arg, parse_equalizer_info,
    parse_equalizer_preset_curves,
};
use serde::Deserialize;
use std::fmt;
use std::process::{Command, Stdio};
use std::str::FromStr;

/// Flag passed to `headsetcontrol` to make it use its built-in mock device.
pub const TEST_DEVICE_FLAG: &str = "--test-device";

/// Highest sidetone level HeadsetControl accepts.
pub const SIDETONE_MAX: u8 = 128;

/// USB vendor/product pair identifying a headset.
///
/// Textual form is the `vid:pid` hex pair HeadsetControl expects, e.g.
/// `1038:12ad` or `0x1038:0x12ad`. The canonical [`Display`](fmt::Display)
/// output is always `{:04x}:{:04x}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DeviceId {
    pub vendor: u16,
    pub product: u16,
}

impl DeviceId {
    pub const fn new(vendor: u16, product: u16) -> Self {
        Self { vendor, product }
    }
}

/// Why a textual device ID could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceIdParseError {
    value: String,
}

impl fmt::Display for DeviceIdParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid device '{}': expected VID:PID in hex (e.g. 1038:12ad)",
            self.value
        )
    }
}

impl std::error::Error for DeviceIdParseError {}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04x}:{:04x}", self.vendor, self.product)
    }
}

fn parse_hex_component(part: &str) -> Option<u16> {
    let digits = part
        .strip_prefix("0x")
        .or_else(|| part.strip_prefix("0X"))
        .unwrap_or(part);

    if digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }

    u16::from_str_radix(digits, 16).ok()
}

impl FromStr for DeviceId {
    type Err = DeviceIdParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let error = || DeviceIdParseError {
            value: input.to_string(),
        };

        let Some((vendor, product)) = input.split_once(':') else {
            return Err(error());
        };

        let vendor = parse_hex_component(vendor).ok_or_else(error)?;
        let product = parse_hex_component(product).ok_or_else(error)?;

        Ok(Self { vendor, product })
    }
}

impl serde::Serialize for DeviceId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for DeviceId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// Battery state as reported (or derived) by HeadsetControl.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryState {
    Charging,
    Good,
    Medium,
    Low,
    Unavailable,
}

impl BatteryState {
    /// Map a HeadsetControl battery status and level onto a [`BatteryState`].
    pub fn from_headsetcontrol(status: &str, level: i32) -> Self {
        match status {
            "BATTERY_UNAVAILABLE" => BatteryState::Unavailable,
            "BATTERY_CHARGING" => BatteryState::Charging,
            _ if level > 50 => BatteryState::Good,
            _ if level >= 15 => BatteryState::Medium,
            _ => BatteryState::Low,
        }
    }

    /// Short human readable label for the verbose status panel.
    pub fn label(self) -> &'static str {
        match self {
            BatteryState::Charging => "Charging",
            BatteryState::Good => "Good",
            BatteryState::Medium => "Medium",
            BatteryState::Low => "Low",
            BatteryState::Unavailable => "Unavailable",
        }
    }
}

/// Active noise cancelling mode passed to `headsetcontrol --anc`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AncMode {
    #[default]
    Off,
    NoiseCancelling,
    Ambient,
}

impl AncMode {
    /// Numeric mode index, also used in the device state cache.
    pub const fn index(self) -> u8 {
        match self {
            AncMode::Off => 0,
            AncMode::NoiseCancelling => 1,
            AncMode::Ambient => 2,
        }
    }

    /// Parse a numeric mode index; invalid values yield `None`.
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(AncMode::Off),
            1 => Some(AncMode::NoiseCancelling),
            2 => Some(AncMode::Ambient),
            _ => None,
        }
    }

    /// The next mode in the `Off -> Noise cancelling -> Ambient` cycle.
    pub const fn next(self) -> Self {
        match self {
            AncMode::Off => AncMode::NoiseCancelling,
            AncMode::NoiseCancelling => AncMode::Ambient,
            AncMode::Ambient => AncMode::Off,
        }
    }

    /// Numeric argument accepted by `headsetcontrol --anc`.
    pub const fn as_arg(self) -> &'static str {
        match self {
            AncMode::Off => "0",
            AncMode::NoiseCancelling => "1",
            AncMode::Ambient => "2",
        }
    }

    /// Short human readable label.
    pub const fn label(self) -> &'static str {
        match self {
            AncMode::Off => "Off",
            AncMode::NoiseCancelling => "Noise cancelling",
            AncMode::Ambient => "Ambient",
        }
    }
}

impl serde::Serialize for AncMode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_u8(self.index())
    }
}

impl<'de> serde::Deserialize<'de> for AncMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let index = u8::deserialize(deserializer)?;
        Self::from_index(index)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid ANC mode {index}")))
    }
}

/// Microphone noise filter passed to `headsetcontrol --noise-filter`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NoiseFilter {
    #[default]
    Off,
    Low,
    High,
}

impl NoiseFilter {
    /// Numeric filter index, also used in the device state cache.
    pub const fn index(self) -> u8 {
        match self {
            NoiseFilter::Off => 0,
            NoiseFilter::Low => 1,
            NoiseFilter::High => 2,
        }
    }

    /// Parse a numeric filter index; invalid values yield `None`.
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(NoiseFilter::Off),
            1 => Some(NoiseFilter::Low),
            2 => Some(NoiseFilter::High),
            _ => None,
        }
    }

    /// The next filter in the `Off -> Low -> High` cycle.
    pub const fn next(self) -> Self {
        match self {
            NoiseFilter::Off => NoiseFilter::Low,
            NoiseFilter::Low => NoiseFilter::High,
            NoiseFilter::High => NoiseFilter::Off,
        }
    }

    /// Numeric argument accepted by `headsetcontrol --noise-filter`.
    pub const fn as_arg(self) -> &'static str {
        match self {
            NoiseFilter::Off => "0",
            NoiseFilter::Low => "1",
            NoiseFilter::High => "2",
        }
    }

    /// Short human readable label.
    pub const fn label(self) -> &'static str {
        match self {
            NoiseFilter::Off => "Off",
            NoiseFilter::Low => "Low",
            NoiseFilter::High => "High",
        }
    }
}

impl serde::Serialize for NoiseFilter {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_u8(self.index())
    }
}

impl<'de> serde::Deserialize<'de> for NoiseFilter {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let index = u8::deserialize(deserializer)?;
        Self::from_index(index)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid noise filter {index}")))
    }
}

/// An 8-bit RGB color as passed to `headsetcontrol --light-color`.
///
/// [`Display`](fmt::Display) and [`to_hex`](Self::to_hex) produce the CLI
/// form `rrggbb` without a leading `#`; the UI may display it with `#`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parse `RRGGBB` or `#RRGGBB`, case-insensitively.
    ///
    /// Anything other than exactly six hex digits, optionally preceded by a
    /// single `#`, is rejected.
    pub fn parse(input: &str) -> Option<Self> {
        let digits = input.strip_prefix('#').unwrap_or(input);
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }

        let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
        let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
        let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }

    /// Lowercase `rrggbb` without `#`, suitable for the CLI argument.
    pub fn to_hex(self) -> String {
        format!("{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl serde::Serialize for Rgb {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> serde::Deserialize<'de> for Rgb {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid RGB color '{text}'")))
    }
}

/// ANC mode the headset starts in when powered on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AncStartupMode {
    #[default]
    Off,
    NoiseCancelling,
    Ambient,
    ModeAtPowerOff,
}

impl AncStartupMode {
    /// Numeric mode index, also used in the device state cache.
    pub const fn index(self) -> u8 {
        match self {
            AncStartupMode::Off => 0,
            AncStartupMode::NoiseCancelling => 1,
            AncStartupMode::Ambient => 2,
            AncStartupMode::ModeAtPowerOff => 3,
        }
    }

    /// Parse a numeric mode index; invalid values yield `None`.
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(AncStartupMode::Off),
            1 => Some(AncStartupMode::NoiseCancelling),
            2 => Some(AncStartupMode::Ambient),
            3 => Some(AncStartupMode::ModeAtPowerOff),
            _ => None,
        }
    }

    /// The next mode in the `0 -> 1 -> 2 -> 3 -> 0` cycle.
    pub const fn next(self) -> Self {
        match self {
            AncStartupMode::Off => AncStartupMode::NoiseCancelling,
            AncStartupMode::NoiseCancelling => AncStartupMode::Ambient,
            AncStartupMode::Ambient => AncStartupMode::ModeAtPowerOff,
            AncStartupMode::ModeAtPowerOff => AncStartupMode::Off,
        }
    }

    /// Numeric argument accepted by `headsetcontrol --anc-startup-mode`.
    pub const fn as_arg(self) -> &'static str {
        match self {
            AncStartupMode::Off => "0",
            AncStartupMode::NoiseCancelling => "1",
            AncStartupMode::Ambient => "2",
            AncStartupMode::ModeAtPowerOff => "3",
        }
    }

    /// Short human readable label.
    pub const fn label(self) -> &'static str {
        match self {
            AncStartupMode::Off => "Off",
            AncStartupMode::NoiseCancelling => "Noise cancelling",
            AncStartupMode::Ambient => "Ambient",
            AncStartupMode::ModeAtPowerOff => "Mode at power off",
        }
    }
}

impl serde::Serialize for AncStartupMode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_u8(self.index())
    }
}

impl<'de> serde::Deserialize<'de> for AncStartupMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let index = u8::deserialize(deserializer)?;
        Self::from_index(index)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid ANC startup mode {index}")))
    }
}

/// Which ANC modes the headset's ANC button cycles through.
///
/// The cache stores the active mode names as a JSON string array in the fixed
/// order `off`, `anc`, `ambient`, e.g. `["off", "ambient"]`. Deserialization
/// is tolerant: unknown names and non-string entries are ignored, a single
/// comma-separated string is accepted as well, and missing or malformed values
/// yield the default (no mode selected).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AncButtonModes {
    pub off: bool,
    pub anc: bool,
    pub ambient: bool,
}

impl AncButtonModes {
    fn active_names(&self) -> Vec<&'static str> {
        let mut names = Vec::with_capacity(3);
        if self.off {
            names.push("off");
        }
        if self.anc {
            names.push("anc");
        }
        if self.ambient {
            names.push("ambient");
        }
        names
    }

    fn enable_by_name(&mut self, name: &str) {
        match name {
            "off" => self.off = true,
            "anc" => self.anc = true,
            "ambient" => self.ambient = true,
            _ => {}
        }
    }

    /// Comma-separated argument for `headsetcontrol --anc-button-modes`, or
    /// `None` when no mode is enabled.
    pub fn to_arg(self) -> Option<String> {
        let names = self.active_names();
        (!names.is_empty()).then(|| names.join(","))
    }

    /// Number of enabled modes.
    pub const fn count(self) -> u8 {
        self.off as u8 + self.anc as u8 + self.ambient as u8
    }
}

impl serde::Serialize for AncButtonModes {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.collect_seq(self.active_names())
    }
}

impl<'de> serde::Deserialize<'de> for AncButtonModes {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Option::<serde_json::Value>::deserialize(deserializer)?;
        let mut modes = Self::default();

        match value {
            Some(serde_json::Value::Array(items)) => {
                for item in items {
                    if let serde_json::Value::String(name) = item {
                        modes.enable_by_name(&name);
                    }
                }
            }
            Some(serde_json::Value::String(text)) => {
                for name in text.split(',') {
                    modes.enable_by_name(name.trim());
                }
            }
            _ => {}
        }

        Ok(modes)
    }
}

/// Everything the application needs to know about the connected headset.
#[derive(Debug, Clone, PartialEq)]
pub struct HeadsetStatus {
    pub device_name: String,
    /// USB vendor/product ID reported by HeadsetControl, when present.
    pub device_id: Option<DeviceId>,
    pub battery_level: i32,
    pub battery_state: BatteryState,
    /// Estimated minutes until the battery is empty, when reported.
    pub time_to_empty_min: Option<u32>,
    /// Estimated minutes until the battery is full, when reported.
    pub time_to_full_min: Option<u32>,
    /// Battery voltage in millivolts, when reported.
    pub battery_voltage_mv: Option<u32>,
    pub has_sidetone: bool,
    /// Sidetone level read back from the device, when the device can report it.
    ///
    /// Many headsets (including several Corsair models) can only *write* the
    /// sidetone level, so HeadsetControl omits this. `None` means "unknown, use
    /// the last level this app set".
    pub sidetone_level: Option<u8>,
    /// Raw `capabilities_str` values reported by HeadsetControl.
    pub capabilities: Vec<String>,
    /// Whether the microphone is currently muted, when reported.
    pub mic_muted: Option<bool>,
    /// Whether the boom microphone is attached, when reported.
    pub mic_attached: Option<bool>,
    /// Chat-mix balance (0-128), when reported.
    pub chatmix: Option<u8>,
    /// Headset volume level (0-128), when reported.
    pub volume: Option<u8>,
    /// Equalizer preset names in device order (the `-p` index order).
    pub equalizer_presets: Vec<String>,
    /// Number of built-in equalizer presets, when reported separately from names.
    pub equalizer_presets_count: Option<u8>,
    /// Equalizer metadata reported by HeadsetControl (bands, step, range).
    pub equalizer_info: Option<EqualizerInfo>,
    /// Preset curves in the same order as `equalizer_presets`.
    pub equalizer_preset_curves: Vec<Vec<f64>>,
}

impl HeadsetStatus {
    /// Whether HeadsetControl reported the exact capability string.
    ///
    /// Examples: `"lights"`, `"microphone mute status"`, `"chatmix"`,
    /// `"headset volume"`, `"anc"`, `"equalizer preset"`, `"sidetone"`.
    pub fn has_capability(&self, capability: &str) -> bool {
        self.capabilities
            .iter()
            .any(|reported| reported == capability)
    }
}

/// Short description of one device reported by `headsetcontrol -o json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSummary {
    pub device_id: Option<DeviceId>,
    pub product: String,
    pub vendor: String,
    pub status: String,
    pub battery_level: Option<i32>,
    pub battery_state: Option<BatteryState>,
}

/// Device access used by the application.
pub trait Headset {
    fn status(&self) -> Result<HeadsetStatus, HeadsetError>;
    /// Summary of every device reported by HeadsetControl.
    fn devices(&self) -> Result<Vec<DeviceSummary>, HeadsetError>;
    fn set_sidetone(&self, level: u8) -> Result<(), HeadsetError>;
    fn set_lights(&self, on: bool) -> Result<(), HeadsetError>;
    fn set_volume(&self, level: u8) -> Result<(), HeadsetError>;
    fn set_anc(&self, mode: AncMode) -> Result<(), HeadsetError>;
    fn set_equalizer_preset(&self, preset: u8) -> Result<(), HeadsetError>;
    fn set_mic_volume(&self, level: u8) -> Result<(), HeadsetError>;
    fn set_noise_filter(&self, filter: NoiseFilter) -> Result<(), HeadsetError>;
    fn set_rotate_to_mute(&self, on: bool) -> Result<(), HeadsetError>;
    fn set_mic_mute_led_brightness(&self, brightness: u8) -> Result<(), HeadsetError>;
    fn set_light_color(&self, color: Rgb) -> Result<(), HeadsetError>;
    fn set_notification_sound(&self, on: bool) -> Result<(), HeadsetError>;
    fn set_voice_prompts(&self, on: bool) -> Result<(), HeadsetError>;
    fn set_inactive_time(&self, minutes: u8) -> Result<(), HeadsetError>;
    fn set_bt_when_powered_on(&self, on: bool) -> Result<(), HeadsetError>;
    fn set_bt_call_volume(&self, level: u8) -> Result<(), HeadsetError>;
    fn set_anc_startup_mode(&self, mode: AncStartupMode) -> Result<(), HeadsetError>;
    /// When no mode is enabled, the empty argument is still passed to
    /// HeadsetControl (`--anc-button-modes ""`) so it rejects the command;
    /// the application blocks empty selections before calling.
    fn set_anc_button_modes(&self, modes: AncButtonModes) -> Result<(), HeadsetError>;
    fn set_equalizer(&self, bands: &[f64]) -> Result<(), HeadsetError>;
    fn set_parametric_equalizer(&self, bands: &[ParametricBand]) -> Result<(), HeadsetError>;
    fn set_volume_limiter(&self, on: bool) -> Result<(), HeadsetError>;
}

/// Backend that shells out to the `headsetcontrol` binary.
#[derive(Debug, Clone, Copy)]
pub struct HeadsetControl {
    mode: Mode,
    device: Option<DeviceId>,
}

impl HeadsetControl {
    pub fn new(mode: Mode) -> Self {
        Self::with_device(mode, None)
    }

    pub fn with_device(mode: Mode, device: Option<DeviceId>) -> Self {
        Self { mode, device }
    }

    /// Select the backend and initial status for a command.
    ///
    /// An explicit device (from `--device` or `config.toml`) is used as is.
    /// In test mode without one, the first device from a status query is used
    /// so all later calls pass `-d` for the mock device.
    pub fn resolve(
        mode: Mode,
        explicit: Option<DeviceId>,
    ) -> Result<(Self, Option<HeadsetStatus>), HeadsetError> {
        if explicit.is_none() && !mode.is_test() {
            return Ok((Self::new(mode), None));
        }

        let mut probed = None;
        let device = choose_device(mode, explicit, || {
            let status = Self::with_device(mode, None).status()?;
            probed = Some(status.clone());
            Ok(status)
        })?;

        Ok((Self::with_device(mode, device), probed))
    }

    /// The command used for every HeadsetControl call.
    ///
    /// In test mode `--test-device` is prepended so HeadsetControl talks to its
    /// simulated device instead of real hardware. A selected device is passed
    /// as `-d <vid:pid>` before any command flags.
    pub fn command(&self) -> Command {
        let mut command = Command::new("headsetcontrol");

        if self.mode.is_test() {
            command.arg(TEST_DEVICE_FLAG);
        }

        if let Some(device) = self.device {
            command.arg("-d").arg(device.to_string());
        }

        command
    }

    /// A device write command with quiet stdout/stderr; `args` are appended
    /// after the test/device selection flags.
    fn write_command(&self, args: &[&str]) -> Command {
        let mut command = self.command();
        command
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    fn lights_command(&self, on: bool) -> Command {
        self.write_command(&["-l", if on { "1" } else { "0" }])
    }

    fn volume_command(&self, level: u8) -> Command {
        self.write_command(&["--volume", &level.to_string()])
    }

    fn anc_command(&self, mode: AncMode) -> Command {
        self.write_command(&["--anc", mode.as_arg()])
    }

    fn equalizer_preset_command(&self, preset: u8) -> Command {
        self.write_command(&["-p", &preset.to_string()])
    }

    fn mic_volume_command(&self, level: u8) -> Command {
        self.write_command(&["--microphone-volume", &level.to_string()])
    }

    fn noise_filter_command(&self, filter: NoiseFilter) -> Command {
        self.write_command(&["--noise-filter", filter.as_arg()])
    }

    fn rotate_to_mute_command(&self, on: bool) -> Command {
        self.write_command(&["-r", if on { "1" } else { "0" }])
    }

    fn mic_mute_led_brightness_command(&self, brightness: u8) -> Command {
        self.write_command(&["--microphone-mute-led-brightness", &brightness.to_string()])
    }

    fn light_color_command(&self, color: Rgb) -> Command {
        self.write_command(&["--light-color", &color.to_hex()])
    }

    fn notification_sound_command(&self, on: bool) -> Command {
        self.write_command(&["-n", if on { "1" } else { "0" }])
    }

    fn voice_prompts_command(&self, on: bool) -> Command {
        self.write_command(&["-v", if on { "1" } else { "0" }])
    }

    fn inactive_time_command(&self, minutes: u8) -> Command {
        self.write_command(&["-i", &minutes.to_string()])
    }

    fn bt_when_powered_on_command(&self, on: bool) -> Command {
        self.write_command(&["--bt-when-powered-on", if on { "1" } else { "0" }])
    }

    fn bt_call_volume_command(&self, level: u8) -> Command {
        self.write_command(&["--bt-call-volume", &level.to_string()])
    }

    fn anc_startup_mode_command(&self, mode: AncStartupMode) -> Command {
        self.write_command(&["--anc-startup-mode", mode.as_arg()])
    }

    fn anc_button_modes_command(&self, modes: AncButtonModes) -> Command {
        let arg = modes.to_arg().unwrap_or_default();
        self.write_command(&["--anc-button-modes", &arg])
    }

    fn equalizer_command(&self, bands: &[f64]) -> Command {
        self.write_command(&["-e", &equalizer_arg(bands)])
    }

    fn parametric_equalizer_command(&self, bands: &[ParametricBand]) -> Command {
        self.write_command(&["--parametric-equalizer", &parametric_arg(bands)])
    }

    fn volume_limiter_command(&self, on: bool) -> Command {
        self.write_command(&["--volume-limiter", if on { "1" } else { "0" }])
    }

    fn run_write_command(mut command: Command) -> Result<(), HeadsetError> {
        let status = command
            .status()
            .map_err(|err| HeadsetError::Unavailable(err.to_string()))?;

        if status.success() {
            Ok(())
        } else {
            Err(HeadsetError::CommandFailed(status.code().unwrap_or(-1)))
        }
    }
}

/// Choose the device for a command, probing status in test mode if needed.
///
/// Without an explicit selection, test mode takes the device ID from the first
/// device of the status response so writes can pass `-d` even when HeadsetControl
/// also lists real hardware. Errors from the probe are returned unchanged.
pub fn choose_device<F>(
    mode: Mode,
    explicit: Option<DeviceId>,
    probe: F,
) -> Result<Option<DeviceId>, HeadsetError>
where
    F: FnOnce() -> Result<HeadsetStatus, HeadsetError>,
{
    if let Some(device) = explicit {
        return Ok(Some(device));
    }

    if mode.is_test() {
        return Ok(probe()?.device_id);
    }

    Ok(None)
}

impl Headset for HeadsetControl {
    fn status(&self) -> Result<HeadsetStatus, HeadsetError> {
        let output = self
            .command()
            .arg("-o")
            .arg("json")
            .output()
            .map_err(|err| HeadsetError::Unavailable(err.to_string()))?;

        // headsetcontrol exits non-zero on real errors (e.g. an older build
        // without `--test-device`); don't report those as a parse failure.
        if !output.status.success() {
            return Err(HeadsetError::CommandFailed(
                output.status.code().unwrap_or(-1),
            ));
        }

        parse_status(&output.stdout)
    }

    fn devices(&self) -> Result<Vec<DeviceSummary>, HeadsetError> {
        // Device listing must include every supported headset, so it never
        // passes `-d` for the currently selected device.
        let output = Self::with_device(self.mode, None)
            .command()
            .arg("-o")
            .arg("json")
            .output()
            .map_err(|err| HeadsetError::Unavailable(err.to_string()))?;

        if !output.status.success() {
            return Err(HeadsetError::CommandFailed(
                output.status.code().unwrap_or(-1),
            ));
        }

        parse_devices(&output.stdout)
    }

    fn set_sidetone(&self, level: u8) -> Result<(), HeadsetError> {
        Self::run_write_command(self.write_command(&["-s", &level.to_string()]))
    }

    fn set_lights(&self, on: bool) -> Result<(), HeadsetError> {
        Self::run_write_command(self.lights_command(on))
    }

    fn set_volume(&self, level: u8) -> Result<(), HeadsetError> {
        Self::run_write_command(self.volume_command(level))
    }

    fn set_anc(&self, mode: AncMode) -> Result<(), HeadsetError> {
        Self::run_write_command(self.anc_command(mode))
    }

    fn set_equalizer_preset(&self, preset: u8) -> Result<(), HeadsetError> {
        Self::run_write_command(self.equalizer_preset_command(preset))
    }

    fn set_mic_volume(&self, level: u8) -> Result<(), HeadsetError> {
        Self::run_write_command(self.mic_volume_command(level))
    }

    fn set_noise_filter(&self, filter: NoiseFilter) -> Result<(), HeadsetError> {
        Self::run_write_command(self.noise_filter_command(filter))
    }

    fn set_rotate_to_mute(&self, on: bool) -> Result<(), HeadsetError> {
        Self::run_write_command(self.rotate_to_mute_command(on))
    }

    fn set_mic_mute_led_brightness(&self, brightness: u8) -> Result<(), HeadsetError> {
        Self::run_write_command(self.mic_mute_led_brightness_command(brightness))
    }

    fn set_light_color(&self, color: Rgb) -> Result<(), HeadsetError> {
        Self::run_write_command(self.light_color_command(color))
    }

    fn set_notification_sound(&self, on: bool) -> Result<(), HeadsetError> {
        Self::run_write_command(self.notification_sound_command(on))
    }

    fn set_voice_prompts(&self, on: bool) -> Result<(), HeadsetError> {
        Self::run_write_command(self.voice_prompts_command(on))
    }

    fn set_inactive_time(&self, minutes: u8) -> Result<(), HeadsetError> {
        Self::run_write_command(self.inactive_time_command(minutes))
    }

    fn set_bt_when_powered_on(&self, on: bool) -> Result<(), HeadsetError> {
        Self::run_write_command(self.bt_when_powered_on_command(on))
    }

    fn set_bt_call_volume(&self, level: u8) -> Result<(), HeadsetError> {
        Self::run_write_command(self.bt_call_volume_command(level))
    }

    fn set_anc_startup_mode(&self, mode: AncStartupMode) -> Result<(), HeadsetError> {
        Self::run_write_command(self.anc_startup_mode_command(mode))
    }

    fn set_anc_button_modes(&self, modes: AncButtonModes) -> Result<(), HeadsetError> {
        Self::run_write_command(self.anc_button_modes_command(modes))
    }

    fn set_equalizer(&self, bands: &[f64]) -> Result<(), HeadsetError> {
        Self::run_write_command(self.equalizer_command(bands))
    }

    fn set_parametric_equalizer(&self, bands: &[ParametricBand]) -> Result<(), HeadsetError> {
        Self::run_write_command(self.parametric_equalizer_command(bands))
    }

    fn set_volume_limiter(&self, on: bool) -> Result<(), HeadsetError> {
        Self::run_write_command(self.volume_limiter_command(on))
    }
}

/// Raw `headsetcontrol -o json` document (only the fields we consume).
#[derive(Debug, Deserialize)]
struct HeadsetControlOutput {
    devices: Vec<Device>,
}

#[derive(Debug, Deserialize)]
struct Device {
    product: String,
    #[serde(default)]
    id_vendor: Option<serde_json::Value>,
    #[serde(default)]
    id_product: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "deserialize_capabilities")]
    capabilities_str: Vec<String>,
    battery: Battery,
    /// Present only on devices that can report the current sidetone level.
    #[serde(default)]
    sidetone: Option<SidetoneReading>,
    #[serde(default, deserialize_with = "deserialize_optional_bool_flag")]
    mic_muted: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_optional_bool_flag")]
    mic_attached: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_optional_level")]
    chatmix: Option<u8>,
    #[serde(
        default,
        rename = "headset_volume",
        deserialize_with = "deserialize_optional_volume"
    )]
    volume: Option<u8>,
    #[serde(default)]
    equalizer_presets: Option<serde_json::Value>,
    #[serde(
        default,
        rename = "equalizer_presets_count",
        deserialize_with = "deserialize_optional_level"
    )]
    equalizer_presets_count: Option<u8>,
    #[serde(default)]
    equalizer: Option<serde_json::Value>,
}

/// Keep the valid string entries of `capabilities_str` and ignore malformed
/// values instead of rejecting the whole status document.
fn deserialize_capabilities<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;

    Ok(match value {
        Some(serde_json::Value::Array(items)) => items
            .into_iter()
            .filter_map(|item| match item {
                serde_json::Value::String(text) => Some(text),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    })
}

fn json_i64(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::Number(number) => number.as_i64().or_else(|| {
            number
                .as_f64()
                .filter(|value| value.is_finite())
                .map(|value| value as i64)
        }),
        serde_json::Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn parse_bool_flag(value: Option<&serde_json::Value>) -> Option<bool> {
    match value? {
        serde_json::Value::Bool(flag) => Some(*flag),
        serde_json::Value::String(text) => match text.trim() {
            "0" | "false" => Some(false),
            "1" | "true" => Some(true),
            _ => None,
        },
        value => match json_i64(value)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
    }
}

fn deserialize_optional_bool_flag<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(parse_bool_flag(value.as_ref()))
}

/// Parse a numeric reading and clamp it to 0-128. Missing, malformed and
/// negative values are unavailable (`None`).
fn parse_level(value: Option<&serde_json::Value>) -> Option<u8> {
    let value = json_i64(value?)?;
    (value >= 0).then(|| value.min(128) as u8)
}

fn deserialize_optional_level<'de, D>(deserializer: D) -> Result<Option<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(parse_level(value.as_ref()))
}

fn deserialize_optional_volume<'de, D>(deserializer: D) -> Result<Option<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    let level = value
        .as_ref()
        .and_then(serde_json::Value::as_object)
        .and_then(|object| parse_level(object.get("level")));
    Ok(level)
}

/// Equalizer preset names in JSON object order, which matches `-p` indices
/// because `serde_json` is built with `preserve_order`.
fn parse_equalizer_preset_names(value: Option<&serde_json::Value>) -> Vec<String> {
    match value {
        Some(serde_json::Value::Object(map)) => map.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

/// Resolve equalizer metadata for a device.
///
/// Metadata is only used when the device advertises the `equalizer`
/// capability. Missing or invalid metadata falls back to conservative defaults
/// (bands from the first non-empty preset curve, otherwise 10).
fn resolve_equalizer_info(
    metadata: Option<&serde_json::Value>,
    capabilities: &[String],
    preset_curves: &[Vec<f64>],
) -> Option<EqualizerInfo> {
    if !capabilities
        .iter()
        .any(|capability| capability == "equalizer")
    {
        return None;
    }

    if let Some(info) = parse_equalizer_info(metadata) {
        return Some(info);
    }

    let bands = preset_curves
        .iter()
        .find(|curve| !curve.is_empty())
        .map(|curve| curve.len().min(usize::from(u8::MAX)) as u8)
        .unwrap_or(10);
    Some(EqualizerInfo::fallback(bands))
}

#[derive(Debug, Deserialize)]
struct Battery {
    status: String,
    level: i32,
    /// HeadsetControl reports these as `time_to_empty_min`/`time_to_full_min`;
    /// the shorter names are accepted as aliases for older or custom outputs.
    #[serde(
        default,
        alias = "time_to_empty",
        deserialize_with = "deserialize_optional_minutes"
    )]
    time_to_empty_min: Option<i64>,
    #[serde(
        default,
        alias = "time_to_full",
        deserialize_with = "deserialize_optional_minutes"
    )]
    time_to_full_min: Option<i64>,
    /// Battery voltage in millivolts, when reported. Missing or malformed
    /// values are unavailable instead of rejecting the status document.
    #[serde(default, deserialize_with = "deserialize_optional_voltage")]
    voltage_mv: Option<u32>,
}

/// Accept missing, null or malformed optional minute values without rejecting
/// the whole status document. Negative values are treated as unavailable.
fn deserialize_optional_minutes<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;

    Ok(match value {
        Some(serde_json::Value::Number(number)) => number.as_i64().or_else(|| {
            number
                .as_f64()
                .filter(|value| value.is_finite())
                .map(|v| v as i64)
        }),
        Some(serde_json::Value::String(text)) => text.trim().parse::<i64>().ok(),
        _ => None,
    })
}

fn non_negative_minutes(value: Option<i64>) -> Option<u32> {
    value.and_then(|minutes| u32::try_from(minutes).ok())
}

/// Parse a battery voltage reading in millivolts.
///
/// Accepts numbers and numeric strings. Missing, malformed, zero and negative
/// values are unavailable (`None`).
fn parse_voltage(value: Option<&serde_json::Value>) -> Option<u32> {
    let voltage = json_i64(value?)?;
    u32::try_from(voltage).ok().filter(|voltage| *voltage > 0)
}

fn deserialize_optional_voltage<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(parse_voltage(value.as_ref()))
}

/// Parse a JSON `id_vendor`/`id_product` value as a 16-bit USB ID.
///
/// HeadsetControl emits strings such as `"0xf00b"`; plain hex strings and
/// numbers are accepted too. Missing or malformed values yield `None` so a
/// single unusual field does not invalidate the whole status document.
fn parse_usb_id(value: Option<&serde_json::Value>) -> Option<u16> {
    match value? {
        serde_json::Value::Number(number) => {
            number.as_u64().and_then(|value| u16::try_from(value).ok())
        }
        serde_json::Value::String(text) => parse_hex_component(text.trim()),
        _ => None,
    }
}

/// Build a [`DeviceId`] from parsed USB vendor and product values.
fn device_id_from_parts(
    id_vendor: Option<&serde_json::Value>,
    id_product: Option<&serde_json::Value>,
) -> Option<DeviceId> {
    let vendor = parse_usb_id(id_vendor)?;
    let product = parse_usb_id(id_product)?;
    Some(DeviceId::new(vendor, product))
}

#[derive(Debug, Deserialize)]
struct SidetoneReading {
    #[serde(default)]
    level: Option<i64>,
}

/// Parse `headsetcontrol -o json` output into a [`HeadsetStatus`].
pub fn parse_status(json: &[u8]) -> Result<HeadsetStatus, HeadsetError> {
    let output: HeadsetControlOutput =
        serde_json::from_slice(json).map_err(|err| HeadsetError::Parse(err.to_string()))?;

    let device = output.devices.first().ok_or(HeadsetError::NoDevice)?;

    let device_id = device_id_from_parts(device.id_vendor.as_ref(), device.id_product.as_ref());

    let capabilities = device.capabilities_str.clone();
    let equalizer_preset_curves = parse_equalizer_preset_curves(device.equalizer_presets.as_ref());
    let equalizer_info = resolve_equalizer_info(
        device.equalizer.as_ref(),
        &capabilities,
        &equalizer_preset_curves,
    );

    let mut status = HeadsetStatus {
        device_name: device.product.clone(),
        device_id,
        battery_level: device.battery.level,
        battery_state: BatteryState::from_headsetcontrol(
            &device.battery.status,
            device.battery.level,
        ),
        time_to_empty_min: non_negative_minutes(device.battery.time_to_empty_min),
        time_to_full_min: non_negative_minutes(device.battery.time_to_full_min),
        battery_voltage_mv: device.battery.voltage_mv,
        has_sidetone: false,
        sidetone_level: device
            .sidetone
            .as_ref()
            .and_then(|sidetone| sidetone.level)
            .and_then(|level| {
                // Negative values are sentinels for "unavailable"; clamp real
                // readings to the protocol range instead of failing the whole
                // status document.
                (level >= 0).then(|| level.min(i64::from(SIDETONE_MAX)) as u8)
            }),
        capabilities,
        mic_muted: device.mic_muted,
        mic_attached: device.mic_attached,
        chatmix: device.chatmix,
        volume: device.volume,
        equalizer_presets: parse_equalizer_preset_names(device.equalizer_presets.as_ref()),
        equalizer_presets_count: device.equalizer_presets_count,
        equalizer_info,
        equalizer_preset_curves,
    };
    status.has_sidetone = status.has_capability("sidetone");
    Ok(status)
}

#[derive(Debug, Deserialize)]
struct RawDeviceList {
    devices: Vec<serde_json::Value>,
}

fn value_string(value: Option<&serde_json::Value>) -> String {
    value
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn parse_summary_battery(value: Option<&serde_json::Value>) -> (Option<i32>, Option<BatteryState>) {
    let Some(object) = value.and_then(serde_json::Value::as_object) else {
        return (None, None);
    };

    let level = object
        .get("level")
        .and_then(json_i64)
        .and_then(|level| i32::try_from(level).ok());
    let status = object.get("status").and_then(serde_json::Value::as_str);
    let state = match (status, level) {
        (Some(status), Some(level)) => Some(BatteryState::from_headsetcontrol(status, level)),
        _ => None,
    };

    (level, state)
}

/// Parse `headsetcontrol -o json` output into one summary per device.
///
/// An empty device list is valid and yields an empty vector. Missing or
/// malformed optional fields (USB IDs, battery, status, product, vendor) are
/// tolerated per device so one broken entry does not hide the others.
pub fn parse_devices(json: &[u8]) -> Result<Vec<DeviceSummary>, HeadsetError> {
    let output: RawDeviceList =
        serde_json::from_slice(json).map_err(|err| HeadsetError::Parse(err.to_string()))?;

    let mut summaries = Vec::with_capacity(output.devices.len());

    for entry in output.devices {
        let Some(object) = entry.as_object() else {
            continue;
        };

        let device_id = device_id_from_parts(object.get("id_vendor"), object.get("id_product"));
        let (battery_level, battery_state) = parse_summary_battery(object.get("battery"));

        summaries.push(DeviceSummary {
            device_id,
            product: value_string(object.get("product")),
            vendor: value_string(object.get("vendor")),
            status: value_string(object.get("status")),
            battery_level,
            battery_state,
        });
    }

    Ok(summaries)
}

/// Errors from any [`Headset`] backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadsetError {
    /// HeadsetControl could not be started.
    Unavailable(String),
    /// HeadsetControl ran but reported no supported device.
    NoDevice,
    /// HeadsetControl's JSON output could not be understood.
    Parse(String),
    /// HeadsetControl exited with a non-zero status.
    CommandFailed(i32),
}

impl fmt::Display for HeadsetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HeadsetError::Unavailable(reason) => {
                write!(f, "headsetcontrol could not be started: {reason}")
            }
            HeadsetError::NoDevice => write!(f, "no supported headset found"),
            HeadsetError::Parse(reason) => {
                write!(f, "could not parse headsetcontrol output: {reason}")
            }
            HeadsetError::CommandFailed(code) => {
                write!(f, "headsetcontrol exited with status {code}")
            }
        }
    }
}

impl std::error::Error for HeadsetError {}

/// In-memory backend for unit tests.
#[cfg(test)]
pub mod mock {
    use super::*;
    use std::cell::RefCell;

    /// Records every device write and returns a canned status.
    pub struct MockHeadset {
        status: RefCell<Result<HeadsetStatus, HeadsetError>>,
        /// Optional device list returned by [`Headset::devices`].
        devices: Option<Vec<DeviceSummary>>,
        pub reconnect_calls: RefCell<Vec<(Mode, Option<DeviceId>)>>,
        pub sidetone_calls: RefCell<Vec<u8>>,
        pub lights_calls: RefCell<Vec<bool>>,
        pub volume_calls: RefCell<Vec<u8>>,
        pub anc_calls: RefCell<Vec<AncMode>>,
        pub equalizer_preset_calls: RefCell<Vec<u8>>,
        pub mic_volume_calls: RefCell<Vec<u8>>,
        pub noise_filter_calls: RefCell<Vec<NoiseFilter>>,
        pub rotate_to_mute_calls: RefCell<Vec<bool>>,
        pub mic_mute_led_calls: RefCell<Vec<u8>>,
        pub light_color_calls: RefCell<Vec<Rgb>>,
        pub notification_sound_calls: RefCell<Vec<bool>>,
        pub voice_prompts_calls: RefCell<Vec<bool>>,
        pub inactive_time_calls: RefCell<Vec<u8>>,
        pub bt_when_powered_on_calls: RefCell<Vec<bool>>,
        pub bt_call_volume_calls: RefCell<Vec<u8>>,
        pub anc_startup_mode_calls: RefCell<Vec<AncStartupMode>>,
        pub anc_button_modes_calls: RefCell<Vec<AncButtonModes>>,
        pub equalizer_calls: RefCell<Vec<Vec<f64>>>,
        pub parametric_equalizer_calls: RefCell<Vec<Vec<ParametricBand>>>,
        pub volume_limiter_calls: RefCell<Vec<bool>>,
        /// Make every write return [`HeadsetError::CommandFailed`]`(1)`.
        pub fail_set: bool,
    }

    impl MockHeadset {
        pub fn new(status: Result<HeadsetStatus, HeadsetError>) -> Self {
            Self {
                status: RefCell::new(status),
                devices: None,
                reconnect_calls: RefCell::new(Vec::new()),
                sidetone_calls: RefCell::new(Vec::new()),
                lights_calls: RefCell::new(Vec::new()),
                volume_calls: RefCell::new(Vec::new()),
                anc_calls: RefCell::new(Vec::new()),
                equalizer_preset_calls: RefCell::new(Vec::new()),
                mic_volume_calls: RefCell::new(Vec::new()),
                noise_filter_calls: RefCell::new(Vec::new()),
                rotate_to_mute_calls: RefCell::new(Vec::new()),
                mic_mute_led_calls: RefCell::new(Vec::new()),
                light_color_calls: RefCell::new(Vec::new()),
                notification_sound_calls: RefCell::new(Vec::new()),
                voice_prompts_calls: RefCell::new(Vec::new()),
                inactive_time_calls: RefCell::new(Vec::new()),
                bt_when_powered_on_calls: RefCell::new(Vec::new()),
                bt_call_volume_calls: RefCell::new(Vec::new()),
                anc_startup_mode_calls: RefCell::new(Vec::new()),
                anc_button_modes_calls: RefCell::new(Vec::new()),
                equalizer_calls: RefCell::new(Vec::new()),
                parametric_equalizer_calls: RefCell::new(Vec::new()),
                volume_limiter_calls: RefCell::new(Vec::new()),
                fail_set: false,
            }
        }

        /// Return this fixed device list from [`Headset::devices`].
        pub fn with_devices(mut self, devices: Vec<DeviceSummary>) -> Self {
            self.devices = Some(devices);
            self
        }

        /// A healthy mock device: 42%, sidetone support, named "Test Device".
        pub fn available() -> Self {
            Self::new(Ok(HeadsetStatus {
                device_name: "Test Device".to_string(),
                device_id: Some(DeviceId::new(0xf00b, 0xa00c)),
                battery_level: 42,
                battery_state: BatteryState::Medium,
                time_to_empty_min: None,
                time_to_full_min: None,
                battery_voltage_mv: None,
                has_sidetone: true,
                sidetone_level: None,
                capabilities: Vec::new(),
                mic_muted: None,
                mic_attached: None,
                chatmix: None,
                volume: None,
                equalizer_presets: Vec::new(),
                equalizer_presets_count: None,
                equalizer_info: None,
                equalizer_preset_curves: Vec::new(),
            }))
        }

        /// A mock whose device can read the current sidetone level back.
        pub fn readable_sidetone(level: u8) -> Self {
            Self::new(Ok(HeadsetStatus {
                device_name: "Test Device".to_string(),
                device_id: Some(DeviceId::new(0xf00b, 0xa00c)),
                battery_level: 42,
                battery_state: BatteryState::Medium,
                time_to_empty_min: None,
                time_to_full_min: None,
                battery_voltage_mv: None,
                has_sidetone: true,
                sidetone_level: Some(level),
                capabilities: Vec::new(),
                mic_muted: None,
                mic_attached: None,
                chatmix: None,
                volume: None,
                equalizer_presets: Vec::new(),
                equalizer_presets_count: None,
                equalizer_info: None,
                equalizer_preset_curves: Vec::new(),
            }))
        }

        /// A mock with no device attached.
        pub fn missing() -> Self {
            Self::new(Err(HeadsetError::NoDevice))
        }

        pub fn calls(&self) -> Vec<u8> {
            self.sidetone_calls.borrow().clone()
        }
    }

    impl Headset for MockHeadset {
        fn status(&self) -> Result<HeadsetStatus, HeadsetError> {
            self.status.borrow().clone()
        }

        fn devices(&self) -> Result<Vec<DeviceSummary>, HeadsetError> {
            if let Some(devices) = &self.devices {
                return Ok(devices.clone());
            }

            match self.status.borrow().as_ref() {
                Ok(status) => Ok(vec![DeviceSummary {
                    device_id: status.device_id,
                    product: status.device_name.clone(),
                    vendor: if status.device_name == "Test Device" {
                        "HeadsetControl".to_string()
                    } else {
                        String::new()
                    },
                    status: "success".to_string(),
                    battery_level: Some(status.battery_level),
                    battery_state: Some(status.battery_state),
                }]),
                Err(err) => Err(err.clone()),
            }
        }

        fn set_sidetone(&self, level: u8) -> Result<(), HeadsetError> {
            self.sidetone_calls.borrow_mut().push(level);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_lights(&self, on: bool) -> Result<(), HeadsetError> {
            self.lights_calls.borrow_mut().push(on);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_volume(&self, level: u8) -> Result<(), HeadsetError> {
            self.volume_calls.borrow_mut().push(level);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_anc(&self, mode: AncMode) -> Result<(), HeadsetError> {
            self.anc_calls.borrow_mut().push(mode);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_equalizer_preset(&self, preset: u8) -> Result<(), HeadsetError> {
            self.equalizer_preset_calls.borrow_mut().push(preset);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_mic_volume(&self, level: u8) -> Result<(), HeadsetError> {
            self.mic_volume_calls.borrow_mut().push(level);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_equalizer(&self, bands: &[f64]) -> Result<(), HeadsetError> {
            self.equalizer_calls.borrow_mut().push(bands.to_vec());

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_light_color(&self, color: Rgb) -> Result<(), HeadsetError> {
            self.light_color_calls.borrow_mut().push(color);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_parametric_equalizer(&self, bands: &[ParametricBand]) -> Result<(), HeadsetError> {
            self.parametric_equalizer_calls
                .borrow_mut()
                .push(bands.to_vec());

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_noise_filter(&self, filter: NoiseFilter) -> Result<(), HeadsetError> {
            self.noise_filter_calls.borrow_mut().push(filter);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_notification_sound(&self, on: bool) -> Result<(), HeadsetError> {
            self.notification_sound_calls.borrow_mut().push(on);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_rotate_to_mute(&self, on: bool) -> Result<(), HeadsetError> {
            self.rotate_to_mute_calls.borrow_mut().push(on);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_voice_prompts(&self, on: bool) -> Result<(), HeadsetError> {
            self.voice_prompts_calls.borrow_mut().push(on);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_mic_mute_led_brightness(&self, brightness: u8) -> Result<(), HeadsetError> {
            self.mic_mute_led_calls.borrow_mut().push(brightness);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_inactive_time(&self, minutes: u8) -> Result<(), HeadsetError> {
            self.inactive_time_calls.borrow_mut().push(minutes);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_bt_when_powered_on(&self, on: bool) -> Result<(), HeadsetError> {
            self.bt_when_powered_on_calls.borrow_mut().push(on);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_bt_call_volume(&self, level: u8) -> Result<(), HeadsetError> {
            self.bt_call_volume_calls.borrow_mut().push(level);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_anc_startup_mode(&self, mode: AncStartupMode) -> Result<(), HeadsetError> {
            self.anc_startup_mode_calls.borrow_mut().push(mode);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_anc_button_modes(&self, modes: AncButtonModes) -> Result<(), HeadsetError> {
            self.anc_button_modes_calls.borrow_mut().push(modes);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }

        fn set_volume_limiter(&self, on: bool) -> Result<(), HeadsetError> {
            self.volume_limiter_calls.borrow_mut().push(on);

            if self.fail_set {
                Err(HeadsetError::CommandFailed(1))
            } else {
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn mock_records_sidetone_writes() {
        let headset = mock::MockHeadset::available();

        headset.set_sidetone(12).unwrap();
        headset.set_sidetone(0).unwrap();

        assert_eq!(headset.calls(), vec![12, 0]);
        assert_eq!(headset.status().unwrap().battery_level, 42);
    }

    #[test]
    fn mock_can_report_missing_device() {
        let headset = mock::MockHeadset::missing();

        assert_eq!(headset.status(), Err(HeadsetError::NoDevice));
    }

    // --- DeviceId ----------------------------------------------------------

    #[test]
    fn device_id_parses_hex_with_optional_prefix() {
        for (input, vendor, product) in [
            ("f00b:a00c", 0xf00b, 0xa00c),
            ("1038:12ad", 0x1038, 0x12ad),
            ("0xf00b:0xa00c", 0xf00b, 0xa00c),
            ("0XF00B:0XA00C", 0xf00b, 0xa00c),
            ("1:2", 1, 2),
            ("0001:0002", 1, 2),
            ("ffff:ffff", 0xffff, 0xffff),
        ] {
            assert_eq!(
                input.parse::<DeviceId>().unwrap(),
                DeviceId::new(vendor, product),
                "{input}"
            );
        }
    }

    #[test]
    fn device_id_display_is_canonical_lowercase_four_digits() {
        for (vendor, product, expected) in [
            (0xf00b, 0xa00c, "f00b:a00c"),
            (1, 2, "0001:0002"),
            (0x1038, 0x12ad, "1038:12ad"),
            (0xffff, 0xffff, "ffff:ffff"),
        ] {
            assert_eq!(DeviceId::new(vendor, product).to_string(), expected);
        }
    }

    #[test]
    fn device_id_rejects_malformed_input() {
        for input in [
            "",
            "f00b",
            "f00b:",
            ":a00c",
            "f00b:a00c:1",
            "f00b:a00c:",
            "10000:1",
            "f00b:10000",
            "g00b:a00c",
            "f00b:a00g",
            " f00b:a00c",
            "f00b:a00c ",
            "f00b :a00c",
            "-1:2",
            "+1:2",
            "0x:1",
            "1:0x",
            "0x12345:1",
            "f00b:a00c/extra",
        ] {
            assert!(
                input.parse::<DeviceId>().is_err(),
                "{input:?} should be rejected"
            );
        }
    }

    #[test]
    fn device_id_parse_error_mentions_the_input() {
        let error = "nope".parse::<DeviceId>().unwrap_err();
        assert!(error.to_string().contains("invalid device 'nope'"));
        assert!(error.to_string().contains("VID:PID"));
    }

    #[test]
    fn device_id_serde_roundtrips_as_a_canonical_string() {
        let device = DeviceId::new(0x1038, 0x12ad);

        let json = serde_json::to_string(&device).unwrap();
        assert_eq!(json, "\"1038:12ad\"");
        assert_eq!(serde_json::from_str::<DeviceId>(&json).unwrap(), device);

        #[derive(Debug, Deserialize, PartialEq, Eq)]
        struct Wrapper {
            device: DeviceId,
        }

        let parsed: Wrapper = toml::from_str("device = \"0x1038:0x12AD\"").unwrap();
        assert_eq!(parsed.device, device);
        assert!(toml::from_str::<Wrapper>("device = \"bogus\"").is_err());
    }

    // --- Rgb ---------------------------------------------------------------

    #[test]
    fn rgb_parse_accepts_six_hex_digits_with_optional_hash() {
        for (input, expected) in [
            ("ffffff", Rgb::new(0xff, 0xff, 0xff)),
            ("#ffffff", Rgb::new(0xff, 0xff, 0xff)),
            ("000000", Rgb::new(0, 0, 0)),
            ("#000000", Rgb::new(0, 0, 0)),
            ("1a2B3c", Rgb::new(0x1a, 0x2b, 0x3c)),
            ("#A1b2C3", Rgb::new(0xa1, 0xb2, 0xc3)),
            ("FF00aa", Rgb::new(0xff, 0x00, 0xaa)),
        ] {
            assert_eq!(Rgb::parse(input), Some(expected), "{input}");
        }
    }

    #[test]
    fn rgb_parse_rejects_malformed_input() {
        for input in [
            "", "#", "fff", "fffff", "fffffff", "##ffffff", "#fffffff", "12 345", " ffffff",
            "ffffff ", "#ffffff ", "gggggg", "#gggggg", "0xffffff", "ffffff#", "#fffff", "ff-fff",
            "ff_ffff",
        ] {
            assert_eq!(Rgb::parse(input), None, "{input:?}");
        }
    }

    #[test]
    fn rgb_display_and_to_hex_are_lowercase_without_hash() {
        for (rgb, expected) in [
            (Rgb::new(0xff, 0x00, 0xab), "ff00ab"),
            (Rgb::new(0, 0, 0), "000000"),
            (Rgb::new(0x0a, 0xb0, 0xc0), "0ab0c0"),
        ] {
            assert_eq!(rgb.to_string(), expected);
            assert_eq!(rgb.to_hex(), expected);
        }
    }

    #[test]
    fn rgb_serde_roundtrips_as_lowercase_hex_and_rejects_invalid_values() {
        let color = Rgb::new(0x1a, 0x2b, 0x3c);

        let json = serde_json::to_string(&color).unwrap();
        assert_eq!(json, "\"1a2b3c\"");
        assert_eq!(serde_json::from_str::<Rgb>(&json).unwrap(), color);

        #[derive(Debug, Deserialize, PartialEq, Eq)]
        struct Wrapper {
            color: Rgb,
        }

        let parsed: Wrapper = toml::from_str("color = \"#1A2B3C\"").unwrap();
        assert_eq!(parsed.color, color);

        for input in [
            "\"\"",
            "\"fff\"",
            "\"gggggg\"",
            "\"##ffffff\"",
            "\" ffffff\"",
            "123",
        ] {
            assert!(
                serde_json::from_str::<Rgb>(input).is_err(),
                "{input} should be rejected"
            );
        }
        assert!(toml::from_str::<Wrapper>("color = \"bogus\"").is_err());
    }

    // --- BatteryState::from_headsetcontrol ---------------------------------

    #[test]
    fn battery_level_boundaries_map_to_expected_states() {
        let cases = [
            (100, BatteryState::Good),
            (51, BatteryState::Good),
            (50, BatteryState::Medium),
            (49, BatteryState::Medium),
            (16, BatteryState::Medium),
            (15, BatteryState::Medium),
            (14, BatteryState::Low),
            (1, BatteryState::Low),
            (0, BatteryState::Low),
            (-1, BatteryState::Low),
            (i32::MIN, BatteryState::Low),
            (i32::MAX, BatteryState::Good),
        ];

        for (level, expected) in cases {
            assert_eq!(
                BatteryState::from_headsetcontrol("BATTERY_AVAILABLE", level),
                expected,
                "level {level} should map to {expected:?}"
            );
        }
    }

    #[test]
    fn battery_state_labels_are_stable() {
        for (state, expected) in [
            (BatteryState::Charging, "Charging"),
            (BatteryState::Good, "Good"),
            (BatteryState::Medium, "Medium"),
            (BatteryState::Low, "Low"),
            (BatteryState::Unavailable, "Unavailable"),
        ] {
            assert_eq!(state.label(), expected, "{state:?}");
        }
    }

    #[test]
    fn battery_available_status_is_derived_from_level() {
        assert_eq!(
            BatteryState::from_headsetcontrol("BATTERY_AVAILABLE", 80),
            BatteryState::Good
        );
        assert_eq!(
            BatteryState::from_headsetcontrol("BATTERY_AVAILABLE", 30),
            BatteryState::Medium
        );
        assert_eq!(
            BatteryState::from_headsetcontrol("BATTERY_AVAILABLE", 5),
            BatteryState::Low
        );
    }

    #[test]
    fn battery_charging_wins_over_any_level() {
        for level in [-1, 0, 14, 15, 50, 100] {
            assert_eq!(
                BatteryState::from_headsetcontrol("BATTERY_CHARGING", level),
                BatteryState::Charging,
                "charging must win at level {level}"
            );
        }
    }

    #[test]
    fn battery_unavailable_wins_over_any_level() {
        for level in [-1, 0, 15, 50, 100] {
            assert_eq!(
                BatteryState::from_headsetcontrol("BATTERY_UNAVAILABLE", level),
                BatteryState::Unavailable,
                "unavailable must win at level {level}"
            );
        }
    }

    #[test]
    fn empty_and_unknown_statuses_fall_back_to_level() {
        for status in ["", "BATTERY_UNKNOWN", "battery_available", "garbage"] {
            assert_eq!(
                BatteryState::from_headsetcontrol(status, 100),
                BatteryState::Good,
                "status {status:?}"
            );
            assert_eq!(
                BatteryState::from_headsetcontrol(status, 50),
                BatteryState::Medium,
                "status {status:?}"
            );
            assert_eq!(
                BatteryState::from_headsetcontrol(status, 14),
                BatteryState::Low,
                "status {status:?}"
            );
        }
    }

    // --- parse_status ------------------------------------------------------

    /// A realistic `headsetcontrol -o json` document.
    const REALISTIC_JSON: &str = r#"
    {
      "devices": [
        {
          "status": "success",
          "device": "SteelSeries Arctis Nova Pro Wireless",
          "vendor": "SteelSeries",
          "product": "Arctis Nova Pro Wireless",
          "id_vendor": "0x1038",
          "id_product": "0x12e0",
          "capabilities": ["CAP_SIDETONE", "CAP_BATTERY_STATUS", "CAP_NOTIFICATIONS"],
          "capabilities_str": ["battery", "sidetone", "notifications"],
          "battery": {
            "status": "BATTERY_AVAILABLE",
            "level": 82
          }
        }
      ]
    }
    "#;

    #[test]
    fn parse_status_reads_a_realistic_document() {
        let status = parse_status(REALISTIC_JSON.as_bytes()).unwrap();

        assert_eq!(status.device_name, "Arctis Nova Pro Wireless");
        assert_eq!(status.device_id, Some(DeviceId::new(0x1038, 0x12e0)));
        assert_eq!(status.battery_level, 82);
        assert_eq!(status.battery_state, BatteryState::Good);
        assert_eq!(status.time_to_empty_min, None);
        assert_eq!(status.time_to_full_min, None);
        assert!(status.has_sidetone);
        assert_eq!(status.sidetone_level, None);
        assert_eq!(
            status.capabilities,
            vec!["battery", "sidetone", "notifications"]
        );
        assert_eq!(status.mic_muted, None);
        assert_eq!(status.mic_attached, None);
        assert_eq!(status.chatmix, None);
        assert_eq!(status.volume, None);
        assert!(status.equalizer_presets.is_empty());
        assert_eq!(status.equalizer_presets_count, None);
    }

    /// Output of `headsetcontrol --test-device -o json` (4.3.0).
    const TEST_DEVICE_FIXTURE: &str = r#"
    {
      "devices": [
        {
          "status": "success",
          "device": "HeadsetControl Test device",
          "vendor": "HeadsetControl",
          "product": "Test Device",
          "id_vendor": "0xf00b",
          "id_product": "0xa00c",
          "capabilities_str": [
            "sidetone",
            "battery",
            "notification sound",
            "lights",
            "inactive time",
            "chatmix",
            "voice prompts",
            "rotate to mute",
            "equalizer preset",
            "equalizer",
            "parametric equalizer",
            "microphone mute led brightness",
            "microphone volume",
            "volume limiter",
            "bluetooth when powered on",
            "bluetooth call volume",
            "microphone noise filter",
            "sidetone status",
            "anc",
            "anc startup mode",
            "anc button modes",
            "microphone attachment status",
            "microphone mute status",
            "headset volume",
            "light color"
          ],
          "battery": {
            "status": "BATTERY_AVAILABLE",
            "level": 42,
            "voltage_mv": 3650,
            "time_to_empty_min": 302
          },
          "equalizer": {
            "bands": 10,
            "baseline": 0,
            "step": 0.5,
            "min": -12,
            "max": 12
          },
          "equalizer_presets_count": 4,
          "equalizer_presets": {
            "flat": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            "bass boost": [6.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            "treble boost": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 6.0, 6.0],
            "v-shape": [4.0, 2.0, 0.0, -2.0, -2.0, -2.0, 0.0, 2.0, 4.0, 4.0]
          },
          "chatmix": 64,
          "sidetone": {"level": 85, "device_level": 2, "name": "Medium"},
          "headset_volume": {"level": 77, "device_level": 15},
          "mic_attached": 1,
          "mic_muted": 0
        }
      ]
    }
    "#;

    /// Output of `headsetcontrol --test-device -o json` for the Corsair mock
    /// (partial status, write-only capabilities, battery unavailable).
    const CORSAIR_FIXTURE: &str = r#"
    {
      "devices": [
        {
          "status": "partial",
          "device": "Corsair Headset Device",
          "vendor": "Corsair",
          "product": "CORSAIR HS70 Pro Wireless Gaming Headset",
          "id_vendor": "0x1b1c",
          "id_product": "0x0a4f",
          "capabilities_str": [
            "sidetone",
            "battery",
            "notification sound",
            "lights",
            "microphone mute status"
          ],
          "readable_capabilities_str": [],
          "battery": {"status": "BATTERY_UNAVAILABLE", "level": -1},
          "errors": {
            "battery": "Device is offline or not responding",
            "microphone mute status": "Device is offline or not responding"
          }
        }
      ]
    }
    "#;

    const MINIMAL_DEVICE_FIXTURE: &str = r#"
    {
      "devices": [
        {
          "product": "Minimal Headset",
          "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
        }
      ]
    }
    "#;

    /// Multi-device output with one entry whose optional ID and battery fields
    /// are broken.
    const MULTI_DEVICE_FIXTURE: &str = r#"
    {
      "devices": [
        {
          "status": "success",
          "vendor": "HeadsetControl",
          "product": "Test Device",
          "id_vendor": "0xf00b",
          "id_product": "0xa00c",
          "battery": {
            "status": "BATTERY_AVAILABLE",
            "level": 42,
            "voltage_mv": 3650
          }
        },
        {
          "status": "partial",
          "vendor": "Corsair",
          "product": "CORSAIR HS70 Pro Wireless Gaming Headset",
          "id_vendor": "0x1b1c",
          "id_product": "0x0a4f",
          "battery": {
            "status": "BATTERY_UNAVAILABLE",
            "level": -1
          }
        },
        {
          "status": "partial",
          "vendor": "Generic",
          "product": "Broken Optional Fields",
          "id_vendor": "not-hex",
          "id_product": "0xa00c",
          "battery": {
            "level": "unknown"
          }
        }
      ]
    }
    "#;

    #[test]
    fn parse_status_reads_battery_voltage_from_test_device_fixture() {
        let status = parse_status(TEST_DEVICE_FIXTURE.as_bytes()).unwrap();

        assert_eq!(status.battery_voltage_mv, Some(3650));
    }

    #[test]
    fn parse_status_battery_voltage_is_optional_and_tolerant() {
        for (field, expected) in [
            (r#""voltage_mv": 3650"#, Some(3650)),
            (r#""voltage_mv": "3650""#, Some(3650)),
            (r#""voltage_mv": 0"#, None),
            (r#""voltage_mv": -1"#, None),
            (r#""voltage_mv": -3650"#, None),
            (r#""voltage_mv": "bad""#, None),
            (r#""voltage_mv": {"unexpected": true}"#, None),
            (r#""voltage_mv": null"#, None),
            ("", None),
        ] {
            let extra = if field.is_empty() {
                String::new()
            } else {
                format!(", {field}")
            };
            let json = format!(
                r#"{{
                  "devices": [
                    {{
                      "product": "Voltage Headset",
                      "battery": {{
                        "status": "BATTERY_AVAILABLE",
                        "level": 50{extra}
                      }}
                    }}
                  ]
                }}"#
            );

            let status = parse_status(json.as_bytes()).unwrap();
            assert_eq!(status.battery_voltage_mv, expected, "{field:?}");
            assert_eq!(status.battery_level, 50, "{field:?}");
        }
    }

    #[test]
    fn parse_status_reads_a_realistic_document_without_voltage() {
        let status = parse_status(REALISTIC_JSON.as_bytes()).unwrap();
        assert_eq!(status.battery_voltage_mv, None);
    }

    #[test]
    fn parse_devices_reads_multiple_entries_and_tolerates_broken_fields() {
        let devices = parse_devices(MULTI_DEVICE_FIXTURE.as_bytes()).unwrap();

        assert_eq!(devices.len(), 3);

        assert_eq!(
            devices[0],
            DeviceSummary {
                device_id: Some(DeviceId::new(0xf00b, 0xa00c)),
                product: "Test Device".to_string(),
                vendor: "HeadsetControl".to_string(),
                status: "success".to_string(),
                battery_level: Some(42),
                battery_state: Some(BatteryState::Medium),
            }
        );
        assert_eq!(
            devices[1],
            DeviceSummary {
                device_id: Some(DeviceId::new(0x1b1c, 0x0a4f)),
                product: "CORSAIR HS70 Pro Wireless Gaming Headset".to_string(),
                vendor: "Corsair".to_string(),
                status: "partial".to_string(),
                battery_level: Some(-1),
                battery_state: Some(BatteryState::Unavailable),
            }
        );
        assert_eq!(
            devices[2],
            DeviceSummary {
                device_id: None,
                product: "Broken Optional Fields".to_string(),
                vendor: "Generic".to_string(),
                status: "partial".to_string(),
                battery_level: None,
                battery_state: None,
            }
        );
    }

    #[test]
    fn parse_devices_tolerates_missing_fields_per_device() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Bare",
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            },
            {
              "product": "No Battery",
              "id_vendor": "0x1038",
              "id_product": "0x12ad",
              "battery": null
            },
            {}
          ]
        }
        "#;

        let devices = parse_devices(json.as_bytes()).unwrap();

        assert_eq!(
            devices[0],
            DeviceSummary {
                device_id: None,
                product: "Bare".to_string(),
                vendor: String::new(),
                status: String::new(),
                battery_level: Some(50),
                battery_state: Some(BatteryState::Medium),
            }
        );
        assert_eq!(
            devices[1],
            DeviceSummary {
                device_id: Some(DeviceId::new(0x1038, 0x12ad)),
                product: "No Battery".to_string(),
                vendor: String::new(),
                status: String::new(),
                battery_level: None,
                battery_state: None,
            }
        );
        assert_eq!(
            devices[2],
            DeviceSummary {
                device_id: None,
                product: String::new(),
                vendor: String::new(),
                status: String::new(),
                battery_level: None,
                battery_state: None,
            }
        );
    }

    #[test]
    fn parse_devices_accepts_an_empty_device_list() {
        assert_eq!(parse_devices(br#"{"devices": []}"#), Ok(Vec::new()));
    }

    #[test]
    fn parse_devices_rejects_invalid_documents() {
        for json in [
            &b"not json"[..],
            &b"{}"[..],
            &b"[]"[..],
            &b"null"[..],
            &b"{\"devices\": 42}"[..],
            &b""[..],
            &b"{\"devices\": [}{\xFE"[..],
        ] {
            assert!(
                matches!(parse_devices(json), Err(HeadsetError::Parse(_))),
                "input {json:?} should fail to parse"
            );
        }
    }

    #[test]
    fn parse_status_still_rejects_broken_required_fields_in_later_devices() {
        // parse_status keeps its strict document parsing for status reads;
        // only parse_devices tolerates broken optional fields per device.
        assert!(matches!(
            parse_status(MULTI_DEVICE_FIXTURE.as_bytes()),
            Err(HeadsetError::Parse(_))
        ));
    }

    #[test]
    fn parse_status_reads_device_id_from_test_device_fixture() {
        let status = parse_status(TEST_DEVICE_FIXTURE.as_bytes()).unwrap();

        assert_eq!(status.device_name, "Test Device");
        assert_eq!(status.device_id, Some(DeviceId::new(0xf00b, 0xa00c)));
    }

    #[test]
    fn parse_status_reads_all_test_device_readings_and_capabilities() {
        let status = parse_status(TEST_DEVICE_FIXTURE.as_bytes()).unwrap();

        assert_eq!(status.battery_level, 42);
        assert_eq!(status.battery_state, BatteryState::Medium);
        assert_eq!(status.time_to_empty_min, Some(302));
        assert_eq!(status.time_to_full_min, None);
        assert_eq!(status.battery_voltage_mv, Some(3650));
        assert!(status.has_sidetone);
        assert_eq!(status.sidetone_level, Some(85));
        assert_eq!(status.mic_muted, Some(false));
        assert_eq!(status.mic_attached, Some(true));
        assert_eq!(status.chatmix, Some(64));
        assert_eq!(status.volume, Some(77));
        assert_eq!(
            status.equalizer_presets,
            vec!["flat", "bass boost", "treble boost", "v-shape"]
        );
        assert_eq!(status.equalizer_presets_count, Some(4));
        assert_eq!(status.capabilities.len(), 25);
        assert_eq!(status.capabilities[0], "sidetone");
        assert_eq!(status.capabilities[24], "light color");

        for capability in [
            "sidetone",
            "lights",
            "microphone mute status",
            "microphone attachment status",
            "chatmix",
            "headset volume",
            "anc",
            "equalizer preset",
        ] {
            assert!(status.has_capability(capability), "missing {capability:?}");
        }
        assert!(!status.has_capability("Sidetone"));
        assert!(!status.has_capability("equalizer presets"));
        assert!(!status.has_capability("battery status"));
    }

    #[test]
    fn parse_status_reads_corsair_fixture() {
        let status = parse_status(CORSAIR_FIXTURE.as_bytes()).unwrap();

        assert_eq!(
            status.device_name,
            "CORSAIR HS70 Pro Wireless Gaming Headset"
        );
        assert_eq!(status.device_id, Some(DeviceId::new(0x1b1c, 0x0a4f)));
        assert_eq!(status.battery_level, -1);
        assert_eq!(status.battery_state, BatteryState::Unavailable);
        assert_eq!(
            status.capabilities,
            vec![
                "sidetone",
                "battery",
                "notification sound",
                "lights",
                "microphone mute status",
            ]
        );
        assert!(status.has_sidetone);
        for capability in [
            "sidetone",
            "battery",
            "notification sound",
            "lights",
            "microphone mute status",
        ] {
            assert!(status.has_capability(capability), "missing {capability:?}");
        }
        assert!(!status.has_capability("chatmix"));
        assert!(!status.has_capability("anc"));
        assert_eq!(status.sidetone_level, None);
        assert_eq!(status.mic_muted, None);
        assert_eq!(status.mic_attached, None);
        assert_eq!(status.chatmix, None);
        assert_eq!(status.volume, None);
        assert!(status.equalizer_presets.is_empty());
        assert_eq!(status.equalizer_presets_count, None);
    }

    #[test]
    fn parse_status_reads_minimal_device_fixture() {
        let status = parse_status(MINIMAL_DEVICE_FIXTURE.as_bytes()).unwrap();

        assert_eq!(status.device_name, "Minimal Headset");
        assert_eq!(status.device_id, None);
        assert_eq!(status.battery_level, 50);
        assert_eq!(status.battery_state, BatteryState::Medium);
        assert_eq!(status.time_to_empty_min, None);
        assert_eq!(status.time_to_full_min, None);
        assert!(!status.has_sidetone);
        assert_eq!(status.sidetone_level, None);
        assert!(status.capabilities.is_empty());
        assert_eq!(status.mic_muted, None);
        assert_eq!(status.mic_attached, None);
        assert_eq!(status.chatmix, None);
        assert_eq!(status.volume, None);
        assert!(status.equalizer_presets.is_empty());
        assert_eq!(status.equalizer_presets_count, None);
        assert!(!status.has_capability("lights"));
    }

    #[test]
    fn parse_status_tolerates_negative_and_malformed_optional_readings() {
        for (fields, expected_flag, expected_attached, expected_chatmix, expected_volume) in [
            (
                r#""mic_muted": -1, "mic_attached": -2, "chatmix": -1, "headset_volume": {"level": -1}"#,
                None,
                None,
                None,
                None,
            ),
            (
                r#""mic_muted": 1, "mic_attached": 0, "chatmix": 0, "headset_volume": {"level": 0}"#,
                Some(true),
                Some(false),
                Some(0),
                Some(0),
            ),
            (
                r#""mic_muted": "bad", "mic_attached": {"unexpected": true}, "chatmix": "unknown", "headset_volume": "bad""#,
                None,
                None,
                None,
                None,
            ),
            (
                r#""mic_muted": null, "mic_attached": null, "chatmix": null, "headset_volume": null, "equalizer_presets": ["not", "an", "object"]"#,
                None,
                None,
                None,
                None,
            ),
            (
                r#""mic_muted": "1", "mic_attached": true, "chatmix": "64", "headset_volume": {"level": "77"}"#,
                Some(true),
                Some(true),
                Some(64),
                Some(77),
            ),
            (
                r#""mic_muted": 2, "mic_attached": false, "chatmix": 129, "headset_volume": {"level": 255}"#,
                None,
                Some(false),
                Some(128),
                Some(128),
            ),
        ] {
            let json = format!(
                r#"{{
                  "devices": [
                    {{
                      "product": "Optional Fields",
                      {fields},
                      "battery": {{"status": "BATTERY_AVAILABLE", "level": 50}}
                    }}
                  ]
                }}"#
            );

            let status = parse_status(json.as_bytes()).unwrap();

            assert_eq!(status.mic_muted, expected_flag, "{fields}");
            assert_eq!(status.mic_attached, expected_attached, "{fields}");
            assert_eq!(status.chatmix, expected_chatmix, "{fields}");
            assert_eq!(status.volume, expected_volume, "{fields}");
        }
    }

    #[test]
    fn parse_status_tolerates_malformed_capabilities_and_presets() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Malformed Extras",
              "capabilities_str": ["lights", 42, null, "sidetone"],
              "equalizer_presets": [],
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert_eq!(status.capabilities, vec!["lights", "sidetone"]);
        assert!(status.has_sidetone);
        assert!(status.equalizer_presets.is_empty());

        let json = r#"
        {
          "devices": [
            {
              "product": "Bad Capabilities Type",
              "capabilities_str": "sidetone",
              "equalizer_presets": "bad",
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert!(status.capabilities.is_empty());
        assert!(!status.has_sidetone);
        assert!(status.equalizer_presets.is_empty());
    }

    #[test]
    fn parse_status_preserves_equalizer_preset_order() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Preset Order",
              "equalizer_presets": {
                "zebra": [],
                "alpha": [],
                "middle": [],
                "beta": []
              },
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert_eq!(
            status.equalizer_presets,
            vec!["zebra", "alpha", "middle", "beta"]
        );
    }

    #[test]
    fn parse_status_tolerates_missing_or_malformed_device_ids() {
        for (ids, expected) in [
            ("", None),
            (r#""id_vendor": "0xf00b","#, None),
            (r#""id_product": "0xa00c","#, None),
            (r#""id_vendor": "nope", "id_product": "0xa00c","#, None),
            (r#""id_vendor": "0x10000", "id_product": "0xa00c","#, None),
            (
                r#""id_vendor": 61451, "id_product": 40972,"#,
                Some((0xf00b, 0xa00c)),
            ),
            (
                r#""id_vendor": "f00b", "id_product": "A00C","#,
                Some((0xf00b, 0xa00c)),
            ),
        ] {
            let json = format!(
                r#"{{
                  "devices": [
                    {{
                      "product": "ID Test",
                      {ids}
                      "battery": {{"status": "BATTERY_AVAILABLE", "level": 50}}
                    }}
                  ]
                }}"#
            );

            let status = parse_status(json.as_bytes()).unwrap();
            let expected = expected.map(|(vendor, product)| DeviceId::new(vendor, product));
            assert_eq!(status.device_id, expected, "{ids}");
        }
    }

    #[test]
    fn parse_status_reads_battery_time_estimates() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Timed Headset",
              "battery": {
                "status": "BATTERY_AVAILABLE",
                "level": 42,
                "time_to_empty_min": 144,
                "time_to_full_min": 302
              }
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert_eq!(status.time_to_empty_min, Some(144));
        assert_eq!(status.time_to_full_min, Some(302));
    }

    #[test]
    fn parse_status_accepts_short_battery_time_keys() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Legacy Timed Headset",
              "battery": {
                "status": "BATTERY_CHARGING",
                "level": 50,
                "time_to_empty": 60,
                "time_to_full": 45
              }
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert_eq!(status.time_to_empty_min, Some(60));
        assert_eq!(status.time_to_full_min, Some(45));
    }

    #[test]
    fn parse_status_ignores_negative_and_malformed_battery_times() {
        for (empty, full, expected_empty, expected_full) in [
            (-1, -1, None, None),
            (0, 0, Some(0), Some(0)),
            (144, -5, Some(144), None),
        ] {
            let json = format!(
                r#"{{
                  "devices": [
                    {{
                      "product": "Unusual Times",
                      "battery": {{
                        "status": "BATTERY_AVAILABLE",
                        "level": 50,
                        "time_to_empty_min": {empty},
                        "time_to_full_min": {full}
                      }}
                    }}
                  ]
                }}"#
            );

            let status = parse_status(json.as_bytes()).unwrap();

            assert_eq!(status.time_to_empty_min, expected_empty, "empty {empty}");
            assert_eq!(status.time_to_full_min, expected_full, "full {full}");
        }

        let json = r#"
        {
          "devices": [
            {
              "product": "String Times",
              "battery": {
                "status": "BATTERY_AVAILABLE",
                "level": 50,
                "time_to_empty_min": "45",
                "time_to_full_min": "unknown"
              }
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();
        assert_eq!(status.time_to_empty_min, Some(45));
        assert_eq!(status.time_to_full_min, None);

        let json = r#"
        {
          "devices": [
            {
              "product": "Invalid Times",
              "battery": {
                "status": "BATTERY_AVAILABLE",
                "level": 50,
                "time_to_empty_min": {"unexpected": true},
                "time_to_full_min": null
              }
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();
        assert_eq!(status.time_to_empty_min, None);
        assert_eq!(status.time_to_full_min, None);
    }

    #[test]
    fn parse_status_reads_a_reported_sidetone_level() {
        // HeadsetControl only includes `sidetone` on devices that can report
        // the current level (CAP_SIDETONE_STATUS).
        let json = r#"
        {
          "devices": [
            {
              "product": "Readable Headset",
              "capabilities_str": ["sidetone", "sidetone status"],
              "battery": {"status": "BATTERY_AVAILABLE", "level": 80},
              "sidetone": {
                "level": 85,
                "device_level": 2,
                "name": "Medium"
              }
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert_eq!(status.sidetone_level, Some(85));
    }

    #[test]
    fn parse_status_accepts_a_sidetone_object_without_a_level() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Odd Headset",
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50},
              "sidetone": {"name": "Medium"}
            }
          ]
        }
        "#;

        assert_eq!(parse_status(json.as_bytes()).unwrap().sidetone_level, None);
    }

    #[test]
    fn parse_status_clamps_or_ignores_a_reported_sidetone_level() {
        for (reported, expected) in [
            (0, Some(0)),
            (1, Some(1)),
            (128, Some(128)),
            (129, Some(128)),
            (500, Some(128)),
            // Negative values are sentinels, not levels.
            (-1, None),
        ] {
            let json = format!(
                r#"{{
                  "devices": [
                    {{
                      "product": "Loud Headset",
                      "battery": {{"status": "BATTERY_AVAILABLE", "level": 50}},
                      "sidetone": {{"level": {reported}}}
                    }}
                  ]
                }}"#
            );

            assert_eq!(
                parse_status(json.as_bytes()).unwrap().sidetone_level,
                expected,
                "reported level {reported}"
            );
        }
    }

    #[test]
    fn parse_status_keeps_the_first_of_multiple_devices() {
        let json = r#"
        {
          "devices": [
            {
              "product": "First Headset",
              "capabilities_str": ["sidetone"],
              "battery": {"status": "BATTERY_CHARGING", "level": 12}
            },
            {
              "product": "Second Headset",
              "capabilities_str": ["battery"],
              "battery": {"status": "BATTERY_AVAILABLE", "level": 99}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert_eq!(status.device_name, "First Headset");
        assert_eq!(status.battery_level, 12);
        assert_eq!(status.battery_state, BatteryState::Charging);
        assert!(status.has_sidetone);
    }

    #[test]
    fn parse_status_without_sidetone_capability() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Battery Only",
              "capabilities_str": ["battery", "notifications"],
              "battery": {"status": "BATTERY_AVAILABLE", "level": 40}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert!(!status.has_sidetone);
        assert_eq!(status.device_name, "Battery Only");
        assert_eq!(status.battery_state, BatteryState::Medium);
    }

    #[test]
    fn parse_status_without_capabilities_field_defaults_to_no_sidetone() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Minimal Headset",
              "battery": {"status": "BATTERY_AVAILABLE", "level": 100}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert!(!status.has_sidetone);
        assert_eq!(status.battery_state, BatteryState::Good);
    }

    #[test]
    fn parse_status_with_empty_devices_is_no_device() {
        assert_eq!(
            parse_status(br#"{"devices": []}"#),
            Err(HeadsetError::NoDevice)
        );
    }

    #[test]
    fn parse_status_accepts_negative_and_zero_levels() {
        let negative = r#"
        {
          "devices": [
            {
              "product": "No Readings",
              "capabilities_str": [],
              "battery": {"status": "BATTERY_UNAVAILABLE", "level": -1}
            }
          ]
        }
        "#;
        let zero = r#"
        {
          "devices": [
            {
              "product": "Drained",
              "capabilities_str": ["sidetone"],
              "battery": {"status": "BATTERY_AVAILABLE", "level": 0}
            }
          ]
        }
        "#;

        let status = parse_status(negative.as_bytes()).unwrap();
        assert_eq!(status.battery_level, -1);
        assert_eq!(status.battery_state, BatteryState::Unavailable);

        let status = parse_status(zero.as_bytes()).unwrap();
        assert_eq!(status.battery_level, 0);
        assert_eq!(status.battery_state, BatteryState::Low);
        assert!(status.has_sidetone);
    }

    #[test]
    fn parse_status_propagates_non_ascii_device_names() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Casque Sans Fil Ünïcode",
              "battery": {"status": "BATTERY_AVAILABLE", "level": 65}
            }
          ]
        }
        "#;

        assert_eq!(
            parse_status(json.as_bytes()).unwrap().device_name,
            "Casque Sans Fil Ünïcode"
        );
    }

    #[test]
    fn parse_status_ignores_unknown_fields() {
        let json = r#"
        {
          "version": "1.0",
          "devices": [
            {
              "product": "Future Proof",
              "future_field": {"nested": true},
              "battery": {"status": "BATTERY_CHARGING", "level": 33, "extra": 1}
            }
          ],
          "extra_top_level": [1, 2, 3]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert_eq!(status.device_name, "Future Proof");
        assert_eq!(status.battery_state, BatteryState::Charging);
        assert_eq!(status.battery_level, 33);
    }

    #[test]
    fn parse_status_rejects_invalid_json() {
        for json in [
            &b"not json"[..],
            &b"{}"[..],
            &b"[]"[..],
            &b"null"[..],
            &b"{\"devices\": 42}"[..],
        ] {
            assert!(
                matches!(parse_status(json), Err(HeadsetError::Parse(_))),
                "input {json:?} should fail to parse"
            );
        }
    }

    #[test]
    fn parse_status_rejects_truncated_json() {
        let truncated = &REALISTIC_JSON.as_bytes()[..REALISTIC_JSON.len() / 2];

        assert!(matches!(
            parse_status(truncated),
            Err(HeadsetError::Parse(_))
        ));
    }

    #[test]
    fn parse_status_rejects_invalid_utf8() {
        let invalid = b"{\"devices\": [{\"product\": \"\xff\xfe\"}]}";

        assert!(matches!(parse_status(invalid), Err(HeadsetError::Parse(_))));
    }

    #[test]
    fn parse_status_rejects_empty_input() {
        assert!(matches!(parse_status(b""), Err(HeadsetError::Parse(_))));
    }

    #[test]
    fn parse_status_rejects_missing_required_fields() {
        for json in [
            &br#"{"devices": [{"battery": {"status": "BATTERY_AVAILABLE", "level": 50}}]}"#[..],
            &br#"{"devices": [{"product": "No Battery"}]}"#[..],
            &br#"{"devices": [{"product": "No Level", "battery": {"status": "BATTERY_AVAILABLE"}}]}"#[..],
        ] {
            assert!(
                matches!(parse_status(json), Err(HeadsetError::Parse(_))),
                "input {:?} should fail to parse",
                String::from_utf8_lossy(json)
            );
        }
    }

    // --- command line construction ----------------------------------------

    fn args_of(command: &Command) -> Vec<String> {
        command
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn command_in_normal_mode_has_no_arguments() {
        let headset = HeadsetControl::new(Mode::Normal);
        let command = headset.command();

        assert_eq!(command.get_program().to_string_lossy(), "headsetcontrol");
        assert!(args_of(&command).is_empty());
    }

    #[test]
    fn command_in_test_mode_prepends_the_test_device_flag() {
        let headset = HeadsetControl::new(Mode::Test);
        let command = headset.command();

        assert_eq!(command.get_program().to_string_lossy(), "headsetcontrol");
        assert_eq!(args_of(&command), vec![TEST_DEVICE_FLAG.to_string()]);
    }

    #[test]
    fn command_is_rebuilt_from_the_same_mode_every_time() {
        let headset = HeadsetControl::new(Mode::Test);

        assert_eq!(args_of(&headset.command()), args_of(&headset.command()));
        assert_eq!(
            args_of(&headset.command()),
            vec![TEST_DEVICE_FLAG.to_string()]
        );
    }

    #[test]
    fn command_never_produces_duplicate_flags() {
        let headset = HeadsetControl::new(Mode::Test);
        let args = args_of(&headset.command());

        assert_eq!(
            args.iter().filter(|arg| *arg == TEST_DEVICE_FLAG).count(),
            1
        );
    }

    #[test]
    fn command_in_normal_mode_with_device_passes_dash_d() {
        let device = DeviceId::new(0x1038, 0x12ad);
        let headset = HeadsetControl::with_device(Mode::Normal, Some(device));

        assert_eq!(args_of(&headset.command()), vec!["-d", "1038:12ad"]);
    }

    #[test]
    fn command_in_test_mode_with_device_has_test_flag_then_device() {
        let device = DeviceId::new(0xf00b, 0xa00c);
        let headset = HeadsetControl::with_device(Mode::Test, Some(device));

        assert_eq!(
            args_of(&headset.command()),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c"]
        );
    }

    #[test]
    fn command_places_device_before_other_flags() {
        let device = DeviceId::new(0xf00b, 0xa00c);
        let headset = HeadsetControl::with_device(Mode::Test, Some(device));
        let mut command = headset.command();
        command.arg("-o").arg("json");

        assert_eq!(
            args_of(&command),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "-o", "json"]
        );
    }

    #[test]
    fn new_and_with_device_none_produce_the_same_command() {
        let new = HeadsetControl::new(Mode::Normal);
        let explicit_none = HeadsetControl::with_device(Mode::Normal, None);

        assert_eq!(args_of(&new.command()), args_of(&explicit_none.command()));
        assert!(args_of(&new.command()).is_empty());
    }

    #[test]
    fn write_commands_use_the_expected_flags() {
        let headset = HeadsetControl::new(Mode::Normal);

        assert_eq!(args_of(&headset.lights_command(true)), vec!["-l", "1"]);
        assert_eq!(args_of(&headset.lights_command(false)), vec!["-l", "0"]);
        assert_eq!(args_of(&headset.volume_command(77)), vec!["--volume", "77"]);
        assert_eq!(args_of(&headset.volume_command(0)), vec!["--volume", "0"]);
        assert_eq!(
            args_of(&headset.anc_command(AncMode::Off)),
            vec!["--anc", "0"]
        );
        assert_eq!(
            args_of(&headset.anc_command(AncMode::NoiseCancelling)),
            vec!["--anc", "1"]
        );
        assert_eq!(
            args_of(&headset.anc_command(AncMode::Ambient)),
            vec!["--anc", "2"]
        );
        assert_eq!(
            args_of(&headset.equalizer_preset_command(3)),
            vec!["-p", "3"]
        );
        assert_eq!(
            args_of(&headset.equalizer_preset_command(0)),
            vec!["-p", "0"]
        );
    }

    #[test]
    fn write_commands_append_test_and_device_flags_first() {
        let device = DeviceId::new(0xf00b, 0xa00c);
        let headset = HeadsetControl::with_device(Mode::Test, Some(device));

        assert_eq!(
            args_of(&headset.lights_command(true)),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "-l", "1"]
        );
        assert_eq!(
            args_of(&headset.volume_command(96)),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "--volume", "96"]
        );
        assert_eq!(
            args_of(&headset.anc_command(AncMode::Ambient)),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "--anc", "2"]
        );
        assert_eq!(
            args_of(&headset.equalizer_preset_command(2)),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "-p", "2"]
        );
    }

    #[test]
    fn lights_sound_write_commands_use_the_expected_flags() {
        let headset = HeadsetControl::new(Mode::Normal);

        assert_eq!(
            args_of(&headset.light_color_command(Rgb::new(0x1a, 0x2b, 0x3c))),
            vec!["--light-color", "1a2b3c"]
        );
        assert_eq!(
            args_of(&headset.notification_sound_command(true)),
            vec!["-n", "1"]
        );
        assert_eq!(
            args_of(&headset.notification_sound_command(false)),
            vec!["-n", "0"]
        );
        assert_eq!(
            args_of(&headset.voice_prompts_command(true)),
            vec!["-v", "1"]
        );
        assert_eq!(
            args_of(&headset.voice_prompts_command(false)),
            vec!["-v", "0"]
        );
    }

    #[test]
    fn lights_sound_write_commands_append_test_and_device_flags_first() {
        let device = DeviceId::new(0xf00b, 0xa00c);
        let headset = HeadsetControl::with_device(Mode::Test, Some(device));

        assert_eq!(
            args_of(&headset.light_color_command(Rgb::new(0xff, 0x00, 0xaa))),
            vec![
                TEST_DEVICE_FLAG,
                "-d",
                "f00b:a00c",
                "--light-color",
                "ff00aa"
            ]
        );
        assert_eq!(
            args_of(&headset.notification_sound_command(true)),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "-n", "1"]
        );
        assert_eq!(
            args_of(&headset.voice_prompts_command(false)),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "-v", "0"]
        );
    }

    #[test]
    fn anc_mode_args_and_labels_are_stable() {
        for (mode, arg, label) in [
            (AncMode::Off, "0", "Off"),
            (AncMode::NoiseCancelling, "1", "Noise cancelling"),
            (AncMode::Ambient, "2", "Ambient"),
        ] {
            assert_eq!(mode.as_arg(), arg, "{mode:?}");
            assert_eq!(mode.label(), label, "{mode:?}");
        }
    }

    #[test]
    fn mic_control_write_commands_use_the_expected_flags() {
        let headset = HeadsetControl::new(Mode::Normal);

        assert_eq!(
            args_of(&headset.mic_volume_command(64)),
            vec!["--microphone-volume", "64"]
        );
        assert_eq!(
            args_of(&headset.mic_volume_command(0)),
            vec!["--microphone-volume", "0"]
        );
        assert_eq!(
            args_of(&headset.mic_volume_command(128)),
            vec!["--microphone-volume", "128"]
        );
        assert_eq!(
            args_of(&headset.noise_filter_command(NoiseFilter::Off)),
            vec!["--noise-filter", "0"]
        );
        assert_eq!(
            args_of(&headset.noise_filter_command(NoiseFilter::Low)),
            vec!["--noise-filter", "1"]
        );
        assert_eq!(
            args_of(&headset.noise_filter_command(NoiseFilter::High)),
            vec!["--noise-filter", "2"]
        );
        assert_eq!(
            args_of(&headset.rotate_to_mute_command(true)),
            vec!["-r", "1"]
        );
        assert_eq!(
            args_of(&headset.rotate_to_mute_command(false)),
            vec!["-r", "0"]
        );
        assert_eq!(
            args_of(&headset.mic_mute_led_brightness_command(0)),
            vec!["--microphone-mute-led-brightness", "0"]
        );
        assert_eq!(
            args_of(&headset.mic_mute_led_brightness_command(3)),
            vec!["--microphone-mute-led-brightness", "3"]
        );
    }

    #[test]
    fn mic_control_write_commands_append_test_and_device_flags_first() {
        let device = DeviceId::new(0xf00b, 0xa00c);
        let headset = HeadsetControl::with_device(Mode::Test, Some(device));

        assert_eq!(
            args_of(&headset.mic_volume_command(96)),
            vec![
                TEST_DEVICE_FLAG,
                "-d",
                "f00b:a00c",
                "--microphone-volume",
                "96"
            ]
        );
        assert_eq!(
            args_of(&headset.noise_filter_command(NoiseFilter::High)),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "--noise-filter", "2"]
        );
        assert_eq!(
            args_of(&headset.rotate_to_mute_command(true)),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "-r", "1"]
        );
        assert_eq!(
            args_of(&headset.mic_mute_led_brightness_command(2)),
            vec![
                TEST_DEVICE_FLAG,
                "-d",
                "f00b:a00c",
                "--microphone-mute-led-brightness",
                "2"
            ]
        );
    }

    // --- device resolution -------------------------------------------------

    #[test]
    fn test_mode_without_explicit_device_uses_first_status_device_id() {
        let status = parse_status(TEST_DEVICE_FIXTURE.as_bytes()).unwrap();

        let device = choose_device(Mode::Test, None, || Ok(status)).unwrap();

        assert_eq!(device, Some(DeviceId::new(0xf00b, 0xa00c)));
    }

    #[test]
    fn explicit_device_wins_without_probing_status() {
        let explicit = DeviceId::new(0x1b1c, 0x0a4f);

        for mode in [Mode::Normal, Mode::Test] {
            let device = choose_device(mode, Some(explicit), || {
                panic!("status must not be queried with an explicit device")
            })
            .unwrap();
            assert_eq!(device, Some(explicit), "{mode:?}");
        }
    }

    #[test]
    fn normal_mode_without_explicit_device_does_not_probe_status() {
        let device = choose_device(Mode::Normal, None, || {
            panic!("normal mode must not probe for a device")
        })
        .unwrap();

        assert_eq!(device, None);
    }

    #[test]
    fn test_mode_propagates_probe_errors() {
        let error =
            choose_device(Mode::Test, None, || parse_status(br#"{"devices": []}"#)).unwrap_err();

        assert_eq!(error, HeadsetError::NoDevice);

        let error = choose_device(Mode::Test, None, || {
            Err::<HeadsetStatus, _>(HeadsetError::CommandFailed(1))
        })
        .unwrap_err();
        assert_eq!(error, HeadsetError::CommandFailed(1));
    }

    #[test]
    fn test_mode_without_a_reported_id_falls_back_to_no_device_flag() {
        let status = parse_status(
            br#"{"devices": [{"product": "No ID", "battery": {"status": "BATTERY_AVAILABLE", "level": 50}}]}"#,
        )
        .unwrap();

        let device = choose_device(Mode::Test, None, || Ok(status)).unwrap();
        assert_eq!(device, None);
    }

    #[test]
    fn resolve_with_explicit_device_returns_a_backend_for_it() {
        let device = DeviceId::new(0x1038, 0x12ad);

        let (headset, status) = HeadsetControl::resolve(Mode::Normal, Some(device)).unwrap();

        assert!(status.is_none());
        assert_eq!(args_of(&headset.command()), vec!["-d", "1038:12ad"]);
    }

    // --- constants ---------------------------------------------------------

    #[test]
    fn protocol_constants_are_stable() {
        assert_eq!(TEST_DEVICE_FLAG, "--test-device");
        assert_eq!(SIDETONE_MAX, 128);
    }

    // --- HeadsetError ------------------------------------------------------

    #[test]
    fn error_display_messages_are_stable() {
        assert_eq!(
            HeadsetError::Unavailable("No such file or directory".to_string()).to_string(),
            "headsetcontrol could not be started: No such file or directory"
        );
        assert_eq!(
            HeadsetError::NoDevice.to_string(),
            "no supported headset found"
        );
        assert_eq!(
            HeadsetError::Parse("expected value at line 1".to_string()).to_string(),
            "could not parse headsetcontrol output: expected value at line 1"
        );
        assert_eq!(
            HeadsetError::CommandFailed(3).to_string(),
            "headsetcontrol exited with status 3"
        );
        assert_eq!(
            HeadsetError::CommandFailed(-1).to_string(),
            "headsetcontrol exited with status -1"
        );
    }

    #[test]
    fn errors_have_no_source() {
        for error in [
            HeadsetError::Unavailable("boom".to_string()),
            HeadsetError::NoDevice,
            HeadsetError::Parse("boom".to_string()),
            HeadsetError::CommandFailed(1),
        ] {
            assert!(error.source().is_none(), "{error:?} should have no source");
        }
    }

    #[test]
    fn errors_are_usable_as_boxed_std_errors() {
        let error: Box<dyn std::error::Error> = Box::new(HeadsetError::NoDevice);

        assert_eq!(error.to_string(), "no supported headset found");
    }

    // --- mock backend ------------------------------------------------------

    #[test]
    fn mock_available_exposes_a_healthy_device() {
        let headset = mock::MockHeadset::available();

        assert_eq!(
            headset.status().unwrap(),
            HeadsetStatus {
                device_name: "Test Device".to_string(),
                device_id: Some(DeviceId::new(0xf00b, 0xa00c)),
                battery_level: 42,
                battery_state: BatteryState::Medium,
                time_to_empty_min: None,
                time_to_full_min: None,
                battery_voltage_mv: None,
                has_sidetone: true,
                sidetone_level: None,
                capabilities: Vec::new(),
                mic_muted: None,
                mic_attached: None,
                chatmix: None,
                volume: None,
                equalizer_presets: Vec::new(),
                equalizer_presets_count: None,
                equalizer_info: None,
                equalizer_preset_curves: Vec::new(),
            }
        );
        assert!(headset.calls().is_empty());
    }

    #[test]
    fn mock_can_expose_a_readable_sidetone_level() {
        let headset = mock::MockHeadset::readable_sidetone(72);

        assert_eq!(headset.status().unwrap().sidetone_level, Some(72));
    }

    #[test]
    fn mock_failing_sidetone_write_still_records_the_call() {
        let mut headset = mock::MockHeadset::available();
        headset.fail_set = true;

        assert_eq!(
            headset.set_sidetone(SIDETONE_MAX),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(headset.calls(), vec![SIDETONE_MAX]);
    }

    #[test]
    fn mock_records_extended_device_writes() {
        let headset = mock::MockHeadset::available();

        headset.set_lights(true).unwrap();
        headset.set_lights(false).unwrap();
        headset.set_volume(77).unwrap();
        headset.set_anc(AncMode::Ambient).unwrap();
        headset.set_equalizer_preset(2).unwrap();

        assert_eq!(*headset.lights_calls.borrow(), vec![true, false]);
        assert_eq!(*headset.volume_calls.borrow(), vec![77]);
        assert_eq!(*headset.anc_calls.borrow(), vec![AncMode::Ambient]);
        assert_eq!(*headset.equalizer_preset_calls.borrow(), vec![2]);
    }

    #[test]
    fn mock_can_fail_extended_device_writes() {
        let mut headset = mock::MockHeadset::available();
        headset.fail_set = true;

        assert_eq!(
            headset.set_lights(true),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(headset.set_volume(64), Err(HeadsetError::CommandFailed(1)));
        assert_eq!(
            headset.set_anc(AncMode::NoiseCancelling),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_equalizer_preset(1),
            Err(HeadsetError::CommandFailed(1))
        );

        assert_eq!(*headset.lights_calls.borrow(), vec![true]);
        assert_eq!(*headset.volume_calls.borrow(), vec![64]);
        assert_eq!(*headset.anc_calls.borrow(), vec![AncMode::NoiseCancelling]);
        assert_eq!(*headset.equalizer_preset_calls.borrow(), vec![1]);
    }

    #[test]
    fn mock_records_lights_and_sound_writes() {
        let headset = mock::MockHeadset::available();

        headset.set_light_color(Rgb::new(0x12, 0x34, 0x56)).unwrap();
        headset.set_notification_sound(true).unwrap();
        headset.set_notification_sound(false).unwrap();
        headset.set_voice_prompts(false).unwrap();

        assert_eq!(
            *headset.light_color_calls.borrow(),
            vec![Rgb::new(0x12, 0x34, 0x56)]
        );
        assert_eq!(
            *headset.notification_sound_calls.borrow(),
            vec![true, false]
        );
        assert_eq!(*headset.voice_prompts_calls.borrow(), vec![false]);
    }

    #[test]
    fn mock_can_fail_lights_and_sound_writes_and_still_records_them() {
        let mut headset = mock::MockHeadset::available();
        headset.fail_set = true;

        let color = Rgb::new(0xab, 0xcd, 0xef);
        assert_eq!(
            headset.set_light_color(color),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_notification_sound(true),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_voice_prompts(true),
            Err(HeadsetError::CommandFailed(1))
        );

        assert_eq!(*headset.light_color_calls.borrow(), vec![color]);
        assert_eq!(*headset.notification_sound_calls.borrow(), vec![true]);
        assert_eq!(*headset.voice_prompts_calls.borrow(), vec![true]);
    }

    #[test]
    fn anc_modes_cycle_through_indices_and_labels() {
        let modes = [
            (AncMode::Off, 0, "Off"),
            (AncMode::NoiseCancelling, 1, "Noise cancelling"),
            (AncMode::Ambient, 2, "Ambient"),
        ];

        for (mode, index, label) in modes {
            assert_eq!(mode.index(), index);
            assert_eq!(AncMode::from_index(index), Some(mode));
            assert_eq!(mode.as_arg(), index.to_string());
            assert_eq!(mode.label(), label);
        }

        assert_eq!(AncMode::Off.next(), AncMode::NoiseCancelling);
        assert_eq!(AncMode::NoiseCancelling.next(), AncMode::Ambient);
        assert_eq!(AncMode::Ambient.next(), AncMode::Off);
        assert_eq!(AncMode::from_index(3), None);
    }

    #[test]
    fn mock_records_mic_control_writes() {
        let headset = mock::MockHeadset::available();

        headset.set_mic_volume(64).unwrap();
        headset.set_mic_volume(128).unwrap();
        headset.set_noise_filter(NoiseFilter::Low).unwrap();
        headset.set_noise_filter(NoiseFilter::High).unwrap();
        headset.set_rotate_to_mute(true).unwrap();
        headset.set_rotate_to_mute(false).unwrap();
        headset.set_mic_mute_led_brightness(3).unwrap();

        assert_eq!(*headset.mic_volume_calls.borrow(), vec![64, 128]);
        assert_eq!(
            *headset.noise_filter_calls.borrow(),
            vec![NoiseFilter::Low, NoiseFilter::High]
        );
        assert_eq!(*headset.rotate_to_mute_calls.borrow(), vec![true, false]);
        assert_eq!(*headset.mic_mute_led_calls.borrow(), vec![3]);
    }

    #[test]
    fn mock_can_fail_mic_control_writes() {
        let mut headset = mock::MockHeadset::available();
        headset.fail_set = true;

        assert_eq!(
            headset.set_mic_volume(40),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_noise_filter(NoiseFilter::Low),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_rotate_to_mute(true),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_mic_mute_led_brightness(2),
            Err(HeadsetError::CommandFailed(1))
        );

        assert_eq!(*headset.mic_volume_calls.borrow(), vec![40]);
        assert_eq!(*headset.noise_filter_calls.borrow(), vec![NoiseFilter::Low]);
        assert_eq!(*headset.rotate_to_mute_calls.borrow(), vec![true]);
        assert_eq!(*headset.mic_mute_led_calls.borrow(), vec![2]);
    }

    #[test]
    fn noise_filters_cycle_through_indices_and_labels() {
        let filters = [
            (NoiseFilter::Off, 0, "Off"),
            (NoiseFilter::Low, 1, "Low"),
            (NoiseFilter::High, 2, "High"),
        ];

        for (filter, index, label) in filters {
            assert_eq!(filter.index(), index);
            assert_eq!(NoiseFilter::from_index(index), Some(filter));
            assert_eq!(filter.as_arg(), index.to_string());
            assert_eq!(filter.label(), label);
        }

        assert_eq!(NoiseFilter::Off.next(), NoiseFilter::Low);
        assert_eq!(NoiseFilter::Low.next(), NoiseFilter::High);
        assert_eq!(NoiseFilter::High.next(), NoiseFilter::Off);
        assert_eq!(NoiseFilter::from_index(3), None);
        assert_eq!(NoiseFilter::from_index(u8::MAX), None);
        assert_eq!(NoiseFilter::default(), NoiseFilter::Off);
    }

    #[test]
    fn noise_filter_serde_roundtrips_as_index() {
        for (filter, index) in [
            (NoiseFilter::Off, 0),
            (NoiseFilter::Low, 1),
            (NoiseFilter::High, 2),
        ] {
            let json = serde_json::to_string(&filter).unwrap();
            assert_eq!(json, index.to_string());
            assert_eq!(serde_json::from_str::<NoiseFilter>(&json).unwrap(), filter);
        }
    }

    #[test]
    fn noise_filter_serde_rejects_invalid_indices() {
        for json in ["3", "4", "255", "-1", "\"low\"", "null"] {
            assert!(
                serde_json::from_str::<NoiseFilter>(json).is_err(),
                "{json} should be rejected"
            );
        }
    }

    #[test]
    fn mock_status_returns_the_configured_error() {
        let headset = mock::MockHeadset::new(Err(HeadsetError::CommandFailed(9)));

        assert_eq!(headset.status(), Err(HeadsetError::CommandFailed(9)));
        assert_eq!(headset.devices(), Err(HeadsetError::CommandFailed(9)));
    }

    #[test]
    fn mock_devices_derives_a_summary_from_status() {
        let headset = mock::MockHeadset::available();

        assert_eq!(
            headset.devices().unwrap(),
            vec![DeviceSummary {
                device_id: Some(DeviceId::new(0xf00b, 0xa00c)),
                product: "Test Device".to_string(),
                vendor: "HeadsetControl".to_string(),
                status: "success".to_string(),
                battery_level: Some(42),
                battery_state: Some(BatteryState::Medium),
            }]
        );
    }

    #[test]
    fn mock_devices_propagates_no_device_and_returns_configured_lists() {
        let missing = mock::MockHeadset::missing();
        assert_eq!(missing.devices(), Err(HeadsetError::NoDevice));

        let configured = vec![
            DeviceSummary {
                device_id: Some(DeviceId::new(1, 2)),
                product: "First".to_string(),
                vendor: "Vendor".to_string(),
                status: "success".to_string(),
                battery_level: Some(80),
                battery_state: Some(BatteryState::Good),
            },
            DeviceSummary {
                device_id: None,
                product: "Second".to_string(),
                vendor: "Vendor".to_string(),
                status: "partial".to_string(),
                battery_level: None,
                battery_state: None,
            },
        ];
        let headset = mock::MockHeadset::available().with_devices(configured.clone());

        assert_eq!(headset.devices(), Ok(configured));
    }
    #[test]
    fn anc_startup_modes_cycle_through_indices_and_labels() {
        let modes = [
            (AncStartupMode::Off, 0, "Off"),
            (AncStartupMode::NoiseCancelling, 1, "Noise cancelling"),
            (AncStartupMode::Ambient, 2, "Ambient"),
            (AncStartupMode::ModeAtPowerOff, 3, "Mode at power off"),
        ];

        for (mode, index, label) in modes {
            assert_eq!(mode.index(), index);
            assert_eq!(AncStartupMode::from_index(index), Some(mode));
            assert_eq!(mode.as_arg(), index.to_string());
            assert_eq!(mode.label(), label);
        }

        assert_eq!(AncStartupMode::Off.next(), AncStartupMode::NoiseCancelling);
        assert_eq!(
            AncStartupMode::NoiseCancelling.next(),
            AncStartupMode::Ambient
        );
        assert_eq!(
            AncStartupMode::Ambient.next(),
            AncStartupMode::ModeAtPowerOff
        );
        assert_eq!(AncStartupMode::ModeAtPowerOff.next(), AncStartupMode::Off);
        assert_eq!(AncStartupMode::from_index(4), None);
        assert_eq!(AncStartupMode::from_index(255), None);
        assert_eq!(AncStartupMode::default(), AncStartupMode::Off);
    }

    #[test]
    fn anc_startup_mode_serde_uses_u8_and_rejects_invalid_indices() {
        for (mode, json) in [
            (AncStartupMode::Off, "0"),
            (AncStartupMode::NoiseCancelling, "1"),
            (AncStartupMode::Ambient, "2"),
            (AncStartupMode::ModeAtPowerOff, "3"),
        ] {
            assert_eq!(serde_json::to_string(&mode).unwrap(), json);
            assert_eq!(serde_json::from_str::<AncStartupMode>(json).unwrap(), mode);
        }

        assert!(serde_json::from_str::<AncStartupMode>("4").is_err());
        assert!(serde_json::from_str::<AncStartupMode>("-1").is_err());
        assert!(serde_json::from_str::<AncStartupMode>("\"1\"").is_err());
    }

    #[test]
    fn anc_button_modes_to_arg_covers_all_combinations() {
        assert_eq!(
            AncButtonModes::default(),
            AncButtonModes {
                off: false,
                anc: false,
                ambient: false,
            }
        );
        assert_eq!(AncButtonModes::default().count(), 0);
        assert_eq!(AncButtonModes::default().to_arg(), None);

        for (off, anc, ambient, expected) in [
            (false, false, false, None),
            (true, false, false, Some("off")),
            (false, true, false, Some("anc")),
            (false, false, true, Some("ambient")),
            (true, true, false, Some("off,anc")),
            (true, false, true, Some("off,ambient")),
            (false, true, true, Some("anc,ambient")),
            (true, true, true, Some("off,anc,ambient")),
        ] {
            let modes = AncButtonModes { off, anc, ambient };
            assert_eq!(modes.to_arg().as_deref(), expected, "{modes:?}");
            assert_eq!(modes.count(), off as u8 + anc as u8 + ambient as u8);
        }
    }

    #[test]
    fn anc_button_modes_serde_roundtrips_as_active_name_list() {
        let cases = [
            (AncButtonModes::default(), "[]"),
            (
                AncButtonModes {
                    off: true,
                    anc: false,
                    ambient: false,
                },
                r#"["off"]"#,
            ),
            (
                AncButtonModes {
                    off: false,
                    anc: true,
                    ambient: false,
                },
                r#"["anc"]"#,
            ),
            (
                AncButtonModes {
                    off: false,
                    anc: false,
                    ambient: true,
                },
                r#"["ambient"]"#,
            ),
            (
                AncButtonModes {
                    off: true,
                    anc: true,
                    ambient: false,
                },
                r#"["off","anc"]"#,
            ),
            (
                AncButtonModes {
                    off: true,
                    anc: false,
                    ambient: true,
                },
                r#"["off","ambient"]"#,
            ),
            (
                AncButtonModes {
                    off: false,
                    anc: true,
                    ambient: true,
                },
                r#"["anc","ambient"]"#,
            ),
            (
                AncButtonModes {
                    off: true,
                    anc: true,
                    ambient: true,
                },
                r#"["off","anc","ambient"]"#,
            ),
        ];

        for (modes, json) in cases {
            assert_eq!(serde_json::to_string(&modes).unwrap(), json);
            assert_eq!(serde_json::from_str::<AncButtonModes>(json).unwrap(), modes);
        }
    }

    #[test]
    fn anc_button_modes_deserialization_is_tolerant() {
        assert_eq!(
            serde_json::from_str::<AncButtonModes>(r#"["ambient","bogus",42,null,"off"]"#).unwrap(),
            AncButtonModes {
                off: true,
                anc: false,
                ambient: true,
            }
        );
        assert_eq!(
            serde_json::from_str::<AncButtonModes>(r#""anc, ambient""#).unwrap(),
            AncButtonModes {
                off: false,
                anc: true,
                ambient: true,
            }
        );

        for invalid in ["null", "42", "{}", "true", r#"["bogus"]"#] {
            assert_eq!(
                serde_json::from_str::<AncButtonModes>(invalid).unwrap(),
                AncButtonModes::default(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn power_and_bluetooth_write_commands_use_the_expected_flags() {
        let headset = HeadsetControl::new(Mode::Normal);

        assert_eq!(args_of(&headset.inactive_time_command(0)), vec!["-i", "0"]);
        assert_eq!(
            args_of(&headset.inactive_time_command(90)),
            vec!["-i", "90"]
        );
        assert_eq!(
            args_of(&headset.bt_when_powered_on_command(false)),
            vec!["--bt-when-powered-on", "0"]
        );
        assert_eq!(
            args_of(&headset.bt_when_powered_on_command(true)),
            vec!["--bt-when-powered-on", "1"]
        );
        assert_eq!(
            args_of(&headset.bt_call_volume_command(0)),
            vec!["--bt-call-volume", "0"]
        );
        assert_eq!(
            args_of(&headset.bt_call_volume_command(100)),
            vec!["--bt-call-volume", "100"]
        );
        for mode in [
            AncStartupMode::Off,
            AncStartupMode::NoiseCancelling,
            AncStartupMode::Ambient,
            AncStartupMode::ModeAtPowerOff,
        ] {
            assert_eq!(
                args_of(&headset.anc_startup_mode_command(mode)),
                vec!["--anc-startup-mode", mode.as_arg()]
            );
        }
        assert_eq!(
            args_of(&headset.anc_button_modes_command(AncButtonModes {
                off: false,
                anc: true,
                ambient: true,
            })),
            vec!["--anc-button-modes", "anc,ambient"]
        );
        assert_eq!(
            args_of(&headset.anc_button_modes_command(AncButtonModes {
                off: true,
                anc: true,
                ambient: true,
            })),
            vec!["--anc-button-modes", "off,anc,ambient"]
        );
        // An empty selection still passes the empty argument so
        // HeadsetControl rejects the command.
        assert_eq!(
            args_of(&headset.anc_button_modes_command(AncButtonModes::default())),
            vec!["--anc-button-modes", ""]
        );
    }

    // --- equalizer parsing and backend -------------------------------------

    #[test]
    fn parse_status_reads_equalizer_metadata_and_preset_curves() {
        let json = r#"
        {
          "devices": [
            {
              "product": "EQ Headset",
              "capabilities_str": ["equalizer", "equalizer preset"],
              "equalizer": {
                "bands": 10,
                "baseline": 0,
                "step": 0.5,
                "min": -12,
                "max": 12
              },
              "equalizer_presets": {
                "flat": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                "bass boost": [6, 4, 2, 0, 0, 0, 0, 0, 0, 0],
                "bad": "not a curve",
                "mixed": [1, "oops", 2]
              },
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();

        assert_eq!(
            status.equalizer_info,
            Some(EqualizerInfo {
                bands: 10,
                baseline: 0.0,
                step: 0.5,
                min: -12.0,
                max: 12.0,
            })
        );
        assert_eq!(
            status.equalizer_presets,
            vec!["flat", "bass boost", "bad", "mixed"]
        );
        assert_eq!(
            status.equalizer_preset_curves,
            vec![
                vec![0.0; 10],
                vec![6.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                Vec::new(),
                Vec::new(),
            ]
        );
    }

    #[test]
    fn parse_status_falls_back_to_equalizer_metadata_defaults() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Fallback Headset",
              "capabilities_str": ["equalizer"],
              "equalizer_presets": {
                "flat": [0, 0, 0, 0, 0],
                "bass": [1, 2, 3, 4, 5]
              },
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();
        assert_eq!(status.equalizer_info, Some(EqualizerInfo::fallback(5)));

        let json = r#"
        {
          "devices": [
            {
              "product": "No Curves Headset",
              "capabilities_str": ["equalizer"],
              "equalizer_presets": {"empty": []},
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();
        assert_eq!(status.equalizer_info, Some(EqualizerInfo::fallback(10)));

        let json = r#"
        {
          "devices": [
            {
              "product": "Invalid Metadata Headset",
              "capabilities_str": ["equalizer"],
              "equalizer": {"bands": 0, "baseline": 0, "step": 0, "min": 5, "max": 5},
              "equalizer_presets": {"flat": [0, 0, 0]},
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();
        assert_eq!(status.equalizer_info, Some(EqualizerInfo::fallback(3)));

        // Metadata without the capability is ignored.
        let json = r#"
        {
          "devices": [
            {
              "product": "Metadata Without Capability",
              "equalizer": {"bands": 10, "baseline": 0, "step": 0.5, "min": -12, "max": 12},
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();
        assert_eq!(status.equalizer_info, None);
    }

    #[test]
    fn parse_status_fallback_uses_the_first_non_empty_preset_curve() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Later Curve Headset",
              "capabilities_str": ["equalizer"],
              "equalizer_presets": {
                "malformed": "not a curve",
                "empty": [],
                "valid": [1, 2, 3, 4]
              },
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();
        assert_eq!(status.equalizer_info, Some(EqualizerInfo::fallback(4)));

        let empty = Vec::new();
        let long = vec![0.0; usize::from(u8::MAX) + 20];
        let info = resolve_equalizer_info(None, &["equalizer".to_string()], &[empty, long])
            .expect("equalizer capability yields fallback info");
        assert_eq!(info, EqualizerInfo::fallback(u8::MAX));
    }

    #[test]
    fn parse_status_without_equalizer_capability_or_metadata_has_no_info() {
        let status = parse_status(CORSAIR_FIXTURE.as_bytes()).unwrap();
        assert_eq!(status.equalizer_info, None);
        assert!(status.equalizer_preset_curves.is_empty());

        let status = parse_status(REALISTIC_JSON.as_bytes()).unwrap();
        assert_eq!(status.equalizer_info, None);
        assert!(status.equalizer_preset_curves.is_empty());
    }

    #[test]
    fn parse_status_reads_equalizer_metadata_from_test_device_fixture() {
        let status = parse_status(TEST_DEVICE_FIXTURE.as_bytes()).unwrap();

        assert_eq!(
            status.equalizer_info,
            Some(EqualizerInfo {
                bands: 10,
                baseline: 0.0,
                step: 0.5,
                min: -12.0,
                max: 12.0,
            })
        );
        assert_eq!(
            status.equalizer_preset_curves,
            vec![
                vec![0.0; 10],
                vec![6.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 6.0, 6.0],
                vec![4.0, 2.0, 0.0, -2.0, -2.0, -2.0, 0.0, 2.0, 4.0, 4.0],
            ]
        );
    }

    #[test]
    fn parse_status_tolerates_malformed_equalizer_fields() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Bad Equalizer Fields",
              "capabilities_str": ["equalizer"],
              "equalizer": "broken",
              "equalizer_presets": ["not", "an", "object"],
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;

        let status = parse_status(json.as_bytes()).unwrap();
        assert_eq!(status.equalizer_info, Some(EqualizerInfo::fallback(10)));
        assert!(status.equalizer_presets.is_empty());
        assert!(status.equalizer_preset_curves.is_empty());
    }

    #[test]
    fn write_commands_cover_equalizer_and_volume_limiter() {
        let headset = HeadsetControl::new(Mode::Normal);

        assert_eq!(
            args_of(&headset.equalizer_command(&[0.0, 2.0, 4.0, 2.0, 0.0, -2.0])),
            vec!["-e", "0,2,4,2,0,-2"]
        );
        assert_eq!(
            args_of(&headset.parametric_equalizer_command(&[
                ParametricBand {
                    freq: 1000,
                    gain: 2.0,
                    q: 1.0,
                    kind: crate::equalizer::ParametricKind::Peaking,
                },
                ParametricBand {
                    freq: 100,
                    gain: 0.5,
                    q: 0.75,
                    kind: crate::equalizer::ParametricKind::LowShelf,
                },
            ])),
            vec![
                "--parametric-equalizer",
                "1000,2,1,peaking;100,0.5,0.75,lowshelf"
            ]
        );
        assert_eq!(
            args_of(&headset.volume_limiter_command(true)),
            vec!["--volume-limiter", "1"]
        );
        assert_eq!(
            args_of(&headset.volume_limiter_command(false)),
            vec!["--volume-limiter", "0"]
        );
    }

    #[test]
    fn power_and_bluetooth_write_commands_append_test_and_device_flags_first() {
        let device = DeviceId::new(0xf00b, 0xa00c);
        let headset = HeadsetControl::with_device(Mode::Test, Some(device));

        assert_eq!(
            args_of(&headset.inactive_time_command(15)),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "-i", "15"]
        );
        assert_eq!(
            args_of(&headset.bt_when_powered_on_command(true)),
            vec![
                TEST_DEVICE_FLAG,
                "-d",
                "f00b:a00c",
                "--bt-when-powered-on",
                "1"
            ]
        );
        assert_eq!(
            args_of(&headset.bt_call_volume_command(50)),
            vec![
                TEST_DEVICE_FLAG,
                "-d",
                "f00b:a00c",
                "--bt-call-volume",
                "50"
            ]
        );
        assert_eq!(
            args_of(&headset.anc_startup_mode_command(AncStartupMode::ModeAtPowerOff)),
            vec![
                TEST_DEVICE_FLAG,
                "-d",
                "f00b:a00c",
                "--anc-startup-mode",
                "3"
            ]
        );
        assert_eq!(
            args_of(&headset.anc_button_modes_command(AncButtonModes {
                off: true,
                anc: false,
                ambient: true,
            })),
            vec![
                TEST_DEVICE_FLAG,
                "-d",
                "f00b:a00c",
                "--anc-button-modes",
                "off,ambient"
            ]
        );
        assert_eq!(
            args_of(&headset.anc_button_modes_command(AncButtonModes::default())),
            vec![
                TEST_DEVICE_FLAG,
                "-d",
                "f00b:a00c",
                "--anc-button-modes",
                ""
            ]
        );
    }

    #[test]
    fn mock_records_power_and_bluetooth_writes() {
        let headset = mock::MockHeadset::available();
        let startup_mode = AncStartupMode::ModeAtPowerOff;
        let button_modes = AncButtonModes {
            off: true,
            anc: true,
            ambient: false,
        };

        headset.set_inactive_time(0).unwrap();
        headset.set_inactive_time(90).unwrap();
        headset.set_bt_when_powered_on(true).unwrap();
        headset.set_bt_when_powered_on(false).unwrap();
        headset.set_bt_call_volume(0).unwrap();
        headset.set_bt_call_volume(100).unwrap();
        headset.set_anc_startup_mode(startup_mode).unwrap();
        headset.set_anc_button_modes(button_modes).unwrap();
        headset
            .set_anc_button_modes(AncButtonModes::default())
            .unwrap();

        assert_eq!(*headset.inactive_time_calls.borrow(), vec![0, 90]);
        assert_eq!(
            *headset.bt_when_powered_on_calls.borrow(),
            vec![true, false]
        );
        assert_eq!(*headset.bt_call_volume_calls.borrow(), vec![0, 100]);
        assert_eq!(*headset.anc_startup_mode_calls.borrow(), vec![startup_mode]);
        assert_eq!(
            *headset.anc_button_modes_calls.borrow(),
            vec![button_modes, AncButtonModes::default()]
        );
    }

    #[test]
    fn new_write_commands_append_test_and_device_flags_first() {
        let device = DeviceId::new(0xf00b, 0xa00c);
        let headset = HeadsetControl::with_device(Mode::Test, Some(device));
        let band = ParametricBand {
            freq: 1000,
            gain: 0.0,
            q: 1.0,
            kind: crate::equalizer::ParametricKind::Peaking,
        };

        assert_eq!(
            args_of(&headset.equalizer_command(&[0.0, 0.5, -0.5])),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "-e", "0,0.5,-0.5"]
        );
        assert_eq!(
            args_of(&headset.parametric_equalizer_command(&[band])),
            vec![
                TEST_DEVICE_FLAG,
                "-d",
                "f00b:a00c",
                "--parametric-equalizer",
                "1000,0,1,peaking"
            ]
        );
        assert_eq!(
            args_of(&headset.volume_limiter_command(true)),
            vec![TEST_DEVICE_FLAG, "-d", "f00b:a00c", "--volume-limiter", "1"]
        );
    }

    #[test]
    fn mock_can_fail_power_and_bluetooth_writes() {
        let mut headset = mock::MockHeadset::available();
        headset.fail_set = true;
        let startup_mode = AncStartupMode::Ambient;
        let button_modes = AncButtonModes {
            off: false,
            anc: true,
            ambient: true,
        };

        assert_eq!(
            headset.set_inactive_time(15),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_bt_when_powered_on(true),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_bt_call_volume(50),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_anc_startup_mode(startup_mode),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_anc_button_modes(button_modes),
            Err(HeadsetError::CommandFailed(1))
        );

        assert_eq!(*headset.inactive_time_calls.borrow(), vec![15]);
        assert_eq!(*headset.bt_when_powered_on_calls.borrow(), vec![true]);
        assert_eq!(*headset.bt_call_volume_calls.borrow(), vec![50]);
        assert_eq!(*headset.anc_startup_mode_calls.borrow(), vec![startup_mode]);
        assert_eq!(*headset.anc_button_modes_calls.borrow(), vec![button_modes]);
    }

    #[test]
    fn mock_records_equalizer_volume_limiter_writes() {
        let headset = mock::MockHeadset::available();
        let band = ParametricBand {
            freq: 1000,
            gain: 2.0,
            q: 1.0,
            kind: crate::equalizer::ParametricKind::Peaking,
        };

        headset.set_equalizer(&[0.0, 2.0, -2.0]).unwrap();
        headset
            .set_parametric_equalizer(std::slice::from_ref(&band))
            .unwrap();
        headset.set_volume_limiter(true).unwrap();
        headset.set_volume_limiter(false).unwrap();

        assert_eq!(
            *headset.equalizer_calls.borrow(),
            vec![vec![0.0, 2.0, -2.0]]
        );
        assert_eq!(
            *headset.parametric_equalizer_calls.borrow(),
            vec![vec![band]]
        );
        assert_eq!(*headset.volume_limiter_calls.borrow(), vec![true, false]);
    }

    #[test]
    fn mock_failing_new_writes_still_record_calls() {
        let mut headset = mock::MockHeadset::available();
        headset.fail_set = true;
        let band = ParametricBand {
            freq: 1000,
            gain: 0.0,
            q: 1.0,
            kind: crate::equalizer::ParametricKind::Peaking,
        };

        assert_eq!(
            headset.set_equalizer(&[1.0]),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_parametric_equalizer(std::slice::from_ref(&band)),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(
            headset.set_volume_limiter(true),
            Err(HeadsetError::CommandFailed(1))
        );
        assert_eq!(*headset.equalizer_calls.borrow(), vec![vec![1.0]]);
        assert_eq!(
            *headset.parametric_equalizer_calls.borrow(),
            vec![vec![band]]
        );
        assert_eq!(*headset.volume_limiter_calls.borrow(), vec![true]);
    }

    #[test]
    fn parse_status_reads_equalizer_level_metadata_from_mock_document() {
        let json = r#"
        {
          "devices": [
            {
              "product": "Mock",
              "capabilities_str": ["equalizer"],
              "equalizer": {"bands": 10, "baseline": 0, "step": 0.5, "min": -12, "max": 12},
              "battery": {"status": "BATTERY_AVAILABLE", "level": 50}
            }
          ]
        }
        "#;
        let status = parse_status(json.as_bytes()).unwrap();
        assert_eq!(status.equalizer_info.unwrap().step, 0.5);
    }
}
