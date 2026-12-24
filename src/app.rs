//! Application state and the actions that mutate it.

use crate::cli::Mode;
use crate::config::{Config, default_presets};
use crate::eq_profiles::{EqProfile, validate_custom_profile, validate_parametric_profile};
use crate::equalizer::{EqualizerInfo, EqualizerMode, ParametricBand};
use crate::headset::{
    AncButtonModes, AncMode, AncStartupMode, BatteryState, DeviceId, Headset, HeadsetError,
    HeadsetStatus, NoiseFilter, Rgb, SIDETONE_MAX,
};
use crate::input::Action;
use serde::Deserializer;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

/// Assumed volume used only when neither the device nor the cache reports one.
pub const DEFAULT_VOLUME: u8 = 77;

/// Maximum idle time in minutes before the headset turns off (0 means never).
pub const INACTIVE_TIME_MAX: u8 = 90;

/// Maximum Bluetooth call volume accepted by HeadsetControl.
pub const BT_CALL_VOLUME_MAX: u8 = 100;

/// Maximum microphone volume accepted by HeadsetControl.
pub const MIC_VOLUME_MAX: u8 = 128;

/// Assumed microphone volume used only when the cache has no value.
pub const DEFAULT_MIC_VOLUME: u8 = 64;

/// Maximum microphone mute LED brightness accepted by HeadsetControl.
pub const MIC_MUTE_LED_MAX: u8 = 3;

/// Assumed microphone mute LED brightness used only when the cache has no value.
pub const DEFAULT_MIC_MUTE_LED_BRIGHTNESS: u8 = 1;

/// Locally remembered device values that cannot always be read back.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anc: Option<AncMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equalizer_preset: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lights_on: Option<bool>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_mic_volume"
    )]
    pub mic_volume: Option<u8>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_noise_filter"
    )]
    pub noise_filter: Option<NoiseFilter>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_bool"
    )]
    pub rotate_to_mute: Option<bool>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_mic_mute_led_brightness"
    )]
    pub mic_mute_led_brightness: Option<u8>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_rgb"
    )]
    pub light_color: Option<Rgb>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_bool"
    )]
    pub notification_sound: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_bool"
    )]
    pub voice_prompts: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_inactive_time"
    )]
    pub inactive_time: Option<u8>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_bool"
    )]
    pub bt_when_powered_on: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_bt_call_volume"
    )]
    pub bt_call_volume: Option<u8>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_anc_startup_mode"
    )]
    pub anc_startup_mode: Option<AncStartupMode>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_anc_button_modes"
    )]
    pub anc_button_modes: Option<AncButtonModes>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_bool"
    )]
    pub volume_limiter: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_equalizer_curve"
    )]
    pub equalizer_curve: Option<Vec<f64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_parametric_equalizer"
    )]
    pub parametric_equalizer: Option<Vec<ParametricBand>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_equalizer_mode"
    )]
    pub equalizer_mode: Option<EqualizerMode>,
}

/// Deserialize a value tolerantly; invalid values or types become `None`.
fn deserialize_tolerant<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: serde::de::DeserializeOwned,
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

fn deserialize_mic_volume<'de, D>(deserializer: D) -> Result<Option<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value: Option<u64> = deserialize_tolerant(deserializer)?;
    Ok(value.map(|value| value.min(u64::from(MIC_VOLUME_MAX)) as u8))
}

fn deserialize_noise_filter<'de, D>(deserializer: D) -> Result<Option<NoiseFilter>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value: Option<NoiseFilter> = deserialize_tolerant(deserializer)?;
    Ok(value)
}

fn deserialize_optional_bool<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = RawValue::deserialize(deserializer)?;
    Ok(match value {
        RawValue::Bool(value) => Some(value),
        _ => None,
    })
}

fn deserialize_mic_mute_led_brightness<'de, D>(deserializer: D) -> Result<Option<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value: Option<u64> = deserialize_tolerant(deserializer)?;
    Ok(value.map(|value| value.min(u64::from(MIC_MUTE_LED_MAX)) as u8))
}

/// Tolerantly deserialize an optional RGB color field.
///
/// A malformed color string or a value of the wrong type becomes `None`
/// instead of discarding the whole cache or device entry.
fn deserialize_optional_rgb<'de, D>(deserializer: D) -> Result<Option<Rgb>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<toml::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(toml::Value::String(text)) => Rgb::parse(&text),
        _ => None,
    })
}

/// Loose representation of a cached TOML value used to keep one malformed
/// field from discarding the rest of the cache.
enum RawValue {
    Bool(bool),
    Signed(i64),
    Unsigned(u64),
    Float(f64),
    Str(String),
    Seq(Vec<RawValue>),
    Other,
}

struct RawValueVisitor;

impl<'de> serde::de::Visitor<'de> for RawValueVisitor {
    type Value = RawValue;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("any cached value")
    }

    fn visit_bool<E>(self, value: bool) -> Result<RawValue, E> {
        Ok(RawValue::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<RawValue, E> {
        Ok(RawValue::Signed(value))
    }

    fn visit_u64<E>(self, value: u64) -> Result<RawValue, E> {
        Ok(RawValue::Unsigned(value))
    }

    fn visit_str<E>(self, value: &str) -> Result<RawValue, E> {
        Ok(RawValue::Str(value.to_string()))
    }

    fn visit_string<E>(self, value: String) -> Result<RawValue, E> {
        Ok(RawValue::Str(value))
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<RawValue, A::Error>
    where
        A: serde::de::SeqAccess<'de>,
    {
        let mut items = Vec::new();
        while let Some(item) = sequence.next_element::<RawValue>()? {
            items.push(item);
        }
        Ok(RawValue::Seq(items))
    }

    fn visit_map<A>(self, mut map: A) -> Result<RawValue, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        while map
            .next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?
            .is_some()
        {}
        Ok(RawValue::Other)
    }

    fn visit_f64<E>(self, value: f64) -> Result<RawValue, E> {
        Ok(RawValue::Float(value))
    }

    fn visit_char<E>(self, value: char) -> Result<RawValue, E> {
        Ok(RawValue::Str(value.to_string()))
    }

    fn visit_bytes<E>(self, _value: &[u8]) -> Result<RawValue, E> {
        Ok(RawValue::Other)
    }

    fn visit_unit<E>(self) -> Result<RawValue, E> {
        Ok(RawValue::Other)
    }

    fn visit_none<E>(self) -> Result<RawValue, E> {
        Ok(RawValue::Other)
    }

    fn visit_some<D>(self, deserializer: D) -> Result<RawValue, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        RawValue::deserialize(deserializer)
    }

    fn visit_newtype_struct<D>(self, deserializer: D) -> Result<RawValue, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        RawValue::deserialize(deserializer)
    }
}

impl<'de> Deserialize<'de> for RawValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(RawValueVisitor)
    }
}

fn clamped_u8(value: RawValue, max: u8) -> Option<u8> {
    match value {
        RawValue::Unsigned(number) => Some(number.min(u64::from(max)) as u8),
        RawValue::Signed(number) if number >= 0 => Some((number as u64).min(u64::from(max)) as u8),
        _ => None,
    }
}

fn deserialize_inactive_time<'de, D>(deserializer: D) -> Result<Option<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = RawValue::deserialize(deserializer)?;
    Ok(clamped_u8(value, INACTIVE_TIME_MAX))
}

fn deserialize_bt_call_volume<'de, D>(deserializer: D) -> Result<Option<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = RawValue::deserialize(deserializer)?;
    Ok(clamped_u8(value, BT_CALL_VOLUME_MAX))
}

fn deserialize_anc_startup_mode<'de, D>(deserializer: D) -> Result<Option<AncStartupMode>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = RawValue::deserialize(deserializer)?;
    Ok(clamped_u8(value, u8::MAX).and_then(AncStartupMode::from_index))
}

fn raw_value_to_json(value: RawValue) -> serde_json::Value {
    match value {
        RawValue::Bool(value) => serde_json::Value::Bool(value),
        RawValue::Signed(value) => serde_json::Value::from(value),
        RawValue::Unsigned(value) => serde_json::Value::from(value),
        RawValue::Float(value) => serde_json::Number::from_f64(value)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        RawValue::Str(value) => serde_json::Value::String(value),
        RawValue::Seq(items) => {
            serde_json::Value::Array(items.into_iter().map(raw_value_to_json).collect())
        }
        RawValue::Other => serde_json::Value::Null,
    }
}

fn deserialize_optional_equalizer_mode<'de, D>(
    deserializer: D,
) -> Result<Option<EqualizerMode>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = RawValue::deserialize(deserializer)?;
    Ok(match value {
        RawValue::Str(text) => text.parse::<EqualizerMode>().ok(),
        _ => None,
    })
}

fn deserialize_optional_equalizer_curve<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<f64>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = RawValue::deserialize(deserializer)?;
    let RawValue::Seq(items) = value else {
        return Ok(None);
    };

    let mut curve = Vec::with_capacity(items.len());
    for item in items {
        let gain = match item {
            RawValue::Signed(number) => number as f64,
            RawValue::Unsigned(number) => number as f64,
            RawValue::Float(number) => number,
            RawValue::Str(text) => match text.trim().parse::<f64>() {
                Ok(number) => number,
                Err(_) => return Ok(None),
            },
            _ => return Ok(None),
        };
        if !gain.is_finite() {
            return Ok(None);
        }
        curve.push(gain);
    }
    Ok(Some(curve))
}

fn deserialize_optional_parametric_equalizer<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<ParametricBand>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<toml::Value>::deserialize(deserializer)?;
    let Some(toml::Value::Array(entries)) = value else {
        return Ok(None);
    };

    let mut bands = Vec::with_capacity(entries.len());
    for entry in entries {
        let band: ParametricBand = match entry.try_into() {
            Ok(band) => band,
            Err(_) => return Ok(None),
        };
        if !band.gain.is_finite() || !band.q.is_finite() {
            return Ok(None);
        }
        bands.push(band);
    }
    Ok(Some(bands))
}

fn deserialize_anc_button_modes<'de, D>(deserializer: D) -> Result<Option<AncButtonModes>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = raw_value_to_json(RawValue::deserialize(deserializer)?);
    match value {
        serde_json::Value::Array(_) | serde_json::Value::String(_) => {
            serde_json::from_value::<AncButtonModes>(value)
                .map(Some)
                .map_err(|err| serde::de::Error::custom(err.to_string()))
        }
        _ => Ok(None),
    }
}

/// Canonical cache key for a device: `vid:pid` or `unknown` without USB IDs.
pub fn device_key(device: Option<DeviceId>) -> String {
    device
        .map(|device| device.to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Per-device cache persisted as `[devices."vid:pid"]` tables.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceStates {
    pub devices: BTreeMap<String, DeviceState>,
}

impl DeviceStates {
    /// Cached state for `device`, if any.
    pub fn get(&self, device: Option<DeviceId>) -> Option<&DeviceState> {
        self.devices.get(&device_key(device))
    }

    /// Mutable cached state for `device`, creating an empty entry when missing.
    pub fn entry(&mut self, device: Option<DeviceId>) -> &mut DeviceState {
        self.devices.entry(device_key(device)).or_default()
    }

    fn remove(&mut self, device: Option<DeviceId>) {
        self.devices.remove(&device_key(device));
    }
}

/// Quiet period after the last sidetone change before it is written.
pub const WRITE_DEBOUNCE: Duration = Duration::from_millis(60);

/// Maximum time a pending sidetone write may wait while keys keep arriving.
pub const WRITE_MAX_LATENCY: Duration = Duration::from_millis(200);

/// Pending sidetone write queue with debounce support.
///
/// Key presses update [`UiState::sidetone`] immediately through
/// [`apply_action`], while the device write waits until [`flush`] is called.
/// Only the final desired level is sent, and a change that returns to the
/// last written level is skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidetoneWriter {
    pending: Option<u8>,
    baseline: u8,
}

impl SidetoneWriter {
    pub fn new(initial: u8) -> Self {
        Self {
            pending: None,
            baseline: initial.min(SIDETONE_MAX),
        }
    }

    /// The level waiting to be written, if any.
    #[cfg(test)]
    pub fn pending(&self) -> Option<u8> {
        self.pending
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Remember a new desired level, replacing an earlier pending one.
    pub fn request(&mut self, level: u8) {
        self.pending = Some(level.min(SIDETONE_MAX));
    }

    /// Update the level the device is believed to have after a status read.
    pub fn sync_baseline(&mut self, level: u8) {
        self.baseline = level.min(SIDETONE_MAX);
    }

    /// Send the pending level to the device if it actually changed.
    ///
    /// Returns whether a write was attempted. Success clears `last_error`;
    /// failure records it.
    pub fn flush(&mut self, state: &mut UiState, headset: &dyn Headset) -> bool {
        let Some(level) = self.pending.take() else {
            return false;
        };

        if !state.has_sidetone || level == self.baseline {
            return false;
        }

        self.baseline = level;

        match headset.set_sidetone(level) {
            Ok(()) => state.last_error = None,
            Err(err) => state.last_error = Some(err.to_string()),
        }

        true
    }
}

/// Whether a pending write should be flushed now.
pub fn write_due(first_pending: Instant, last_change: Instant, now: Instant) -> bool {
    now.duration_since(last_change) >= WRITE_DEBOUNCE
        || now.duration_since(first_pending) >= WRITE_MAX_LATENCY
}

/// State rendered by the TUI.
#[derive(Debug, Clone, PartialEq)]
pub struct UiState {
    pub sidetone: u8,
    /// Battery percentage, or `None` when it cannot be read.
    pub battery: Option<i32>,
    pub battery_state: BatteryState,
    /// Estimated minutes until the battery is empty, when reported.
    pub time_to_empty_min: Option<u32>,
    /// Estimated minutes until the battery is full, when reported.
    pub time_to_full_min: Option<u32>,
    /// Battery voltage in millivolts, when reported.
    pub battery_voltage_mv: Option<u32>,
    pub device_name: String,
    /// USB vendor/product ID reported by HeadsetControl, when present.
    pub device_id: Option<DeviceId>,
    pub has_sidetone: bool,
    /// Whether the level shown was read from the device instead of remembered.
    pub sidetone_reported: bool,
    pub verbose_mode: bool,
    pub mode: Mode,
    /// Sidetone levels assigned to the fixed keys `1`-`5`.
    pub presets: [u8; 5],
    /// Capabilities reported by the current device.
    pub capabilities: Vec<String>,
    /// Whether the microphone is currently muted, when reported.
    pub mic_muted: Option<bool>,
    /// Whether the boom microphone is attached, when reported.
    pub mic_attached: Option<bool>,
    /// Chat-mix balance (0-128), when reported.
    pub chatmix: Option<u8>,
    /// Headset volume level reported by the device, when readable.
    pub reported_volume: Option<u8>,
    /// Equalizer preset names in device order.
    pub equalizer_presets: Vec<String>,
    /// Number of built-in equalizer presets, when reported separately.
    pub equalizer_presets_count: Option<u8>,
    /// Equalizer metadata reported by the device.
    pub equalizer_info: Option<EqualizerInfo>,
    /// Preset curves in the same order as `equalizer_presets`.
    pub equalizer_preset_curves: Vec<Vec<f64>>,
    /// Locally remembered volume, ANC and equalizer values.
    pub device_state: DeviceState,
    /// Locally remembered lights state (there is no status read for lights).
    pub lights_on: bool,
    /// Last failure reported by the headset backend, if any.
    pub last_error: Option<String>,
}

impl UiState {
    pub fn new(sidetone: u8, mode: Mode) -> Self {
        Self {
            sidetone: sidetone.min(SIDETONE_MAX),
            battery: None,
            battery_state: BatteryState::Unavailable,
            time_to_empty_min: None,
            time_to_full_min: None,
            battery_voltage_mv: None,
            device_name: String::new(),
            device_id: None,
            has_sidetone: true,
            sidetone_reported: false,
            verbose_mode: false,
            mode,
            presets: default_presets(),
            capabilities: Vec::new(),
            mic_muted: None,
            mic_attached: None,
            chatmix: None,
            reported_volume: None,
            equalizer_presets: Vec::new(),
            equalizer_presets_count: None,
            equalizer_info: None,
            equalizer_preset_curves: Vec::new(),
            device_state: DeviceState::default(),
            lights_on: false,
            last_error: None,
        }
    }

    /// Effective volume shown in the device modal.
    ///
    /// A status read wins over the locally remembered value; the neutral
    /// default is only used when neither is known.
    pub fn current_volume(&self) -> u8 {
        self.reported_volume
            .or(self.device_state.volume)
            .unwrap_or(DEFAULT_VOLUME)
            .min(SIDETONE_MAX)
    }

    /// Effective ANC mode shown in the device modal.
    pub fn current_anc(&self) -> AncMode {
        self.device_state.anc.unwrap_or_default()
    }

    /// Effective microphone volume shown in the device modal.
    pub fn current_mic_volume(&self) -> u8 {
        self.device_state
            .mic_volume
            .unwrap_or(DEFAULT_MIC_VOLUME)
            .min(MIC_VOLUME_MAX)
    }

    /// Effective noise filter shown in the device modal.
    pub fn current_noise_filter(&self) -> NoiseFilter {
        self.device_state.noise_filter.unwrap_or_default()
    }

    /// Effective rotate-to-mute setting shown in the device modal.
    pub fn current_rotate_to_mute(&self) -> bool {
        self.device_state.rotate_to_mute.unwrap_or(false)
    }

    /// Effective microphone mute LED brightness shown in the device modal.
    pub fn current_mic_mute_led_brightness(&self) -> u8 {
        self.device_state
            .mic_mute_led_brightness
            .unwrap_or(DEFAULT_MIC_MUTE_LED_BRIGHTNESS)
            .min(MIC_MUTE_LED_MAX)
    }
}

/// What the event loop should do after an action was applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Quit,
    OpenConfig,
    OpenDevice,
    OpenPicker,
    OpenHelp,
}

/// Copy a status (or its absence) into the UI state.
pub fn apply_status(state: &mut UiState, result: Result<HeadsetStatus, HeadsetError>) {
    match result {
        Ok(status) => {
            state.device_name = status.device_name;
            state.device_id = status.device_id;
            state.battery = Some(status.battery_level);
            state.battery_state = status.battery_state;
            state.time_to_empty_min = status.time_to_empty_min;
            state.time_to_full_min = status.time_to_full_min;
            state.battery_voltage_mv = status.battery_voltage_mv;
            state.has_sidetone = status.has_sidetone;
            state.sidetone_reported = status.sidetone_level.is_some();
            state.capabilities = status.capabilities;
            state.mic_muted = status.mic_muted;
            state.mic_attached = status.mic_attached;
            state.chatmix = status.chatmix;
            state.reported_volume = status.volume;
            state.equalizer_presets = status.equalizer_presets;
            state.equalizer_presets_count = status.equalizer_presets_count;
            state.equalizer_info = status.equalizer_info;
            state.equalizer_preset_curves = status.equalizer_preset_curves;

            // Only devices that can report the level update the gauge; on all
            // others the level last set through this app stays visible.
            if let Some(level) = status.sidetone_level {
                state.sidetone = level.min(SIDETONE_MAX);
            }
        }
        Err(_) => {
            state.device_id = None;
            state.battery = None;
            state.battery_state = BatteryState::Unavailable;
            state.time_to_empty_min = None;
            state.time_to_full_min = None;
            state.battery_voltage_mv = None;
            state.device_name = "Unknown Device".to_string();
            state.has_sidetone = false;
            state.sidetone_reported = false;
            state.capabilities.clear();
            state.mic_muted = None;
            state.mic_attached = None;
            state.chatmix = None;
            state.reported_volume = None;
            state.equalizer_presets.clear();
            state.equalizer_presets_count = None;
            state.equalizer_info = None;
            state.equalizer_preset_curves.clear();
        }
    }
}

/// Apply one key action and report what the event loop should do next.
///
/// The sidetone shown in the UI always follows the key press: the gauge is a
/// level selector, not a read-back of the device (HeadsetControl cannot read
/// sidetone on all devices). The device write is queued in `writer` so rapid
/// key repeats collapse into one write; the event loop flushes it later.
pub fn apply_action(action: Action, state: &mut UiState, writer: &mut SidetoneWriter) -> Outcome {
    match action {
        Action::DecBy1 => shift(state, writer, -1),
        Action::DecBy10 => shift(state, writer, -10),
        Action::IncBy1 => shift(state, writer, 1),
        Action::IncBy10 => shift(state, writer, 10),
        Action::SetFull => set_sidetone_level(state, writer, SIDETONE_MAX),
        Action::SetNone => set_sidetone_level(state, writer, 0),
        Action::SetPreset(index) => set_preset(state, writer, index),
        Action::ToggleVerbose => state.verbose_mode = !state.verbose_mode,
        Action::Config => return Outcome::OpenConfig,
        Action::Device => return Outcome::OpenDevice,
        Action::PickDevice => return Outcome::OpenPicker,
        Action::Help => return Outcome::OpenHelp,
        Action::Quit => return Outcome::Quit,
        Action::None => {}
    }

    Outcome::Continue
}

fn shift(state: &mut UiState, writer: &mut SidetoneWriter, delta: i16) {
    let level = (i16::from(state.sidetone) + delta).clamp(0, i16::from(SIDETONE_MAX)) as u8;
    set_sidetone_level(state, writer, level);
}

/// Apply preset `index` through the normal sidetone path.
///
/// Missing indices are ignored; stored values above the maximum are clamped.
fn set_preset(state: &mut UiState, writer: &mut SidetoneWriter, index: u8) {
    let Some(&preset) = state.presets.get(usize::from(index)) else {
        return;
    };

    set_sidetone_level(state, writer, preset.min(SIDETONE_MAX));
}

/// Adopt the parts of a saved configuration that are mirrored in [`UiState`].
pub fn apply_saved_config(state: &mut UiState, config: &Config) {
    state.presets = config.presets;
}

/// Set the sidetone level and update the gauge, queuing the device write.
///
/// Devices without sidetone support are left untouched: no write is queued
/// and the gauge keeps its previous value.
pub fn set_sidetone_level(state: &mut UiState, writer: &mut SidetoneWriter, level: u8) {
    let level = level.min(SIDETONE_MAX);

    if !state.has_sidetone || state.sidetone == level {
        return;
    }

    state.sidetone = level;
    // The displayed value now comes from this write, not a device read.
    state.sidetone_reported = false;
    writer.request(level);
}

/// Format a duration in minutes as a compact human readable string.
///
/// Examples: `0m`, `45m`, `2h 24m`.
pub fn format_minutes(minutes: u32) -> String {
    let hours = minutes / 60;
    let remainder = minutes % 60;

    if hours > 0 {
        format!("{hours}h {remainder}m")
    } else {
        format!("{remainder}m")
    }
}

/// Pick the level shown when the TUI starts.
///
/// A level reported by the device wins (it may have been changed elsewhere),
/// then the level this app set last, then the configured default.
pub fn initial_level(reported: Option<u8>, saved: Option<u8>, default: u8) -> u8 {
    reported.or(saved).unwrap_or(default).min(SIDETONE_MAX)
}

/// Read the sidetone level last saved by this app.
pub fn saved_level(path: &Path) -> Option<u8> {
    let text = std::fs::read_to_string(path).ok()?;
    let level = text.trim().parse::<u16>().ok()?;

    Some(level.min(u16::from(SIDETONE_MAX)) as u8)
}

/// Persist the sidetone level this app last set, creating its directory when
/// missing.
pub fn save_level(path: &Path, level: u8) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    std::fs::write(path, level.min(SIDETONE_MAX).to_string())
}

/// A sidetone adjustment requested from the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidetoneChange {
    Increase(u8),
    Decrease(u8),
    Set(u8),
}

/// Outcome of applying a [`SidetoneChange`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidetoneChangeOutcome {
    /// The device was written and the new level persisted.
    Changed(u8),
    /// The requested level equals the current one; nothing was written.
    Unchanged(u8),
    /// The device does not support sidetone; nothing was written.
    Unsupported,
}

/// Apply a relative or absolute sidetone change for the command line.
///
/// The current level follows the same precedence as [`initial_level`]: a level
/// reported by the device, then the saved level, then the configured default.
/// Devices without sidetone support are left untouched, and an unchanged level
/// exits without writing the device or touching the cache files.
pub fn change_sidetone(
    headset: &dyn Headset,
    change: SidetoneChange,
    config: &Config,
    level_path: &Path,
    state_path: &Path,
) -> io::Result<SidetoneChangeOutcome> {
    let status = headset
        .status()
        .map_err(|err| io::Error::other(err.to_string()))?;

    if !status.has_sidetone {
        return Ok(SidetoneChangeOutcome::Unsupported);
    }

    let saved = saved_level(level_path);
    let current = initial_level(status.sidetone_level, saved, config.default_sidetone);
    let next = apply_change(current, change);

    if next == current {
        return Ok(SidetoneChangeOutcome::Unchanged(current));
    }

    headset
        .set_sidetone(next)
        .map_err(|err| io::Error::other(err.to_string()))?;
    save_sidetone_state(level_path, state_path, next)?;

    Ok(SidetoneChangeOutcome::Changed(next))
}

/// Compute the new sidetone level for `change`, clamped to the valid range.
fn apply_change(current: u8, change: SidetoneChange) -> u8 {
    match change {
        SidetoneChange::Increase(steps) => current.saturating_add(steps).min(SIDETONE_MAX),
        SidetoneChange::Decrease(steps) => current.saturating_sub(steps),
        SidetoneChange::Set(level) => level.min(SIDETONE_MAX),
    }
}

/// Persist the sidetone level and whether sidetone is on (`level > 0`).
pub fn save_sidetone_state(level_path: &Path, state_path: &Path, level: u8) -> io::Result<()> {
    let level = level.min(SIDETONE_MAX);
    save_level(level_path, level)?;
    save_toggle_state(state_path, level > 0)
}

/// Read whether sidetone is currently toggled on.
pub fn toggle_state(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .map(|value| value.trim() == "on")
        .unwrap_or(false)
}

/// Toggle sidetone between off and `default_sidetone`.
///
/// Returns the new on/off state. A `default_sidetone` of 0 means "no default
/// configured", so nothing is changed and the previous state is returned.
pub fn toggle_sidetone(
    headset: &dyn Headset,
    default_sidetone: u8,
    state_path: &Path,
) -> io::Result<bool> {
    let was_on = toggle_state(state_path);

    if default_sidetone == 0 {
        return Ok(was_on);
    }

    // Never write to a device that cannot control sidetone (or whose status
    // cannot be read); the toggle state stays unchanged in that case.
    if !matches!(headset.status(), Ok(status) if status.has_sidetone) {
        return Ok(was_on);
    }

    let level = if was_on {
        0
    } else {
        default_sidetone.min(SIDETONE_MAX)
    };
    headset
        .set_sidetone(level)
        .map_err(|err| io::Error::other(err.to_string()))?;

    let now_on = level > 0;
    save_toggle_state(state_path, now_on)?;
    Ok(now_on)
}

/// Persist the toggle state, creating its directory when missing.
pub fn save_toggle_state(path: &Path, on: bool) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    std::fs::write(path, if on { "on" } else { "off" })
}

/// Read the legacy locally remembered lights state; a missing or invalid file is off.
///
/// The legacy `headset-tui-lights-state` file is only read as a fallback for
/// existing caches and is no longer written.
pub fn lights_state(path: &Path) -> bool {
    toggle_state(path)
}

/// Merge the legacy lights state into the active device's cache entry.
///
/// When the active device has no `lights_on` value yet but the legacy file
/// exists, its value is copied into `states` so the next successful cache save
/// persists it in the per-device format. Returns the effective lights state.
pub fn apply_legacy_lights(
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    legacy_path: &Path,
) -> bool {
    let state = states.entry(device);

    if state.lights_on.is_none() && legacy_path.exists() {
        state.lights_on = Some(lights_state(legacy_path));
    }

    state.lights_on.unwrap_or(false)
}

/// Write the lights state from the device modal and persist it on success.
///
/// On a backend failure the cache file is left untouched. The returned error
/// text is suitable for the modal message and `last_error`.
pub fn write_lights(
    headset: &dyn Headset,
    on: bool,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset.set_lights(on).map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).lights_on = Some(on);
    commit_device_states(path, states, device, previous)
}

fn sanitize_device_state(state: &mut DeviceState) {
    if let Some(volume) = state.volume {
        state.volume = Some(volume.min(SIDETONE_MAX));
    }
    if let Some(mic_volume) = state.mic_volume {
        state.mic_volume = Some(mic_volume.min(MIC_VOLUME_MAX));
    }
    if let Some(brightness) = state.mic_mute_led_brightness {
        state.mic_mute_led_brightness = Some(brightness.min(MIC_MUTE_LED_MAX));
    }
    if let Some(inactive_time) = state.inactive_time {
        state.inactive_time = Some(inactive_time.min(INACTIVE_TIME_MAX));
    }
    if let Some(bt_call_volume) = state.bt_call_volume {
        state.bt_call_volume = Some(bt_call_volume.min(BT_CALL_VOLUME_MAX));
    }
    if state.equalizer_mode.is_none() {
        state.equalizer_mode = Some(if state.equalizer_curve.is_some() {
            EqualizerMode::Custom
        } else if state.parametric_equalizer.is_some() {
            EqualizerMode::Parametric
        } else {
            EqualizerMode::Preset
        });
    }
}

/// Read the per-device cache.
///
/// Both the current `[devices."vid:pid"]` format and the old flat
/// `volume`/`anc`/`equalizer_preset` format are accepted. A flat file is
/// migrated into `active_device`'s entry at load time. Missing or corrupt
/// files yield an empty cache. Out-of-range volumes and microphone values are
/// clamped; invalid fields are ignored per field.
#[allow(dead_code)]
pub fn load_device_states(path: &Path, active_device: Option<DeviceId>) -> DeviceStates {
    load_device_states_migrating(path, active_device).0
}

/// Read the per-device cache and report whether a legacy flat file was
/// migrated into the active device's entry.
///
/// The boolean is `true` only when an existing flat file contained non-default
/// data that was converted to the per-device format in memory. Callers that
/// can write the cache should persist it immediately so later loads do not
/// migrate the old values into a different device.
pub fn load_device_states_migrating(
    path: &Path,
    active_device: Option<DeviceId>,
) -> (DeviceStates, bool) {
    let empty = || (DeviceStates::default(), false);
    let Ok(text) = std::fs::read_to_string(path) else {
        return empty();
    };
    let Ok(value) = toml::from_str::<toml::Value>(&text) else {
        return empty();
    };
    let Some(table) = value.as_table() else {
        return empty();
    };

    if table.contains_key("devices") {
        let Ok(mut states) = toml::from_str::<DeviceStates>(&text) else {
            return empty();
        };
        for state in states.devices.values_mut() {
            sanitize_device_state(state);
        }
        return (states, false);
    }

    let Ok(mut state) = toml::from_str::<DeviceState>(&text) else {
        return empty();
    };
    if state == DeviceState::default() {
        return empty();
    }
    sanitize_device_state(&mut state);

    let mut states = DeviceStates::default();
    states.devices.insert(device_key(active_device), state);
    (states, true)
}

/// Persist the per-device cache, creating its directory when missing.
pub fn save_device_states(path: &Path, states: &DeviceStates) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let content = toml::to_string(states).map_err(io::Error::other)?;

    std::fs::write(path, content)
}

/// Persist `states` after a device write, restoring the previous device entry
/// when the cache cannot be written.
fn commit_device_states(
    path: &Path,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    previous: Option<DeviceState>,
) -> Result<(), String> {
    match save_device_states(path, states) {
        Ok(()) => Ok(()),
        Err(err) => {
            match previous {
                Some(previous) => {
                    states.devices.insert(device_key(device), previous);
                }
                None => states.remove(device),
            }
            Err(format!("could not save device state: {err}"))
        }
    }
}

/// Write a volume level from the device modal and persist it on success.
pub fn write_volume(
    headset: &dyn Headset,
    level: u8,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    let level = level.min(SIDETONE_MAX);
    headset.set_volume(level).map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).volume = Some(level);
    commit_device_states(path, states, device, previous)
}

/// Write a microphone volume level from the device modal and persist it on
/// success.
pub fn write_mic_volume(
    headset: &dyn Headset,
    level: u8,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    let level = level.min(MIC_VOLUME_MAX);
    headset
        .set_mic_volume(level)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).mic_volume = Some(level);
    commit_device_states(path, states, device, previous)
}

/// Write a microphone noise filter from the device modal and persist it on
/// success.
pub fn write_noise_filter(
    headset: &dyn Headset,
    filter: NoiseFilter,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_noise_filter(filter)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).noise_filter = Some(filter);
    commit_device_states(path, states, device, previous)
}

/// Write the rotate-to-mute setting from the device modal and persist it on
/// success.
pub fn write_rotate_to_mute(
    headset: &dyn Headset,
    on: bool,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_rotate_to_mute(on)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).rotate_to_mute = Some(on);
    commit_device_states(path, states, device, previous)
}

/// Write the microphone mute LED brightness from the device modal and persist
/// it on success.
pub fn write_mic_mute_led_brightness(
    headset: &dyn Headset,
    brightness: u8,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    let brightness = brightness.min(MIC_MUTE_LED_MAX);
    headset
        .set_mic_mute_led_brightness(brightness)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).mic_mute_led_brightness = Some(brightness);
    commit_device_states(path, states, device, previous)
}

/// Write an ANC mode from the device modal and persist it on success.
pub fn write_anc(
    headset: &dyn Headset,
    mode: AncMode,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset.set_anc(mode).map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).anc = Some(mode);
    commit_device_states(path, states, device, previous)
}

/// Write an equalizer preset index from the device modal and persist it on
/// success.
pub fn write_equalizer_preset(
    headset: &dyn Headset,
    preset: u8,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_equalizer_preset(preset)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    let entry = states.entry(device);
    entry.equalizer_preset = Some(preset);
    entry.equalizer_mode = Some(EqualizerMode::Preset);
    commit_device_states(path, states, device, previous)
}

/// Write the volume limiter state from the device modal and persist it on
/// success.
pub fn write_volume_limiter(
    headset: &dyn Headset,
    on: bool,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_volume_limiter(on)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).volume_limiter = Some(on);
    commit_device_states(path, states, device, previous)
}

/// Write a custom equalizer curve from the device modal and persist it on
/// success. The stored draft is replaced and the active mode becomes custom.
pub fn write_equalizer_curve(
    headset: &dyn Headset,
    bands: &[f64],
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_equalizer(bands)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    let entry = states.entry(device);
    entry.equalizer_curve = Some(bands.to_vec());
    entry.equalizer_mode = Some(EqualizerMode::Custom);
    commit_device_states(path, states, device, previous)
}

/// Write a parametric equalizer configuration from the device modal and
/// persist it on success. The stored draft is replaced and the active mode
/// becomes parametric.
pub fn write_parametric_equalizer(
    headset: &dyn Headset,
    bands: &[ParametricBand],
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_parametric_equalizer(bands)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    let entry = states.entry(device);
    entry.parametric_equalizer = Some(bands.to_vec());
    entry.equalizer_mode = Some(EqualizerMode::Parametric);
    commit_device_states(path, states, device, previous)
}

/// Summary of a saved equalizer profile that was applied to a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppliedEqProfile {
    pub kind: &'static str,
    pub bands: usize,
}

/// Validate and write a saved equalizer profile, updating the per-device cache.
///
/// Custom profiles require the `equalizer` capability and reported equalizer
/// metadata, and are snapped/clamped to the device range before writing;
/// parametric profiles require the `parametric equalizer` capability and use
/// the reported gain limits when available. The write goes through
/// [`write_equalizer_curve`] or [`write_parametric_equalizer`], so the cached
/// curve/bands and `equalizer_mode` update only after a successful headset
/// write and are rolled back when saving the cache fails.
pub fn apply_equalizer_profile(
    headset: &dyn Headset,
    name: &str,
    profile: &EqProfile,
    status: &HeadsetStatus,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<AppliedEqProfile, String> {
    match profile {
        EqProfile::Custom(_) => {
            if !status.has_capability("equalizer") {
                return Err(format!(
                    "Profile \"{name}\": device does not support the \"equalizer\" capability"
                ));
            }
            let info = status.equalizer_info.as_ref().ok_or_else(|| {
                format!("Profile \"{name}\": device does not report equalizer information")
            })?;
            let curve = validate_custom_profile(name, profile, info)?;
            write_equalizer_curve(headset, &curve, states, device, path)?;
            Ok(AppliedEqProfile {
                kind: profile.kind_label(),
                bands: curve.len(),
            })
        }
        EqProfile::Parametric(_) => {
            if !status.has_capability("parametric equalizer") {
                return Err(format!(
                    "Profile \"{name}\": device does not support the \"parametric equalizer\" capability"
                ));
            }
            let bands = validate_parametric_profile(name, profile, status.equalizer_info.as_ref())?;
            write_parametric_equalizer(headset, &bands, states, device, path)?;
            Ok(AppliedEqProfile {
                kind: profile.kind_label(),
                bands: bands.len(),
            })
        }
    }
}

/// Write a light color from the device modal and persist it on success.
///
/// HeadsetControl turns the lights on when a color is written (and the color
/// wins over `-l`), so a successful write also records `lights_on = true`.
pub fn write_light_color(
    headset: &dyn Headset,
    color: Rgb,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_light_color(color)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    let entry = states.entry(device);
    entry.light_color = Some(color);
    entry.lights_on = Some(true);
    commit_device_states(path, states, device, previous)
}

/// Write the notification sound setting from the device modal and persist it
/// on success.
pub fn write_notification_sound(
    headset: &dyn Headset,
    on: bool,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_notification_sound(on)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).notification_sound = Some(on);
    commit_device_states(path, states, device, previous)
}

/// Write the voice prompt setting from the device modal and persist it on
/// success.
pub fn write_voice_prompts(
    headset: &dyn Headset,
    on: bool,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_voice_prompts(on)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).voice_prompts = Some(on);
    commit_device_states(path, states, device, previous)
}

/// Write the idle power-off time from the device modal and persist it on
/// success, clamping it to the supported range.
pub fn write_inactive_time(
    headset: &dyn Headset,
    minutes: u8,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    let minutes = minutes.min(INACTIVE_TIME_MAX);
    headset
        .set_inactive_time(minutes)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).inactive_time = Some(minutes);
    commit_device_states(path, states, device, previous)
}

/// Write the Bluetooth-when-powered-on flag from the device modal and persist
/// it on success.
pub fn write_bt_when_powered_on(
    headset: &dyn Headset,
    on: bool,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_bt_when_powered_on(on)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).bt_when_powered_on = Some(on);
    commit_device_states(path, states, device, previous)
}

/// Write the Bluetooth call volume from the device modal and persist it on
/// success, clamping it to the supported range.
pub fn write_bt_call_volume(
    headset: &dyn Headset,
    level: u8,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    let level = level.min(BT_CALL_VOLUME_MAX);
    headset
        .set_bt_call_volume(level)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).bt_call_volume = Some(level);
    commit_device_states(path, states, device, previous)
}

/// Write the ANC startup mode from the device modal and persist it on success.
pub fn write_anc_startup_mode(
    headset: &dyn Headset,
    mode: AncStartupMode,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_anc_startup_mode(mode)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).anc_startup_mode = Some(mode);
    commit_device_states(path, states, device, previous)
}

/// Write the ANC button modes from the device modal and persist them on
/// success. The modal blocks saving an empty selection before calling this.
pub fn write_anc_button_modes(
    headset: &dyn Headset,
    modes: AncButtonModes,
    states: &mut DeviceStates,
    device: Option<DeviceId>,
    path: &Path,
) -> Result<(), String> {
    headset
        .set_anc_button_modes(modes)
        .map_err(|err| err.to_string())?;

    let previous = states.get(device).cloned();
    states.entry(device).anc_button_modes = Some(modes);
    commit_device_states(path, states, device, previous)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::equalizer::ParametricKind;
    use crate::headset::mock::MockHeadset;
    use tempfile::TempDir;

    fn temp_dir() -> TempDir {
        tempfile::tempdir().expect("create temp dir")
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).expect("read state file")
    }

    fn status(has_sidetone: bool) -> HeadsetStatus {
        HeadsetStatus {
            device_name: "HyperX Cloud".to_string(),
            device_id: None,
            battery_level: 73,
            battery_state: BatteryState::Good,
            time_to_empty_min: None,
            time_to_full_min: None,
            battery_voltage_mv: None,
            has_sidetone,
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
    }

    fn status_with_sidetone(level: u8) -> HeadsetStatus {
        HeadsetStatus {
            sidetone_level: Some(level),
            ..status(true)
        }
    }

    fn status_with_capabilities(
        capabilities: &[&str],
        info: Option<EqualizerInfo>,
    ) -> HeadsetStatus {
        HeadsetStatus {
            device_id: Some(DeviceId::new(0xf00b, 0xa00c)),
            capabilities: capabilities
                .iter()
                .map(|capability| (*capability).to_string())
                .collect(),
            equalizer_info: info,
            ..status(false)
        }
    }

    fn status_with_equalizer(info: Option<EqualizerInfo>) -> HeadsetStatus {
        status_with_capabilities(&["equalizer", "parametric equalizer"], info)
    }

    fn parametric_band(freq: u16, gain: f64, q: f64, kind: ParametricKind) -> ParametricBand {
        ParametricBand {
            freq,
            gain,
            q,
            kind,
        }
    }

    fn ui_state(sidetone: u8) -> UiState {
        UiState::new(sidetone, Mode::Normal)
    }

    fn config_with_default(default_sidetone: u8) -> Config {
        Config {
            default_sidetone,
            ..Config::default()
        }
    }

    /// Apply one action and flush immediately, matching the old synchronous
    /// behaviour for single-action tests.
    fn apply_action(action: Action, state: &mut UiState, headset: &dyn Headset) -> Outcome {
        let mut writer = SidetoneWriter::new(state.sidetone);
        let outcome = super::apply_action(action, state, &mut writer);
        writer.flush(state, headset);
        outcome
    }

    // -- UiState::new ------------------------------------------------------

    #[test]
    fn new_state_has_expected_defaults() {
        let state = UiState::new(37, Mode::Normal);

        assert_eq!(state.sidetone, 37);
        assert_eq!(state.battery, None);
        assert_eq!(state.battery_state, BatteryState::Unavailable);
        assert_eq!(state.time_to_empty_min, None);
        assert_eq!(state.time_to_full_min, None);
        assert_eq!(state.battery_voltage_mv, None);
        assert_eq!(state.device_id, None);
        assert_eq!(state.device_name, "");
        assert!(state.has_sidetone);
        assert!(!state.sidetone_reported);
        assert!(!state.verbose_mode);
        assert_eq!(state.mode, Mode::Normal);
        assert_eq!(state.presets, [0, 32, 64, 96, 128]);
        assert!(state.capabilities.is_empty());
        assert_eq!(state.mic_muted, None);
        assert_eq!(state.mic_attached, None);
        assert_eq!(state.chatmix, None);
        assert_eq!(state.reported_volume, None);
        assert!(state.equalizer_presets.is_empty());
        assert_eq!(state.equalizer_presets_count, None);
        assert_eq!(state.equalizer_info, None);
        assert!(state.equalizer_preset_curves.is_empty());
        assert_eq!(state.device_state, DeviceState::default());
        assert!(!state.lights_on);
        assert_eq!(state.last_error, None);
    }

    #[test]
    fn new_state_clamps_sidetone_above_max() {
        assert_eq!(UiState::new(200, Mode::Normal).sidetone, SIDETONE_MAX);
        assert_eq!(UiState::new(129, Mode::Normal).sidetone, SIDETONE_MAX);
    }

    #[test]
    fn new_state_keeps_levels_at_or_below_max() {
        assert_eq!(UiState::new(128, Mode::Normal).sidetone, 128);
        assert_eq!(UiState::new(64, Mode::Normal).sidetone, 64);
        assert_eq!(UiState::new(0, Mode::Normal).sidetone, 0);
    }

    #[test]
    fn new_state_stores_mode() {
        assert_eq!(UiState::new(10, Mode::Test).mode, Mode::Test);
    }

    // -- apply_status ------------------------------------------------------

    #[test]
    fn apply_status_copies_device_name() {
        let mut state = ui_state(10);

        apply_status(&mut state, Ok(status(true)));

        assert_eq!(state.device_name, "HyperX Cloud");
    }

    #[test]
    fn apply_status_copies_battery_level_and_state() {
        let mut state = ui_state(10);

        apply_status(&mut state, Ok(status(true)));

        assert_eq!(state.battery, Some(73));
        assert_eq!(state.battery_state, BatteryState::Good);
    }

    #[test]
    fn apply_status_copies_battery_time_estimates() {
        let mut state = ui_state(10);
        let mut status = status(true);
        status.time_to_empty_min = Some(144);
        status.time_to_full_min = Some(302);

        apply_status(&mut state, Ok(status));

        assert_eq!(state.time_to_empty_min, Some(144));
        assert_eq!(state.time_to_full_min, Some(302));
    }

    #[test]
    fn apply_status_copies_missing_battery_time_estimates_as_none() {
        let mut state = ui_state(10);
        state.time_to_empty_min = Some(144);
        state.time_to_full_min = Some(302);

        apply_status(&mut state, Ok(status(true)));

        assert_eq!(state.time_to_empty_min, None);
        assert_eq!(state.time_to_full_min, None);
    }

    #[test]
    fn apply_status_copies_device_id_and_battery_voltage() {
        let mut state = ui_state(10);
        let mut status = status(true);
        status.device_id = Some(DeviceId::new(0xf00b, 0xa00c));
        status.battery_voltage_mv = Some(3650);

        apply_status(&mut state, Ok(status));

        assert_eq!(state.device_id, Some(DeviceId::new(0xf00b, 0xa00c)));
        assert_eq!(state.battery_voltage_mv, Some(3650));
    }

    #[test]
    fn apply_status_replaces_missing_device_id_and_voltage_with_none() {
        let mut state = ui_state(10);
        let mut device_status = status(true);
        device_status.device_id = Some(DeviceId::new(0xf00b, 0xa00c));
        device_status.battery_voltage_mv = Some(3650);
        apply_status(&mut state, Ok(device_status));

        apply_status(&mut state, Ok(status(true)));

        assert_eq!(state.device_id, None);
        assert_eq!(state.battery_voltage_mv, None);
    }

    #[test]
    fn apply_status_error_clears_device_id_and_battery_voltage() {
        let mut state = ui_state(10);
        let mut status = status(true);
        status.device_id = Some(DeviceId::new(0xf00b, 0xa00c));
        status.battery_voltage_mv = Some(3650);
        apply_status(&mut state, Ok(status));

        apply_status(&mut state, Err(HeadsetError::NoDevice));

        assert_eq!(state.device_id, None);
        assert_eq!(state.battery_voltage_mv, None);
    }

    #[test]
    fn apply_status_error_clears_battery_time_estimates() {
        let mut state = ui_state(10);
        let mut status = status(true);
        status.time_to_empty_min = Some(144);
        status.time_to_full_min = Some(302);
        apply_status(&mut state, Ok(status));

        apply_status(&mut state, Err(HeadsetError::NoDevice));

        assert_eq!(state.time_to_empty_min, None);
        assert_eq!(state.time_to_full_min, None);
    }

    #[test]
    fn apply_status_copies_sidetone_capability_true() {
        let mut state = ui_state(10);

        apply_status(&mut state, Ok(status(true)));

        assert!(state.has_sidetone);
    }

    #[test]
    fn apply_status_copies_sidetone_capability_false() {
        let mut state = ui_state(10);

        apply_status(&mut state, Ok(status(false)));

        assert!(!state.has_sidetone);
    }

    #[test]
    fn apply_status_uses_a_level_reported_by_the_device() {
        let mut state = ui_state(10);

        apply_status(&mut state, Ok(status_with_sidetone(72)));

        assert_eq!(state.sidetone, 72);
        assert!(state.sidetone_reported);
    }

    #[test]
    fn apply_status_keeps_the_local_level_when_the_device_cannot_report_it() {
        let mut state = ui_state(10);

        apply_status(&mut state, Ok(status(true)));

        assert_eq!(state.sidetone, 10);
        assert!(!state.sidetone_reported);
    }

    #[test]
    fn apply_status_clamps_a_reported_level() {
        let mut state = ui_state(10);

        apply_status(&mut state, Ok(status_with_sidetone(200)));

        assert_eq!(state.sidetone, SIDETONE_MAX);
    }

    #[test]
    fn apply_status_error_reports_unknown_device() {
        let mut state = ui_state(10);

        apply_status(&mut state, Err(HeadsetError::NoDevice));

        assert_eq!(state.device_name, "Unknown Device");
    }

    #[test]
    fn apply_status_error_clears_battery() {
        let mut state = ui_state(10);

        apply_status(&mut state, Err(HeadsetError::NoDevice));

        assert_eq!(state.battery, None);
        assert_eq!(state.battery_state, BatteryState::Unavailable);
    }

    #[test]
    fn apply_status_error_disables_sidetone() {
        let mut state = ui_state(10);

        apply_status(&mut state, Err(HeadsetError::CommandFailed(1)));

        assert!(!state.has_sidetone);
    }

    #[test]
    fn apply_status_error_keeps_sidetone_level_and_mode() {
        let mut state = UiState::new(55, Mode::Test);

        apply_status(&mut state, Err(HeadsetError::Parse("oops".to_string())));

        assert_eq!(state.sidetone, 55);
        assert_eq!(state.mode, Mode::Test);
    }

    #[test]
    fn apply_status_success_after_error_recovers() {
        let mut state = ui_state(10);
        apply_status(&mut state, Err(HeadsetError::NoDevice));

        apply_status(&mut state, Ok(status(true)));

        assert_eq!(state.device_name, "HyperX Cloud");
        assert_eq!(state.battery, Some(73));
        assert_eq!(state.battery_state, BatteryState::Good);
        assert!(state.has_sidetone);
    }

    #[test]
    fn apply_status_error_after_success_clears_fields() {
        let mut state = ui_state(10);
        apply_status(&mut state, Ok(status(true)));

        apply_status(
            &mut state,
            Err(HeadsetError::Unavailable("gone".to_string())),
        );

        assert_eq!(state.battery, None);
        assert_eq!(state.battery_state, BatteryState::Unavailable);
        assert_eq!(state.device_name, "Unknown Device");
        assert!(!state.has_sidetone);
    }

    #[test]
    fn apply_status_copies_device_capabilities_and_readings() {
        let mut state = ui_state(10);
        let mut status = status(true);
        status.capabilities = vec!["lights".to_string(), "chatmix".to_string()];
        status.mic_muted = Some(true);
        status.mic_attached = Some(false);
        status.chatmix = Some(64);

        apply_status(&mut state, Ok(status));

        assert_eq!(state.capabilities, vec!["lights", "chatmix"]);
        assert!(
            state
                .capabilities
                .iter()
                .any(|capability| capability == "lights")
        );
        assert!(
            !state
                .capabilities
                .iter()
                .any(|capability| capability == "anc")
        );
        assert_eq!(state.mic_muted, Some(true));
        assert_eq!(state.mic_attached, Some(false));
        assert_eq!(state.chatmix, Some(64));
    }

    #[test]
    fn apply_status_error_clears_device_capabilities_and_readings() {
        let mut state = ui_state(10);
        let mut status = status(true);
        status.capabilities = vec!["lights".to_string(), "chatmix".to_string()];
        status.mic_muted = Some(true);
        status.mic_attached = Some(true);
        status.chatmix = Some(64);
        apply_status(&mut state, Ok(status));

        apply_status(&mut state, Err(HeadsetError::NoDevice));

        assert!(state.capabilities.is_empty());
        assert_eq!(state.mic_muted, None);
        assert_eq!(state.mic_attached, None);
        assert_eq!(state.chatmix, None);
    }

    #[test]
    fn apply_status_keeps_the_locally_remembered_lights_state() {
        let mut state = ui_state(10);
        state.lights_on = true;

        apply_status(&mut state, Ok(status(true)));

        // Status responses have no lights reading, so the local state survives
        // the periodic refresh after a successful modal write.
        assert!(state.lights_on);
    }

    #[test]
    fn apply_status_copies_volume_and_equalizer_readings() {
        let mut state = ui_state(10);
        let mut status = status(true);
        status.volume = Some(55);
        status.equalizer_presets = vec!["flat".to_string(), "bass".to_string()];
        status.equalizer_presets_count = Some(2);

        apply_status(&mut state, Ok(status));

        assert_eq!(state.reported_volume, Some(55));
        assert_eq!(state.equalizer_presets, vec!["flat", "bass"]);
        assert_eq!(state.equalizer_presets_count, Some(2));
        assert_eq!(state.current_volume(), 55);
    }

    #[test]
    fn apply_status_copies_and_clears_equalizer_metadata_and_curves() {
        let mut state = ui_state(10);
        let mut status = status(true);
        status.equalizer_info = Some(crate::equalizer::EqualizerInfo {
            bands: 3,
            baseline: 0.0,
            step: 0.5,
            min: -12.0,
            max: 12.0,
        });
        status.equalizer_preset_curves = vec![vec![0.0, 2.0, -2.0]];

        apply_status(&mut state, Ok(status));
        assert_eq!(
            state.equalizer_info,
            Some(crate::equalizer::EqualizerInfo {
                bands: 3,
                baseline: 0.0,
                step: 0.5,
                min: -12.0,
                max: 12.0,
            })
        );
        assert_eq!(state.equalizer_preset_curves, vec![vec![0.0, 2.0, -2.0]]);

        apply_status(&mut state, Err(HeadsetError::NoDevice));
        assert_eq!(state.equalizer_info, None);
        assert!(state.equalizer_preset_curves.is_empty());
    }

    #[test]
    fn apply_status_error_clears_readings_but_keeps_local_device_state() {
        let mut state = ui_state(10);
        state.device_state = DeviceState {
            volume: Some(40),
            anc: Some(AncMode::Ambient),
            equalizer_preset: Some(2),
            ..DeviceState::default()
        };
        let mut status = status(true);
        status.volume = Some(55);
        status.equalizer_presets = vec!["flat".to_string()];
        status.equalizer_presets_count = Some(1);
        apply_status(&mut state, Ok(status));

        apply_status(&mut state, Err(HeadsetError::NoDevice));

        assert_eq!(state.reported_volume, None);
        assert!(state.equalizer_presets.is_empty());
        assert_eq!(state.equalizer_presets_count, None);
        assert_eq!(state.current_volume(), 40);
        assert_eq!(state.current_anc(), AncMode::Ambient);
        assert_eq!(state.device_state.equalizer_preset, Some(2));
    }

    #[test]
    fn current_volume_prefers_the_status_read_then_the_local_cache() {
        let mut state = ui_state(10);
        assert_eq!(state.current_volume(), DEFAULT_VOLUME);

        state.device_state.volume = Some(30);
        assert_eq!(state.current_volume(), 30);

        state.reported_volume = Some(80);
        assert_eq!(state.current_volume(), 80);
    }

    #[test]
    fn apply_status_without_readings_leaves_them_unknown() {
        let mut state = ui_state(10);
        state.mic_muted = Some(true);
        state.mic_attached = Some(true);
        state.chatmix = Some(64);

        apply_status(&mut state, Ok(status(true)));

        assert_eq!(state.mic_muted, None);
        assert_eq!(state.mic_attached, None);
        assert_eq!(state.chatmix, None);
    }

    // -- lights state ------------------------------------------------------

    #[test]
    fn lights_state_missing_file_is_off() {
        let dir = temp_dir();

        assert!(!lights_state(&dir.path().join("missing")));
    }

    #[test]
    fn lights_state_reads_on_and_off() {
        let dir = temp_dir();
        let path = dir.path().join("lights");

        std::fs::write(&path, "on").unwrap();
        assert!(lights_state(&path));

        std::fs::write(&path, "off").unwrap();
        assert!(!lights_state(&path));
    }

    #[test]
    fn write_lights_calls_the_backend_and_persists_in_per_device_cache() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();

        write_lights(&headset, true, &mut states, device, &path).unwrap();

        assert_eq!(*headset.lights_calls.borrow(), vec![true]);
        assert_eq!(states.get(device).unwrap().lights_on, Some(true));
        let cached = load_device_states(&path, device);
        assert_eq!(cached.get(device).unwrap().lights_on, Some(true));
    }

    #[test]
    fn write_lights_backend_failure_leaves_the_cache_unchanged() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).lights_on = Some(false);
        save_device_states(&path, &states).unwrap();
        let before = read(&path);
        let mut headset = MockHeadset::available();
        headset.fail_set = true;

        let error = write_lights(&headset, true, &mut states, device, &path).unwrap_err();

        assert!(error.contains("headsetcontrol exited with status 1"));
        assert_eq!(*headset.lights_calls.borrow(), vec![true]);
        assert_eq!(states.get(device).unwrap().lights_on, Some(false));
        assert_eq!(read(&path), before);
    }

    #[test]
    fn write_lights_missing_cache_is_not_created_on_failure() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let mut states = DeviceStates::default();

        assert!(write_lights(&headset, true, &mut states, device, &path).is_err());
        assert!(!path.exists());
        assert!(states.devices.is_empty());
    }

    #[test]
    fn legacy_lights_file_is_used_as_fallback_and_persisted_on_next_save() {
        let dir = temp_dir();
        let legacy = dir.path().join("headset-tui-lights-state");
        std::fs::write(&legacy, "on").unwrap();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();

        assert!(apply_legacy_lights(&mut states, device, &legacy));
        assert_eq!(states.get(device).unwrap().lights_on, Some(true));

        save_device_states(&path, &states).unwrap();
        let reloaded = load_device_states(&path, device);
        assert_eq!(reloaded.get(device).unwrap().lights_on, Some(true));
        // The legacy file is only read, never rewritten.
        assert_eq!(read(&legacy), "on");
    }

    #[test]
    fn legacy_lights_fallback_prefers_the_per_device_value() {
        let dir = temp_dir();
        let legacy = dir.path().join("headset-tui-lights-state");
        std::fs::write(&legacy, "on").unwrap();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).lights_on = Some(false);

        assert!(!apply_legacy_lights(&mut states, device, &legacy));
        assert_eq!(states.get(device).unwrap().lights_on, Some(false));
    }

    #[test]
    fn legacy_lights_fallback_without_the_file_leaves_lights_unset() {
        let dir = temp_dir();
        let legacy = dir.path().join("missing-lights");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();

        assert!(!apply_legacy_lights(&mut states, device, &legacy));
        assert_eq!(states.get(device).unwrap().lights_on, None);
    }

    #[test]
    fn legacy_lights_fallback_reads_an_off_file_as_some_false() {
        let dir = temp_dir();
        let legacy = dir.path().join("headset-tui-lights-state");
        std::fs::write(&legacy, "off").unwrap();
        let device = None;
        let mut states = DeviceStates::default();

        assert!(!apply_legacy_lights(&mut states, device, &legacy));
        assert_eq!(states.get(device).unwrap().lights_on, Some(false));
    }

    // -- device state cache ------------------------------------------------

    #[test]
    fn device_key_uses_canonical_id_and_unknown_fallback() {
        assert_eq!(device_key(Some(DeviceId::new(1, 2))), "0001:0002");
        assert_eq!(device_key(Some(DeviceId::new(0xf00b, 0xa00c))), "f00b:a00c");
        assert_eq!(device_key(None), "unknown");
    }

    #[test]
    fn load_device_states_missing_file_yields_empty_cache() {
        let dir = temp_dir();

        assert_eq!(
            load_device_states(&dir.path().join("missing"), None),
            DeviceStates::default()
        );
    }

    #[test]
    fn load_device_states_empty_file_yields_empty_cache() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        std::fs::write(&path, "").unwrap();

        assert_eq!(load_device_states(&path, None), DeviceStates::default());
    }

    #[test]
    fn save_device_states_default_round_trips() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");

        save_device_states(&path, &DeviceStates::default()).unwrap();

        assert_eq!(load_device_states(&path, None), DeviceStates::default());
    }

    #[test]
    fn load_device_states_corrupt_file_yields_empty_cache() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");

        for content in [
            "not = [valid",
            "volume = \"loud\"",
            "anc = 9",
            "volume = -1",
            "[devices.\"f00b:a00c\"]\nvolume = \"loud\"",
            "[devices.\"f00b:a00c\"]\nmic_volume = [not valid",
            "[devices.\"f00b:a00c\"\nvolume = 80",
        ] {
            std::fs::write(&path, content).unwrap();
            assert_eq!(
                load_device_states(&path, None),
                DeviceStates::default(),
                "{content:?}"
            );
        }
    }

    #[test]
    fn save_and_load_device_states_round_trips_all_fields() {
        let dir = temp_dir();
        let path = dir.path().join("nested").join("device-state");
        let first = DeviceId::new(0xf00b, 0xa00c);
        let second = DeviceId::new(0x1b1c, 0x0a4f);
        let mut states = DeviceStates::default();
        states.devices.insert(
            device_key(Some(first)),
            DeviceState {
                volume: Some(77),
                anc: Some(AncMode::NoiseCancelling),
                equalizer_preset: Some(2),
                lights_on: Some(true),
                mic_volume: Some(100),
                noise_filter: Some(NoiseFilter::High),
                rotate_to_mute: Some(true),
                mic_mute_led_brightness: Some(2),
                light_color: Some(Rgb::new(0x1a, 0x2b, 0x3c)),
                notification_sound: Some(true),
                voice_prompts: Some(false),
                inactive_time: Some(15),
                bt_when_powered_on: Some(true),
                bt_call_volume: Some(70),
                anc_startup_mode: Some(AncStartupMode::ModeAtPowerOff),
                anc_button_modes: Some(AncButtonModes {
                    off: true,
                    anc: false,
                    ambient: true,
                }),
                volume_limiter: Some(true),
                equalizer_curve: Some(vec![0.0, 2.0, -2.0]),
                parametric_equalizer: Some(vec![ParametricBand {
                    freq: 1000,
                    gain: 1.5,
                    q: 1.0,
                    kind: crate::equalizer::ParametricKind::Peaking,
                }]),
                equalizer_mode: Some(EqualizerMode::Custom),
            },
        );
        states.devices.insert(
            device_key(Some(second)),
            DeviceState {
                volume: Some(30),
                equalizer_mode: Some(EqualizerMode::Preset),
                ..DeviceState::default()
            },
        );

        save_device_states(&path, &states).unwrap();

        assert_eq!(load_device_states(&path, Some(first)), states);
        let text = read(&path);
        assert!(text.contains("[devices.\"f00b:a00c\"]"), "{text}");
        assert!(text.contains("[devices.\"1b1c:0a4f\"]"), "{text}");
        assert!(text.contains("volume = 77"));
        assert!(text.contains("anc = 1"));
        assert!(text.contains("equalizer_preset = 2"));
        assert!(text.contains("lights_on = true"));
        assert!(text.contains("mic_volume = 100"));
        assert!(text.contains("noise_filter = 2"));
        assert!(text.contains("rotate_to_mute = true"));
        assert!(text.contains("mic_mute_led_brightness = 2"));
        assert!(text.contains("light_color = \"1a2b3c\""));
        assert!(text.contains("notification_sound = true"));
        assert!(text.contains("voice_prompts = false"));
        assert!(text.contains("inactive_time = 15"));
        assert!(text.contains("bt_when_powered_on = true"));
        assert!(text.contains("bt_call_volume = 70"));
        assert!(text.contains("anc_startup_mode = 3"));
        assert!(text.contains("anc_button_modes"));
    }

    #[test]
    fn save_device_states_skips_unset_fields() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).volume = Some(50);

        save_device_states(&path, &states).unwrap();

        let text = read(&path);
        assert!(text.contains("volume = 50"));
        assert!(!text.contains("anc"));
        assert!(!text.contains("equalizer_preset"));
        assert!(!text.contains("lights_on"));
        assert!(!text.contains("mic_volume"));
        assert!(!text.contains("noise_filter"));
        assert!(!text.contains("rotate_to_mute"));
        assert!(!text.contains("mic_mute_led_brightness"));
        assert!(!text.contains("light_color"));
        assert!(!text.contains("notification_sound"));
        assert!(!text.contains("voice_prompts"));
        assert!(!text.contains("inactive_time"));
        assert!(!text.contains("bt_when_powered_on"));
        assert!(!text.contains("bt_call_volume"));
        assert!(!text.contains("anc_startup_mode"));
        assert!(!text.contains("anc_button_modes"));
    }

    #[test]
    fn load_device_states_migrates_flat_format_to_the_active_device() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        std::fs::write(&path, "volume = 80\nanc = 1\nequalizer_preset = 2\n").unwrap();
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        let states = load_device_states(&path, active);

        assert_eq!(states.devices.len(), 1);
        assert_eq!(
            states.get(active),
            Some(&DeviceState {
                volume: Some(80),
                anc: Some(AncMode::NoiseCancelling),
                equalizer_preset: Some(2),
                equalizer_mode: Some(EqualizerMode::Preset),
                ..DeviceState::default()
            })
        );
    }

    #[test]
    fn load_device_states_migrates_flat_format_under_unknown_without_id() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        std::fs::write(&path, "equalizer_preset = 3\n").unwrap();

        let states = load_device_states(&path, None);

        assert_eq!(
            states.get(None),
            Some(&DeviceState {
                equalizer_preset: Some(3),
                equalizer_mode: Some(EqualizerMode::Preset),
                ..DeviceState::default()
            })
        );
    }

    #[test]
    fn load_device_states_migrating_reports_whether_flat_data_was_migrated() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        let (states, migrated) = load_device_states_migrating(&path, active);
        assert_eq!(states, DeviceStates::default());
        assert!(!migrated);

        std::fs::write(&path, "").unwrap();
        let (states, migrated) = load_device_states_migrating(&path, active);
        assert_eq!(states, DeviceStates::default());
        assert!(!migrated);

        std::fs::write(&path, "not = [valid").unwrap();
        let (states, migrated) = load_device_states_migrating(&path, active);
        assert_eq!(states, DeviceStates::default());
        assert!(!migrated);

        std::fs::write(&path, "[devices.\"f00b:a00c\"]\nvolume = 80\n").unwrap();
        let (states, migrated) = load_device_states_migrating(&path, active);
        assert_eq!(states.get(active).unwrap().volume, Some(80));
        assert!(!migrated);

        std::fs::write(&path, "volume = 80\n").unwrap();
        let (states, migrated) = load_device_states_migrating(&path, active);
        assert_eq!(states.get(active).unwrap().volume, Some(80));
        assert!(migrated);
    }

    #[test]
    fn saving_a_migrated_cache_prevents_re_migration_to_another_device() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let first = Some(DeviceId::new(0xf00b, 0xa00c));
        let second = Some(DeviceId::new(0x1b1c, 0x0a4f));
        std::fs::write(&path, "volume = 80\nequalizer_preset = 2\n").unwrap();

        let (states, migrated) = load_device_states_migrating(&path, first);
        assert!(migrated);
        assert_eq!(states.get(first).unwrap().volume, Some(80));
        save_device_states(&path, &states).unwrap();

        let text = read(&path);
        assert!(text.contains("[devices.\"f00b:a00c\"]"), "{text}");
        assert!(!text.starts_with("volume ="), "{text}");

        let (reloaded, migrated) = load_device_states_migrating(&path, second);
        assert!(!migrated);
        assert_eq!(reloaded.get(first), states.get(first));
        assert_eq!(reloaded.get(second), None);
        assert_eq!(
            load_device_states(&path, second),
            reloaded,
            "reloading for another active device must not re-migrate the old flat values"
        );
    }

    #[test]
    fn load_device_states_tolerates_invalid_notification_and_voice_fields() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        for (field, value) in [
            ("notification_sound", "\"yes\""),
            ("notification_sound", "1"),
            ("notification_sound", "[true]"),
            ("voice_prompts", "\"no\""),
            ("voice_prompts", "2"),
            ("voice_prompts", "[false]"),
        ] {
            let content = format!("[devices.\"f00b:a00c\"]\nvolume = 80\n{field} = {value}\n");
            std::fs::write(&path, content).unwrap();

            let states = load_device_states(&path, active);
            let state = states
                .get(active)
                .unwrap_or_else(|| panic!("device state missing for {field} = {value}"));
            assert_eq!(state.volume, Some(80), "{field} = {value}");
            assert_eq!(state.notification_sound, None, "{field} = {value}");
            assert_eq!(state.voice_prompts, None, "{field} = {value}");
            assert_eq!(state.equalizer_mode, Some(EqualizerMode::Preset));
        }

        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nvolume = 80\nnotification_sound = true\nvoice_prompts = false\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.notification_sound, Some(true));
        assert_eq!(state.voice_prompts, Some(false));
    }

    #[test]
    fn load_device_states_tolerates_invalid_volume_limiter_per_field() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        for value in ["\"on\"", "1", "[true]"] {
            let content =
                format!("[devices.\"f00b:a00c\"]\nvolume = 80\nvolume_limiter = {value}\n");
            std::fs::write(&path, content).unwrap();

            let states = load_device_states(&path, active);
            let state = states.get(active).unwrap();
            assert_eq!(state.volume, Some(80), "volume_limiter = {value}");
            assert_eq!(state.volume_limiter, None, "volume_limiter = {value}");
            assert_eq!(state.equalizer_mode, Some(EqualizerMode::Preset));
        }
    }

    #[test]
    fn load_device_states_tolerates_invalid_equalizer_mode_and_keeps_inference() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        for value in ["\"bogus\"", "1", "true", "[\"custom\"]"] {
            let content =
                format!("[devices.\"f00b:a00c\"]\nvolume = 80\nequalizer_mode = {value}\n");
            std::fs::write(&path, content).unwrap();

            let states = load_device_states(&path, active);
            let state = states.get(active).unwrap();
            assert_eq!(state.volume, Some(80), "equalizer_mode = {value}");
            assert_eq!(
                state.equalizer_mode,
                Some(EqualizerMode::Preset),
                "equalizer_mode = {value}"
            );
        }

        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nvolume = 80\nequalizer_mode = \"bogus\"\nequalizer_curve = [0.0, 1.0]\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.volume, Some(80));
        assert_eq!(state.equalizer_curve, Some(vec![0.0, 1.0]));
        assert_eq!(state.equalizer_mode, Some(EqualizerMode::Custom));

        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nvolume = 80\nequalizer_mode = 42\nparametric_equalizer = [{ freq = 1000, gain = 2.0, q = 1.0, kind = \"peaking\" }]\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.volume, Some(80));
        assert_eq!(state.parametric_equalizer.as_ref().unwrap().len(), 1);
        assert_eq!(state.equalizer_mode, Some(EqualizerMode::Parametric));
    }

    #[test]
    fn load_device_states_tolerates_invalid_equalizer_curves_per_field() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        for value in [
            "\"0,1,2\"",
            "1",
            "true",
            "[0.0, \"oops\"]",
            "[0.0, true]",
            "[0.0, nan]",
            "[0.0, inf]",
        ] {
            let content =
                format!("[devices.\"f00b:a00c\"]\nvolume = 80\nequalizer_curve = {value}\n");
            std::fs::write(&path, content).unwrap();

            let states = load_device_states(&path, active);
            let state = states
                .get(active)
                .unwrap_or_else(|| panic!("device state missing for equalizer_curve = {value}"));
            assert_eq!(state.volume, Some(80), "equalizer_curve = {value}");
            assert_eq!(state.equalizer_curve, None, "equalizer_curve = {value}");
            assert_eq!(state.equalizer_mode, Some(EqualizerMode::Preset));
        }

        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nvolume = 80\nequalizer_curve = [0, \"2.5\", -1.5]\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.volume, Some(80));
        assert_eq!(state.equalizer_curve, Some(vec![0.0, 2.5, -1.5]));
        assert_eq!(state.equalizer_mode, Some(EqualizerMode::Custom));
    }

    #[test]
    fn load_device_states_tolerates_invalid_parametric_equalizers_per_field() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        for value in [
            "\"bad\"",
            "1",
            "true",
            "[{ freq = 1000, gain = 2.0, q = 1.0, kind = \"bogus\" }]",
            "[{ freq = 1000, gain = 2.0, q = 1.0 }]",
            "[{ freq = \"1000\", gain = 2.0, q = 1.0, kind = \"peaking\" }]",
            "[\"peaking\"]",
            "[{ freq = 1000, gain = nan, q = 1.0, kind = \"peaking\" }]",
        ] {
            let content =
                format!("[devices.\"f00b:a00c\"]\nvolume = 80\nparametric_equalizer = {value}\n");
            std::fs::write(&path, content).unwrap();

            let states = load_device_states(&path, active);
            let state = states.get(active).unwrap_or_else(|| {
                panic!("device state missing for parametric_equalizer = {value}")
            });
            assert_eq!(state.volume, Some(80), "parametric_equalizer = {value}");
            assert_eq!(
                state.parametric_equalizer, None,
                "parametric_equalizer = {value}"
            );
            assert_eq!(state.equalizer_mode, Some(EqualizerMode::Preset));
        }
    }

    #[test]
    fn load_device_states_clamps_volume_in_both_formats() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        std::fs::write(&path, "volume = 255\n").unwrap();
        let states = load_device_states(&path, active);
        assert_eq!(states.get(active).unwrap().volume, Some(SIDETONE_MAX));

        std::fs::write(&path, "[devices.\"f00b:a00c\"]\nvolume = 255\n").unwrap();
        let states = load_device_states(&path, active);
        assert_eq!(states.get(active).unwrap().volume, Some(SIDETONE_MAX));
    }

    #[test]
    fn load_device_states_fills_missing_fields_from_defaults() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        std::fs::write(&path, "[devices.\"f00b:a00c\"]\nequalizer_preset = 3\n").unwrap();

        let states = load_device_states(&path, Some(DeviceId::new(0x1, 0x2)));

        assert_eq!(
            states.get(Some(DeviceId::new(0xf00b, 0xa00c))),
            Some(&DeviceState {
                equalizer_preset: Some(3),
                equalizer_mode: Some(EqualizerMode::Preset),
                ..DeviceState::default()
            })
        );
        assert_eq!(states.get(Some(DeviceId::new(0x1, 0x2))), None);
    }

    #[test]
    fn write_volume_persists_only_after_success() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();

        write_volume(&headset, 80, &mut states, device, &path).unwrap();

        assert_eq!(*headset.volume_calls.borrow(), vec![80]);
        assert_eq!(states.get(device).unwrap().volume, Some(80));
        assert_eq!(
            load_device_states(&path, device)
                .get(device)
                .unwrap()
                .volume,
            Some(80)
        );
    }

    #[test]
    fn write_volume_failure_leaves_cache_unchanged() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).volume = Some(40);

        let error = write_volume(&headset, 80, &mut states, device, &path).unwrap_err();

        assert!(error.contains("headsetcontrol exited with status 1"));
        assert_eq!(*headset.volume_calls.borrow(), vec![80]);
        assert_eq!(states.get(device).unwrap().volume, Some(40));
        assert!(!path.exists());
    }

    #[test]
    fn write_anc_and_equalizer_preset_persist_in_order_per_device() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let headset = MockHeadset::available();
        let first = Some(DeviceId::new(0xf00b, 0xa00c));
        let second = Some(DeviceId::new(0x1b1c, 0x0a4f));
        let mut states = DeviceStates::default();

        write_volume(&headset, 80, &mut states, first, &path).unwrap();
        write_volume(&headset, 30, &mut states, second, &path).unwrap();
        write_anc(
            &headset,
            AncMode::NoiseCancelling,
            &mut states,
            first,
            &path,
        )
        .unwrap();
        write_anc(&headset, AncMode::Ambient, &mut states, first, &path).unwrap();
        write_equalizer_preset(&headset, 1, &mut states, first, &path).unwrap();
        write_equalizer_preset(&headset, 2, &mut states, first, &path).unwrap();

        assert_eq!(*headset.volume_calls.borrow(), vec![80, 30]);
        assert_eq!(
            *headset.anc_calls.borrow(),
            vec![AncMode::NoiseCancelling, AncMode::Ambient]
        );
        assert_eq!(*headset.equalizer_preset_calls.borrow(), vec![1, 2]);

        let cached = load_device_states(&path, first);
        let cached_first = cached.get(first).unwrap();
        assert_eq!(cached_first.volume, Some(80));
        assert_eq!(cached_first.anc, Some(AncMode::Ambient));
        assert_eq!(cached_first.equalizer_preset, Some(2));
        assert_eq!(cached.get(second).unwrap().volume, Some(30));
    }

    #[test]
    fn write_anc_failure_leaves_cache_unchanged() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).anc = Some(AncMode::Off);

        assert!(write_anc(&headset, AncMode::Ambient, &mut states, device, &path).is_err());
        assert_eq!(states.get(device).unwrap().anc, Some(AncMode::Off));
        assert!(!path.exists());
    }

    #[test]
    fn write_equalizer_preset_failure_leaves_cache_unchanged() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).equalizer_preset = Some(0);

        assert!(write_equalizer_preset(&headset, 2, &mut states, device, &path).is_err());
        assert_eq!(states.get(device).unwrap().equalizer_preset, Some(0));
        assert!(!path.exists());
    }

    #[test]
    fn save_failure_rolls_back_the_previous_device_state() {
        let dir = temp_dir();
        // A directory at the cache path makes the save fail.
        let path = dir.path().join("device-state-is-a-directory");
        std::fs::create_dir(&path).unwrap();
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).volume = Some(40);

        let error = write_anc(&headset, AncMode::Ambient, &mut states, device, &path).unwrap_err();

        assert!(error.contains("could not save device state"), "{error}");
        assert_eq!(states.get(device).unwrap().volume, Some(40));
        assert_eq!(states.get(device).unwrap().anc, None);

        let error = write_volume(&headset, 90, &mut states, device, &path).unwrap_err();
        assert!(error.contains("could not save device state"), "{error}");
        assert_eq!(states.get(device).unwrap().volume, Some(40));
    }

    #[test]
    fn load_device_states_ignores_invalid_light_colors_without_dropping_the_entry() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        for content in [
            "[devices.\"f00b:a00c\"]\nlight_color = \"bogus\"\nvolume = 80\nanc = 1\n",
            "[devices.\"f00b:a00c\"]\nlight_color = \"#fff\"\nvolume = 80\nanc = 1\n",
            "[devices.\"f00b:a00c\"]\nlight_color = 123\nvolume = 80\nanc = 1\n",
            "[devices.\"f00b:a00c\"]\nlight_color = [\"ffffff\"]\nvolume = 80\nanc = 1\n",
        ] {
            std::fs::write(&path, content).unwrap();
            let states = load_device_states(&path, active);
            let state = states.get(active).unwrap_or_else(|| panic!("{content:?}"));
            assert_eq!(state.light_color, None, "{content:?}");
            assert_eq!(state.volume, Some(80), "{content:?}");
            assert_eq!(state.anc, Some(AncMode::NoiseCancelling), "{content:?}");
        }
    }

    #[test]
    fn load_device_states_accepts_light_colors_with_or_without_hash() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        for (text, expected) in [
            ("1A2b3C", Rgb::new(0x1a, 0x2b, 0x3c)),
            ("#ff00aa", Rgb::new(0xff, 0x00, 0xaa)),
        ] {
            std::fs::write(
                &path,
                format!("[devices.\"f00b:a00c\"]\nlight_color = \"{text}\"\n"),
            )
            .unwrap();
            let states = load_device_states(&path, active);
            assert_eq!(states.get(active).unwrap().light_color, Some(expected));
        }
    }

    #[test]
    fn write_light_color_persists_color_and_turns_lights_on() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).lights_on = Some(false);

        let color = Rgb::new(0x12, 0x34, 0x56);
        write_light_color(&headset, color, &mut states, device, &path).unwrap();

        assert_eq!(*headset.light_color_calls.borrow(), vec![color]);
        let cached = states.get(device).unwrap();
        assert_eq!(cached.light_color, Some(color));
        assert_eq!(cached.lights_on, Some(true));
        let loaded = load_device_states(&path, device);
        let loaded = loaded.get(device).unwrap();
        assert_eq!(loaded.light_color, Some(color));
        assert_eq!(loaded.lights_on, Some(true));
    }

    #[test]
    fn write_light_color_backend_failure_leaves_cache_unchanged() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).lights_on = Some(false);
        states.entry(device).light_color = Some(Rgb::new(1, 2, 3));
        save_device_states(&path, &states).unwrap();
        let before = read(&path);
        let mut headset = MockHeadset::available();
        headset.fail_set = true;

        let color = Rgb::new(0x12, 0x34, 0x56);
        let error = write_light_color(&headset, color, &mut states, device, &path).unwrap_err();

        assert!(error.contains("headsetcontrol exited with status 1"));
        assert_eq!(*headset.light_color_calls.borrow(), vec![color]);
        assert_eq!(
            states.get(device).unwrap().light_color,
            Some(Rgb::new(1, 2, 3))
        );
        assert_eq!(states.get(device).unwrap().lights_on, Some(false));
        assert_eq!(read(&path), before);
    }

    #[test]
    fn write_light_color_save_failure_rolls_back_color_and_lights() {
        let dir = temp_dir();
        let path = dir.path().join("device-state-is-a-directory");
        std::fs::create_dir(&path).unwrap();
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).lights_on = Some(false);
        states.entry(device).light_color = Some(Rgb::new(1, 2, 3));

        let error = write_light_color(
            &headset,
            Rgb::new(0x12, 0x34, 0x56),
            &mut states,
            device,
            &path,
        )
        .unwrap_err();

        assert!(error.contains("could not save device state"), "{error}");
        let state = states.get(device).unwrap();
        assert_eq!(state.light_color, Some(Rgb::new(1, 2, 3)));
        assert_eq!(state.lights_on, Some(false));
    }

    #[test]
    fn write_notification_sound_and_voice_prompts_persist_on_success() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();

        write_notification_sound(&headset, true, &mut states, device, &path).unwrap();
        write_voice_prompts(&headset, false, &mut states, device, &path).unwrap();

        assert_eq!(*headset.notification_sound_calls.borrow(), vec![true]);
        assert_eq!(*headset.voice_prompts_calls.borrow(), vec![false]);
        let cached = load_device_states(&path, device);
        let cached = cached.get(device).unwrap();
        assert_eq!(cached.notification_sound, Some(true));
        assert_eq!(cached.voice_prompts, Some(false));
    }

    #[test]
    fn write_notification_sound_and_voice_prompts_backend_failure_leave_cache_unchanged() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).notification_sound = Some(false);
        states.entry(device).voice_prompts = Some(true);
        let mut headset = MockHeadset::available();
        headset.fail_set = true;

        assert!(write_notification_sound(&headset, true, &mut states, device, &path).is_err());
        assert!(write_voice_prompts(&headset, false, &mut states, device, &path).is_err());
        assert_eq!(*headset.notification_sound_calls.borrow(), vec![true]);
        assert_eq!(*headset.voice_prompts_calls.borrow(), vec![false]);
        let state = states.get(device).unwrap();
        assert_eq!(state.notification_sound, Some(false));
        assert_eq!(state.voice_prompts, Some(true));
        assert!(!path.exists());
    }

    #[test]
    fn write_notification_sound_and_voice_prompts_save_failure_roll_back() {
        let dir = temp_dir();
        let path = dir.path().join("device-state-is-a-directory");
        std::fs::create_dir(&path).unwrap();
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).notification_sound = Some(false);
        states.entry(device).voice_prompts = Some(true);

        assert!(write_notification_sound(&headset, true, &mut states, device, &path).is_err());
        assert!(write_voice_prompts(&headset, false, &mut states, device, &path).is_err());
        let state = states.get(device).unwrap();
        assert_eq!(state.notification_sound, Some(false));
        assert_eq!(state.voice_prompts, Some(true));
    }

    #[test]
    fn save_failure_removes_a_newly_created_device_entry() {
        let dir = temp_dir();
        let path = dir.path().join("device-state-is-a-directory");
        std::fs::create_dir(&path).unwrap();
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();

        assert!(write_volume(&headset, 80, &mut states, device, &path).is_err());
        assert!(states.get(device).is_none());
        assert!(states.devices.is_empty());
    }

    #[test]
    fn load_device_states_clamps_mic_volume_and_mute_led_in_both_formats() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        std::fs::write(&path, "mic_volume = 255\nmic_mute_led_brightness = 9\n").unwrap();
        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.mic_volume, Some(MIC_VOLUME_MAX));
        assert_eq!(state.mic_mute_led_brightness, Some(MIC_MUTE_LED_MAX));

        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nmic_volume = 300\nmic_mute_led_brightness = 42\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.mic_volume, Some(MIC_VOLUME_MAX));
        assert_eq!(state.mic_mute_led_brightness, Some(MIC_MUTE_LED_MAX));
    }

    #[test]
    fn load_device_states_tolerates_invalid_mic_fields_per_field() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        for (field, value) in [
            ("mic_volume", "\"loud\""),
            ("mic_volume", "-1"),
            ("mic_volume", "true"),
            ("noise_filter", "9"),
            ("noise_filter", "\"high\""),
            ("rotate_to_mute", "\"yes\""),
            ("rotate_to_mute", "1"),
            ("mic_mute_led_brightness", "-1"),
            ("mic_mute_led_brightness", "1.5"),
            ("mic_mute_led_brightness", "\"bright\""),
        ] {
            let content = format!("[devices.\"f00b:a00c\"]\nvolume = 80\n{field} = {value}\n");
            std::fs::write(&path, &content).unwrap();

            let states = load_device_states(&path, active);
            let state = states
                .get(active)
                .unwrap_or_else(|| panic!("device state missing for {field} = {value}"));
            assert_eq!(state.volume, Some(80), "{field} = {value}");
            assert_eq!(state.mic_volume, None, "{field} = {value}");
            assert_eq!(state.noise_filter, None, "{field} = {value}");
            assert_eq!(state.rotate_to_mute, None, "{field} = {value}");
            assert_eq!(state.mic_mute_led_brightness, None, "{field} = {value}");
        }

        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nvolume = 80\nmic_volume = 64\nnoise_filter = 9\nrotate_to_mute = true\nmic_mute_led_brightness = \"bright\"\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.volume, Some(80));
        assert_eq!(state.mic_volume, Some(64));
        assert_eq!(state.noise_filter, None);
        assert_eq!(state.rotate_to_mute, Some(true));
        assert_eq!(state.mic_mute_led_brightness, None);
    }

    #[test]
    fn load_device_states_does_not_store_mic_display_defaults() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));
        std::fs::write(&path, "[devices.\"f00b:a00c\"]\nvolume = 80\n").unwrap();

        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.mic_volume, None);
        assert_eq!(state.noise_filter, None);
        assert_eq!(state.rotate_to_mute, None);
        assert_eq!(state.mic_mute_led_brightness, None);

        save_device_states(&path, &states).unwrap();
        let text = read(&path);
        assert!(!text.contains("mic_volume"));
        assert!(!text.contains("noise_filter"));
        assert!(!text.contains("rotate_to_mute"));
        assert!(!text.contains("mic_mute_led_brightness"));
    }

    #[test]
    fn mic_display_defaults_are_only_fallbacks_for_ui_state() {
        let mut state = ui_state(10);
        assert_eq!(state.current_mic_volume(), DEFAULT_MIC_VOLUME);
        assert_eq!(state.current_noise_filter(), NoiseFilter::Off);
        assert!(!state.current_rotate_to_mute());
        assert_eq!(
            state.current_mic_mute_led_brightness(),
            DEFAULT_MIC_MUTE_LED_BRIGHTNESS
        );

        state.device_state.mic_volume = Some(200);
        state.device_state.mic_mute_led_brightness = Some(9);
        assert_eq!(state.current_mic_volume(), MIC_VOLUME_MAX);
        assert_eq!(state.current_mic_mute_led_brightness(), MIC_MUTE_LED_MAX);

        state.device_state.mic_volume = Some(90);
        state.device_state.noise_filter = Some(NoiseFilter::Low);
        state.device_state.rotate_to_mute = Some(true);
        state.device_state.mic_mute_led_brightness = Some(3);
        assert_eq!(state.current_mic_volume(), 90);
        assert_eq!(state.current_noise_filter(), NoiseFilter::Low);
        assert!(state.current_rotate_to_mute());
        assert_eq!(state.current_mic_mute_led_brightness(), 3);
    }

    #[test]
    fn write_mic_controls_call_the_backend_and_persist_per_device() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();

        write_mic_volume(&headset, 200, &mut states, device, &path).unwrap();
        write_noise_filter(&headset, NoiseFilter::High, &mut states, device, &path).unwrap();
        write_rotate_to_mute(&headset, true, &mut states, device, &path).unwrap();
        write_mic_mute_led_brightness(&headset, 9, &mut states, device, &path).unwrap();

        assert_eq!(*headset.mic_volume_calls.borrow(), vec![MIC_VOLUME_MAX]);
        assert_eq!(
            *headset.noise_filter_calls.borrow(),
            vec![NoiseFilter::High]
        );
        assert_eq!(*headset.rotate_to_mute_calls.borrow(), vec![true]);
        assert_eq!(*headset.mic_mute_led_calls.borrow(), vec![MIC_MUTE_LED_MAX]);

        let state = states.get(device).unwrap();
        assert_eq!(state.mic_volume, Some(MIC_VOLUME_MAX));
        assert_eq!(state.noise_filter, Some(NoiseFilter::High));
        assert_eq!(state.rotate_to_mute, Some(true));
        assert_eq!(state.mic_mute_led_brightness, Some(MIC_MUTE_LED_MAX));

        let cached = load_device_states(&path, device);
        let cached = cached.get(device).unwrap();
        assert_eq!(cached.mic_volume, Some(MIC_VOLUME_MAX));
        assert_eq!(cached.noise_filter, Some(NoiseFilter::High));
        assert_eq!(cached.rotate_to_mute, Some(true));
        assert_eq!(cached.mic_mute_led_brightness, Some(MIC_MUTE_LED_MAX));
    }

    #[test]
    fn write_mic_controls_backend_failure_leaves_cache_unchanged() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        let initial = DeviceState {
            mic_volume: Some(40),
            noise_filter: Some(NoiseFilter::Low),
            rotate_to_mute: Some(false),
            mic_mute_led_brightness: Some(1),
            ..DeviceState::default()
        };
        *states.entry(device) = initial;
        let before = states.clone();

        for error in [
            write_mic_volume(&headset, 80, &mut states, device, &path),
            write_noise_filter(&headset, NoiseFilter::High, &mut states, device, &path),
            write_rotate_to_mute(&headset, true, &mut states, device, &path),
            write_mic_mute_led_brightness(&headset, 3, &mut states, device, &path),
        ] {
            let error = error.unwrap_err();
            assert!(
                error.contains("headsetcontrol exited with status 1"),
                "{error}"
            );
        }

        assert_eq!(states, before);
        assert!(!path.exists());
        assert_eq!(*headset.mic_volume_calls.borrow(), vec![80]);
        assert_eq!(
            *headset.noise_filter_calls.borrow(),
            vec![NoiseFilter::High]
        );
        assert_eq!(*headset.rotate_to_mute_calls.borrow(), vec![true]);
        assert_eq!(*headset.mic_mute_led_calls.borrow(), vec![3]);
    }

    #[test]
    fn write_mic_controls_save_failure_rolls_back_the_previous_state() {
        let dir = temp_dir();
        // A directory at the cache path makes the save fail.
        let path = dir.path().join("device-state-is-a-directory");
        std::fs::create_dir(&path).unwrap();
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        *states.entry(device) = DeviceState {
            mic_volume: Some(40),
            noise_filter: Some(NoiseFilter::Low),
            rotate_to_mute: Some(false),
            mic_mute_led_brightness: Some(1),
            ..DeviceState::default()
        };
        let before = states.clone();

        for error in [
            write_mic_volume(&headset, 80, &mut states, device, &path),
            write_noise_filter(&headset, NoiseFilter::High, &mut states, device, &path),
            write_rotate_to_mute(&headset, true, &mut states, device, &path),
            write_mic_mute_led_brightness(&headset, 3, &mut states, device, &path),
        ] {
            let error = error.unwrap_err();
            assert!(error.contains("could not save device state"), "{error}");
        }

        assert_eq!(states, before);

        let mut empty = DeviceStates::default();
        assert!(write_mic_volume(&headset, 80, &mut empty, device, &path).is_err());
        assert!(empty.get(device).is_none());
        assert!(empty.devices.is_empty());
    }

    #[test]
    fn save_and_load_device_states_round_trips_power_and_bluetooth_fields() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let modes = AncButtonModes {
            off: true,
            anc: false,
            ambient: true,
        };
        let mut states = DeviceStates::default();
        states.devices.insert(
            device_key(device),
            DeviceState {
                volume: Some(50),
                inactive_time: Some(15),
                bt_when_powered_on: Some(true),
                bt_call_volume: Some(70),
                anc_startup_mode: Some(AncStartupMode::ModeAtPowerOff),
                anc_button_modes: Some(modes),
                equalizer_mode: Some(EqualizerMode::Preset),
                ..DeviceState::default()
            },
        );

        save_device_states(&path, &states).unwrap();

        assert_eq!(load_device_states(&path, device), states);
        let text = read(&path);
        assert!(text.contains("inactive_time = 15"), "{text}");
        assert!(text.contains("bt_when_powered_on = true"), "{text}");
        assert!(text.contains("bt_call_volume = 70"), "{text}");
        assert!(text.contains("anc_startup_mode = 3"), "{text}");
        assert!(text.contains("anc_button_modes"), "{text}");
        assert!(text.contains("\"off\""), "{text}");
        assert!(text.contains("\"ambient\""), "{text}");
        assert!(!text.contains("\"anc\""), "{text}");
    }

    #[test]
    fn load_device_states_clamps_inactive_time_and_bt_call_volume() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        std::fs::write(
            &path,
            "inactive_time = 200\nbt_call_volume = 255\nvolume = 80\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.inactive_time, Some(INACTIVE_TIME_MAX));
        assert_eq!(state.bt_call_volume, Some(BT_CALL_VOLUME_MAX));
        assert_eq!(state.volume, Some(80));

        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\ninactive_time = 91\nbt_call_volume = 101\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.inactive_time, Some(INACTIVE_TIME_MAX));
        assert_eq!(state.bt_call_volume, Some(BT_CALL_VOLUME_MAX));
    }

    #[test]
    fn load_device_states_ignores_invalid_power_and_bluetooth_fields_per_field() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        for invalid in [
            "inactive_time = \"long\"",
            "inactive_time = -5",
            "bt_when_powered_on = 1",
            "bt_when_powered_on = \"yes\"",
            "bt_call_volume = -1",
            "bt_call_volume = 1.5",
            "anc_startup_mode = 4",
            "anc_startup_mode = 255",
            "anc_startup_mode = \"ambient\"",
            "anc_button_modes = 7",
            "anc_button_modes = true",
        ] {
            std::fs::write(
                &path,
                format!("[devices.\"f00b:a00c\"]\nvolume = 80\n{invalid}\n"),
            )
            .unwrap();
            let states = load_device_states(&path, active);
            assert_eq!(
                states.get(active),
                Some(&DeviceState {
                    volume: Some(80),
                    equalizer_mode: Some(EqualizerMode::Preset),
                    ..DeviceState::default()
                }),
                "{invalid}"
            );
        }
    }

    #[test]
    fn load_device_states_keeps_tolerant_anc_button_mode_lists() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));
        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nvolume = 80\nanc_button_modes = [\"off\", \"bogus\", 42, \"ambient\"]\n",
        )
        .unwrap();

        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.volume, Some(80));
        assert_eq!(
            state.anc_button_modes,
            Some(AncButtonModes {
                off: true,
                anc: false,
                ambient: true,
            })
        );

        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nanc_button_modes = \"anc, off\"\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        assert_eq!(
            states.get(active).unwrap().anc_button_modes,
            Some(AncButtonModes {
                off: true,
                anc: true,
                ambient: false,
            })
        );
    }

    #[test]
    fn write_power_and_bluetooth_controls_clamp_and_persist() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        let modes = AncButtonModes {
            off: true,
            anc: true,
            ambient: false,
        };

        write_inactive_time(&headset, 120, &mut states, device, &path).unwrap();
        write_bt_when_powered_on(&headset, true, &mut states, device, &path).unwrap();
        write_bt_call_volume(&headset, 150, &mut states, device, &path).unwrap();
        write_anc_startup_mode(
            &headset,
            AncStartupMode::Ambient,
            &mut states,
            device,
            &path,
        )
        .unwrap();
        write_anc_button_modes(&headset, modes, &mut states, device, &path).unwrap();

        assert_eq!(
            *headset.inactive_time_calls.borrow(),
            vec![INACTIVE_TIME_MAX]
        );
        assert_eq!(*headset.bt_when_powered_on_calls.borrow(), vec![true]);
        assert_eq!(
            *headset.bt_call_volume_calls.borrow(),
            vec![BT_CALL_VOLUME_MAX]
        );
        assert_eq!(
            *headset.anc_startup_mode_calls.borrow(),
            vec![AncStartupMode::Ambient]
        );
        assert_eq!(*headset.anc_button_modes_calls.borrow(), vec![modes]);

        let cached = load_device_states(&path, device);
        let state = cached.get(device).unwrap();
        assert_eq!(state.inactive_time, Some(INACTIVE_TIME_MAX));
        assert_eq!(state.bt_when_powered_on, Some(true));
        assert_eq!(state.bt_call_volume, Some(BT_CALL_VOLUME_MAX));
        assert_eq!(state.anc_startup_mode, Some(AncStartupMode::Ambient));
        assert_eq!(state.anc_button_modes, Some(modes));
    }

    #[test]
    fn write_power_and_bluetooth_backend_failure_leaves_cache_unchanged() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).volume = Some(40);
        let modes = AncButtonModes {
            off: true,
            anc: false,
            ambient: false,
        };

        assert!(write_inactive_time(&headset, 120, &mut states, device, &path).is_err());
        assert!(write_bt_when_powered_on(&headset, true, &mut states, device, &path).is_err());
        assert!(write_bt_call_volume(&headset, 150, &mut states, device, &path).is_err());
        assert!(
            write_anc_startup_mode(
                &headset,
                AncStartupMode::NoiseCancelling,
                &mut states,
                device,
                &path
            )
            .is_err()
        );
        assert!(write_anc_button_modes(&headset, modes, &mut states, device, &path).is_err());

        assert_eq!(
            *headset.inactive_time_calls.borrow(),
            vec![INACTIVE_TIME_MAX]
        );
        assert_eq!(*headset.bt_when_powered_on_calls.borrow(), vec![true]);
        assert_eq!(
            *headset.bt_call_volume_calls.borrow(),
            vec![BT_CALL_VOLUME_MAX]
        );
        assert_eq!(
            *headset.anc_startup_mode_calls.borrow(),
            vec![AncStartupMode::NoiseCancelling]
        );
        assert_eq!(*headset.anc_button_modes_calls.borrow(), vec![modes]);
        assert_eq!(
            states.get(device),
            Some(&DeviceState {
                volume: Some(40),
                ..DeviceState::default()
            })
        );
        assert!(!path.exists());
    }

    #[test]
    fn save_failure_rolls_back_power_and_bluetooth_fields() {
        let dir = temp_dir();
        let path = dir.path().join("device-state-is-a-directory");
        std::fs::create_dir(&path).unwrap();
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.entry(device).volume = Some(40);
        let modes = AncButtonModes {
            off: false,
            anc: true,
            ambient: true,
        };

        for result in [
            write_inactive_time(&headset, 15, &mut states, device, &path),
            write_bt_when_powered_on(&headset, true, &mut states, device, &path),
            write_bt_call_volume(&headset, 60, &mut states, device, &path),
            write_anc_startup_mode(
                &headset,
                AncStartupMode::ModeAtPowerOff,
                &mut states,
                device,
                &path,
            ),
            write_anc_button_modes(&headset, modes, &mut states, device, &path),
        ] {
            let error = result.unwrap_err();
            assert!(error.contains("could not save device state"), "{error}");
        }

        assert_eq!(
            states.get(device),
            Some(&DeviceState {
                volume: Some(40),
                ..DeviceState::default()
            })
        );
    }

    // -- apply_action: level changes ---------------------------------------

    #[test]
    fn dec_by_1_lowers_level() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);

        let outcome = apply_action(Action::DecBy1, &mut state, &headset);

        assert_eq!(outcome, Outcome::Continue);
        assert_eq!(state.sidetone, 9);
        assert_eq!(headset.calls(), vec![9]);
    }

    #[test]
    fn dec_by_10_lowers_level() {
        let headset = MockHeadset::available();
        let mut state = ui_state(60);

        apply_action(Action::DecBy10, &mut state, &headset);

        assert_eq!(state.sidetone, 50);
        assert_eq!(headset.calls(), vec![50]);
    }

    #[test]
    fn inc_by_1_raises_level() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);

        apply_action(Action::IncBy1, &mut state, &headset);

        assert_eq!(state.sidetone, 11);
        assert_eq!(headset.calls(), vec![11]);
    }

    #[test]
    fn a_local_write_clears_the_device_reported_flag() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);
        state.sidetone_reported = true;

        apply_action(Action::IncBy1, &mut state, &headset);

        assert!(!state.sidetone_reported);
    }

    #[test]
    fn inc_by_10_raises_level() {
        let headset = MockHeadset::available();
        let mut state = ui_state(20);

        apply_action(Action::IncBy10, &mut state, &headset);

        assert_eq!(state.sidetone, 30);
        assert_eq!(headset.calls(), vec![30]);
    }

    #[test]
    fn dec_by_10_from_five_clamps_to_zero() {
        let headset = MockHeadset::available();
        let mut state = ui_state(5);

        apply_action(Action::DecBy10, &mut state, &headset);

        assert_eq!(state.sidetone, 0);
        assert_eq!(headset.calls(), vec![0]);
    }

    #[test]
    fn inc_by_10_from_120_clamps_to_max() {
        let headset = MockHeadset::available();
        let mut state = ui_state(120);

        apply_action(Action::IncBy10, &mut state, &headset);

        assert_eq!(state.sidetone, SIDETONE_MAX);
        assert_eq!(headset.calls(), vec![SIDETONE_MAX]);
    }

    #[test]
    fn inc_by_1_from_127_clamps_to_max() {
        let headset = MockHeadset::available();
        let mut state = ui_state(127);

        apply_action(Action::IncBy1, &mut state, &headset);

        assert_eq!(state.sidetone, 128);
        assert_eq!(headset.calls(), vec![128]);
    }

    #[test]
    fn dec_by_1_at_zero_does_not_call_headset() {
        let headset = MockHeadset::available();
        let mut state = ui_state(0);

        let outcome = apply_action(Action::DecBy1, &mut state, &headset);

        assert_eq!(outcome, Outcome::Continue);
        assert_eq!(state.sidetone, 0);
        assert!(headset.calls().is_empty());
    }

    #[test]
    fn inc_by_1_at_max_does_not_call_headset() {
        let headset = MockHeadset::available();
        let mut state = ui_state(SIDETONE_MAX);

        apply_action(Action::IncBy1, &mut state, &headset);

        assert_eq!(state.sidetone, SIDETONE_MAX);
        assert!(headset.calls().is_empty());
    }

    #[test]
    fn inc_by_10_at_max_does_not_call_headset() {
        let headset = MockHeadset::available();
        let mut state = ui_state(SIDETONE_MAX);

        apply_action(Action::IncBy10, &mut state, &headset);

        assert_eq!(state.sidetone, SIDETONE_MAX);
        assert!(headset.calls().is_empty());
    }

    #[test]
    fn dec_by_10_at_zero_does_not_call_headset() {
        let headset = MockHeadset::available();
        let mut state = ui_state(0);

        apply_action(Action::DecBy10, &mut state, &headset);

        assert_eq!(state.sidetone, 0);
        assert!(headset.calls().is_empty());
    }

    // -- apply_action: absolute values -------------------------------------

    #[test]
    fn set_full_sets_max_level() {
        let headset = MockHeadset::available();
        let mut state = ui_state(12);

        let outcome = apply_action(Action::SetFull, &mut state, &headset);

        assert_eq!(outcome, Outcome::Continue);
        assert_eq!(state.sidetone, SIDETONE_MAX);
        assert_eq!(headset.calls(), vec![SIDETONE_MAX]);
    }

    #[test]
    fn set_full_at_max_does_not_call_headset() {
        let headset = MockHeadset::available();
        let mut state = ui_state(SIDETONE_MAX);

        apply_action(Action::SetFull, &mut state, &headset);

        assert_eq!(state.sidetone, SIDETONE_MAX);
        assert!(headset.calls().is_empty());
    }

    #[test]
    fn set_none_sets_zero() {
        let headset = MockHeadset::available();
        let mut state = ui_state(12);

        let outcome = apply_action(Action::SetNone, &mut state, &headset);

        assert_eq!(outcome, Outcome::Continue);
        assert_eq!(state.sidetone, 0);
        assert_eq!(headset.calls(), vec![0]);
    }

    #[test]
    fn set_none_at_zero_does_not_call_headset() {
        let headset = MockHeadset::available();
        let mut state = ui_state(0);

        apply_action(Action::SetNone, &mut state, &headset);

        assert_eq!(state.sidetone, 0);
        assert!(headset.calls().is_empty());
    }

    // -- apply_action: unsupported sidetone -------------------------------

    #[test]
    fn level_actions_are_ignored_without_sidetone_support() {
        for action in [
            Action::DecBy1,
            Action::DecBy10,
            Action::IncBy1,
            Action::IncBy10,
            Action::SetFull,
            Action::SetNone,
            Action::SetPreset(2),
        ] {
            let headset = MockHeadset::available();
            let mut state = ui_state(50);
            state.has_sidetone = false;
            let before = state.clone();

            let outcome = apply_action(action, &mut state, &headset);

            assert_eq!(outcome, Outcome::Continue, "{action:?}");
            assert_eq!(state, before, "{action:?}");
            assert!(headset.calls().is_empty(), "{action:?}");
        }
    }

    #[test]
    fn unsupported_sidetone_keeps_a_previous_error_visible() {
        let headset = MockHeadset::available();
        let mut state = ui_state(50);
        state.has_sidetone = false;
        state.last_error = Some("previous failure".to_string());

        apply_action(Action::SetNone, &mut state, &headset);

        assert_eq!(state.last_error.as_deref(), Some("previous failure"));
        assert_eq!(state.sidetone, 50);
        assert!(headset.calls().is_empty());
    }

    #[test]
    fn status_without_sidetone_support_blocks_following_actions() {
        let headset = MockHeadset::available();
        let mut state = ui_state(50);

        apply_status(&mut state, Ok(status(false)));
        let before = state.clone();
        apply_action(Action::IncBy1, &mut state, &headset);

        assert!(!state.has_sidetone);
        assert_eq!(state, before);
        assert!(headset.calls().is_empty());
    }

    #[test]
    fn error_status_blocks_following_level_actions() {
        let headset = MockHeadset::available();
        let mut state = ui_state(50);

        apply_status(&mut state, Err(HeadsetError::NoDevice));
        let before = state.clone();
        for action in [
            Action::DecBy1,
            Action::DecBy10,
            Action::IncBy1,
            Action::IncBy10,
            Action::SetFull,
            Action::SetNone,
            Action::SetPreset(2),
        ] {
            apply_action(action, &mut state, &headset);
        }

        assert!(!state.has_sidetone);
        assert_eq!(state, before);
        assert!(headset.calls().is_empty());
    }

    // -- apply_action: sidetone presets ------------------------------------

    #[test]
    fn preset_actions_use_the_current_presets() {
        let headset = MockHeadset::available();

        for (index, expected) in [(0, 0), (1, 32), (2, 64), (3, 96), (4, 128)] {
            let mut state = ui_state(10);

            let outcome = apply_action(Action::SetPreset(index), &mut state, &headset);

            assert_eq!(outcome, Outcome::Continue);
            assert_eq!(state.sidetone, expected, "index {index}");
        }

        assert_eq!(headset.calls(), vec![0, 32, 64, 96, 128]);
    }

    #[test]
    fn preset_actions_use_custom_presets() {
        let headset = MockHeadset::available();
        let mut state = ui_state(20);
        state.presets = [5, 10, 20, 30, 40];

        apply_action(Action::SetPreset(1), &mut state, &headset);

        assert_eq!(state.sidetone, 10);
        assert_eq!(headset.calls(), vec![10]);
    }

    #[test]
    fn preset_actions_clamp_values_above_max() {
        for index in [0, 4] {
            let headset = MockHeadset::available();
            let mut state = ui_state(10);
            state.presets = [200, 129, 128, 0, 255];

            apply_action(Action::SetPreset(index), &mut state, &headset);

            assert_eq!(state.sidetone, SIDETONE_MAX, "index {index}");
            assert_eq!(headset.calls(), vec![SIDETONE_MAX]);
        }
    }

    #[test]
    fn invalid_preset_indices_are_noops() {
        for index in [5, 6, 255] {
            let headset = MockHeadset::available();
            let mut state = ui_state(50);
            let before = state.clone();

            let outcome = apply_action(Action::SetPreset(index), &mut state, &headset);

            assert_eq!(outcome, Outcome::Continue);
            assert_eq!(state, before);
            assert!(headset.calls().is_empty(), "index {index}");
        }
    }

    #[test]
    fn preset_action_does_not_rewrite_the_same_level() {
        let headset = MockHeadset::available();
        let mut state = ui_state(64);

        apply_action(Action::SetPreset(2), &mut state, &headset);

        assert_eq!(state.sidetone, 64);
        assert!(headset.calls().is_empty());
    }

    #[test]
    fn preset_action_is_a_noop_without_sidetone_support() {
        let headset = MockHeadset::available();
        let mut state = ui_state(50);
        state.has_sidetone = false;
        let before = state.clone();

        let outcome = apply_action(Action::SetPreset(4), &mut state, &headset);

        assert_eq!(outcome, Outcome::Continue);
        assert_eq!(state, before);
        assert!(headset.calls().is_empty());
    }

    #[test]
    fn preset_changes_are_debounced_like_other_level_changes() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);
        let mut writer = SidetoneWriter::new(state.sidetone);

        super::apply_action(Action::SetPreset(4), &mut state, &mut writer);
        super::apply_action(Action::SetPreset(1), &mut state, &mut writer);

        assert_eq!(state.sidetone, 32);
        assert!(headset.calls().is_empty());
        assert_eq!(writer.pending(), Some(32));

        assert!(writer.flush(&mut state, &headset));
        assert_eq!(headset.calls(), vec![32]);
    }

    #[test]
    fn saved_config_updates_ui_presets() {
        let mut state = ui_state(10);
        let config = Config {
            presets: [1, 2, 3, 4, 5],
            ..Config::default()
        };

        apply_saved_config(&mut state, &config);

        assert_eq!(state.presets, [1, 2, 3, 4, 5]);
        assert_eq!(state.sidetone, 10);
    }

    // -- apply_action: recording and failure behaviour ---------------------

    #[test]
    fn every_changed_level_is_written_in_order() {
        let headset = MockHeadset::available();
        let mut state = ui_state(50);

        apply_action(Action::IncBy10, &mut state, &headset);
        apply_action(Action::DecBy1, &mut state, &headset);
        apply_action(Action::DecBy10, &mut state, &headset);
        apply_action(Action::SetFull, &mut state, &headset);
        apply_action(Action::SetNone, &mut state, &headset);

        assert_eq!(state.sidetone, 0);
        assert_eq!(headset.calls(), vec![60, 59, 49, 128, 0]);
    }

    #[test]
    fn set_sidetone_level_clamps_above_max() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);
        let mut writer = SidetoneWriter::new(state.sidetone);

        set_sidetone_level(&mut state, &mut writer, 200);
        writer.flush(&mut state, &headset);

        assert_eq!(state.sidetone, SIDETONE_MAX);
        assert_eq!(headset.calls(), vec![SIDETONE_MAX]);
    }

    // -- debounce writer ---------------------------------------------------

    #[test]
    fn rapid_increments_collapse_into_one_write() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);
        let mut writer = SidetoneWriter::new(state.sidetone);

        for _ in 0..5 {
            super::apply_action(Action::IncBy1, &mut state, &mut writer);
        }

        assert_eq!(state.sidetone, 15);
        assert!(headset.calls().is_empty());
        assert_eq!(writer.pending(), Some(15));

        assert!(writer.flush(&mut state, &headset));
        assert_eq!(headset.calls(), vec![15]);
        assert_eq!(writer.pending(), None);
    }

    #[test]
    fn returning_to_the_written_level_skips_the_write() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);
        let mut writer = SidetoneWriter::new(state.sidetone);

        super::apply_action(Action::IncBy1, &mut state, &mut writer);
        super::apply_action(Action::DecBy1, &mut state, &mut writer);

        assert_eq!(state.sidetone, 10);
        assert_eq!(writer.pending(), Some(10));
        assert!(!writer.flush(&mut state, &headset));
        assert!(headset.calls().is_empty());
        assert_eq!(writer.pending(), None);
    }

    #[test]
    fn flush_records_errors_and_success_clears_them() {
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let mut state = ui_state(10);
        let mut writer = SidetoneWriter::new(state.sidetone);

        super::apply_action(Action::IncBy1, &mut state, &mut writer);
        assert!(writer.flush(&mut state, &headset));
        assert_eq!(headset.calls(), vec![11]);
        assert_eq!(
            state.last_error.as_deref(),
            Some("headsetcontrol exited with status 1")
        );

        headset.fail_set = false;
        super::apply_action(Action::IncBy1, &mut state, &mut writer);
        assert!(writer.flush(&mut state, &headset));
        assert_eq!(headset.calls(), vec![11, 12]);
        assert_eq!(state.last_error, None);
    }

    #[test]
    fn flush_without_pending_write_does_nothing() {
        let headset = MockHeadset::available();
        let mut state = ui_state(128);
        let mut writer = SidetoneWriter::new(state.sidetone);

        super::apply_action(Action::IncBy1, &mut state, &mut writer);

        assert!(!writer.has_pending());
        assert!(!writer.flush(&mut state, &headset));
        assert!(headset.calls().is_empty());
        assert_eq!(state.sidetone, 128);
    }

    #[test]
    fn flush_skips_unsupported_devices() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);
        state.has_sidetone = false;
        let mut writer = SidetoneWriter::new(state.sidetone);
        writer.request(20);

        assert!(!writer.flush(&mut state, &headset));
        assert!(headset.calls().is_empty());
        assert_eq!(state.sidetone, 10);
        assert_eq!(writer.pending(), None);
    }

    #[test]
    fn syncing_the_baseline_avoids_rewriting_a_reported_level() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);
        let mut writer = SidetoneWriter::new(10);
        writer.sync_baseline(50);

        writer.request(50);
        assert!(!writer.flush(&mut state, &headset));
        assert!(headset.calls().is_empty());

        writer.request(51);
        assert!(writer.flush(&mut state, &headset));
        assert_eq!(headset.calls(), vec![51]);
    }

    #[test]
    fn write_due_respects_debounce_and_max_latency() {
        let first = Instant::now();

        assert!(!write_due(first, first, first + Duration::from_millis(59)));
        assert!(write_due(first, first, first + WRITE_DEBOUNCE));

        let late_change = first + Duration::from_millis(180);
        assert!(!write_due(
            first,
            late_change,
            first + WRITE_MAX_LATENCY - Duration::from_millis(1)
        ));
        assert!(write_due(first, late_change, first + WRITE_MAX_LATENCY));
    }

    #[test]
    fn backend_failure_still_updates_state() {
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let mut state = ui_state(10);

        let outcome = apply_action(Action::DecBy1, &mut state, &headset);

        assert_eq!(outcome, Outcome::Continue);
        assert_eq!(state.sidetone, 9);
        assert_eq!(headset.calls(), vec![9]);
        assert_eq!(
            state.last_error.as_deref(),
            Some("headsetcontrol exited with status 1")
        );
    }

    #[test]
    fn backend_failure_still_updates_state_for_absolute_actions() {
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let mut state = ui_state(10);

        apply_action(Action::SetFull, &mut state, &headset);

        assert_eq!(state.sidetone, 128);
        assert_eq!(headset.calls(), vec![128]);
        assert!(state.last_error.is_some());
    }

    #[test]
    fn a_successful_write_clears_a_previous_error() {
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let mut state = ui_state(10);

        apply_action(Action::IncBy1, &mut state, &headset);
        assert!(state.last_error.is_some());

        headset.fail_set = false;
        apply_action(Action::IncBy1, &mut state, &headset);

        assert_eq!(state.last_error, None);
    }

    #[test]
    fn a_noop_write_keeps_a_previous_error_visible() {
        let headset = MockHeadset::available();
        let mut state = ui_state(0);
        state.last_error = Some("previous failure".to_string());

        apply_action(Action::SetNone, &mut state, &headset);

        // Nothing was written, so the old error is still relevant.
        assert_eq!(state.last_error.as_deref(), Some("previous failure"));
    }

    // -- apply_action: non-level actions -----------------------------------

    #[test]
    fn toggle_verbose_flips_flag_and_continues() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);

        assert_eq!(
            apply_action(Action::ToggleVerbose, &mut state, &headset),
            Outcome::Continue
        );
        assert!(state.verbose_mode);

        assert_eq!(
            apply_action(Action::ToggleVerbose, &mut state, &headset),
            Outcome::Continue
        );
        assert!(!state.verbose_mode);

        assert!(headset.calls().is_empty());
        assert_eq!(state.sidetone, 10);
    }

    #[test]
    fn config_opens_config_without_backend_calls() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);

        let outcome = apply_action(Action::Config, &mut state, &headset);

        assert_eq!(outcome, Outcome::OpenConfig);
        assert!(headset.calls().is_empty());
        assert_eq!(state, ui_state(10));
    }

    #[test]
    fn device_opens_device_modal_without_backend_calls() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);

        let outcome = apply_action(Action::Device, &mut state, &headset);

        assert_eq!(outcome, Outcome::OpenDevice);
        assert!(headset.calls().is_empty());
        assert_eq!(state, ui_state(10));
    }

    #[test]
    fn pick_device_opens_picker_without_backend_calls() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);

        let outcome = apply_action(Action::PickDevice, &mut state, &headset);

        assert_eq!(outcome, Outcome::OpenPicker);
        assert!(headset.calls().is_empty());
        assert_eq!(state, ui_state(10));
    }

    #[test]
    fn help_opens_help_overlay_without_backend_calls() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);

        let outcome = apply_action(Action::Help, &mut state, &headset);

        assert_eq!(outcome, Outcome::OpenHelp);
        assert!(headset.calls().is_empty());
        assert_eq!(state, ui_state(10));
    }

    #[test]
    fn quit_returns_quit_without_backend_calls() {
        let headset = MockHeadset::available();
        let mut state = ui_state(10);

        let outcome = apply_action(Action::Quit, &mut state, &headset);

        assert_eq!(outcome, Outcome::Quit);
        assert!(headset.calls().is_empty());
        assert_eq!(state, ui_state(10));
    }

    #[test]
    fn none_continues_without_changing_state() {
        let headset = MockHeadset::available();
        let mut state = ui_state(42);
        let before = state.clone();

        let outcome = apply_action(Action::None, &mut state, &headset);

        assert_eq!(outcome, Outcome::Continue);
        assert_eq!(state, before);
        assert!(headset.calls().is_empty());
    }

    // -- format_minutes ----------------------------------------------------

    #[test]
    fn format_minutes_renders_compact_durations() {
        assert_eq!(format_minutes(0), "0m");
        assert_eq!(format_minutes(1), "1m");
        assert_eq!(format_minutes(45), "45m");
        assert_eq!(format_minutes(59), "59m");
        assert_eq!(format_minutes(60), "1h 0m");
        assert_eq!(format_minutes(144), "2h 24m");
        assert_eq!(format_minutes(302), "5h 2m");
    }

    #[test]
    fn format_minutes_handles_large_values() {
        assert_eq!(format_minutes(u32::MAX), "71582788h 15m");
    }

    // -- initial_level -----------------------------------------------------

    #[test]
    fn initial_level_prefers_the_device_reading() {
        assert_eq!(initial_level(Some(30), Some(40), 50), 30);
    }

    #[test]
    fn initial_level_falls_back_to_the_saved_level() {
        assert_eq!(initial_level(None, Some(40), 50), 40);
    }

    #[test]
    fn initial_level_falls_back_to_the_default() {
        assert_eq!(initial_level(None, None, 50), 50);
    }

    #[test]
    fn initial_level_can_be_zero() {
        assert_eq!(initial_level(Some(0), Some(40), 50), 0);
        assert_eq!(initial_level(None, Some(0), 50), 0);
        assert_eq!(initial_level(None, None, 0), 0);
    }

    #[test]
    fn initial_level_clamps_the_default() {
        assert_eq!(initial_level(None, None, 200), SIDETONE_MAX);
    }

    // -- saved_level -------------------------------------------------------

    #[test]
    fn saved_level_missing_file_is_none() {
        let dir = temp_dir();

        assert_eq!(saved_level(&dir.path().join("missing")), None);
    }

    #[test]
    fn saved_level_reads_a_written_level() {
        let dir = temp_dir();
        let path = dir.path().join("level");
        std::fs::write(&path, "72").unwrap();

        assert_eq!(saved_level(&path), Some(72));
    }

    #[test]
    fn saved_level_ignores_surrounding_whitespace() {
        let dir = temp_dir();
        let path = dir.path().join("level");
        std::fs::write(&path, " 72\n").unwrap();

        assert_eq!(saved_level(&path), Some(72));
    }

    #[test]
    fn saved_level_accepts_boundaries() {
        let dir = temp_dir();
        let path = dir.path().join("level");

        std::fs::write(&path, "0").unwrap();
        assert_eq!(saved_level(&path), Some(0));

        std::fs::write(&path, "128").unwrap();
        assert_eq!(saved_level(&path), Some(SIDETONE_MAX));
    }

    #[test]
    fn saved_level_clamps_out_of_range_values() {
        let dir = temp_dir();
        let path = dir.path().join("level");

        std::fs::write(&path, "200").unwrap();
        assert_eq!(saved_level(&path), Some(SIDETONE_MAX));

        std::fs::write(&path, "60000").unwrap();
        assert_eq!(saved_level(&path), Some(SIDETONE_MAX));
    }

    #[test]
    fn saved_level_rejects_garbage() {
        let dir = temp_dir();
        let path = dir.path().join("level");

        for content in ["", "abc", "-1", "1.5", "on"] {
            std::fs::write(&path, content).unwrap();
            assert_eq!(saved_level(&path), None, "{content:?}");
        }
    }

    // -- save_level --------------------------------------------------------

    #[test]
    fn save_level_writes_the_number() {
        let dir = temp_dir();
        let path = dir.path().join("level");

        save_level(&path, 64).unwrap();

        assert_eq!(read(&path), "64");
        assert_eq!(saved_level(&path), Some(64));
    }

    #[test]
    fn save_level_clamps_above_max() {
        let dir = temp_dir();
        let path = dir.path().join("level");

        save_level(&path, 200).unwrap();

        assert_eq!(read(&path), SIDETONE_MAX.to_string());
    }

    #[test]
    fn save_level_creates_nested_directories() {
        let dir = temp_dir();
        let path = dir.path().join("a").join("b").join("level");

        save_level(&path, 12).unwrap();

        assert!(path.exists());
        assert_eq!(saved_level(&path), Some(12));
    }

    #[test]
    fn save_level_overwrites_existing_content() {
        let dir = temp_dir();
        let path = dir.path().join("level");
        std::fs::write(&path, "garbage").unwrap();

        save_level(&path, 0).unwrap();

        assert_eq!(read(&path), "0");
    }

    // -- toggle_state ------------------------------------------------------

    #[test]
    fn toggle_state_missing_file_is_off() {
        let dir = temp_dir();

        assert!(!toggle_state(&dir.path().join("missing")));
    }

    #[test]
    fn toggle_state_on_is_true() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "on").unwrap();

        assert!(toggle_state(&path));
    }

    #[test]
    fn toggle_state_off_is_false() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "off").unwrap();

        assert!(!toggle_state(&path));
    }

    #[test]
    fn toggle_state_ignores_surrounding_whitespace_and_newlines() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "  on\n\t ").unwrap();

        assert!(toggle_state(&path));
    }

    #[test]
    fn toggle_state_unrelated_content_is_false() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "maybe").unwrap();

        assert!(!toggle_state(&path));
    }

    #[test]
    fn toggle_state_empty_file_is_false() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "").unwrap();

        assert!(!toggle_state(&path));
    }

    #[test]
    fn toggle_state_is_case_sensitive() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "ON").unwrap();

        assert!(!toggle_state(&path));
    }

    // -- toggle_sidetone ---------------------------------------------------

    #[test]
    fn toggle_sidetone_without_default_returns_off_when_missing() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        let headset = MockHeadset::available();

        let result = toggle_sidetone(&headset, 0, &path).unwrap();

        assert!(!result);
        assert!(headset.calls().is_empty());
        assert!(!path.exists());
    }

    #[test]
    fn toggle_sidetone_without_default_returns_on_and_keeps_file() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "on").unwrap();
        let headset = MockHeadset::available();

        let result = toggle_sidetone(&headset, 0, &path).unwrap();

        assert!(result);
        assert!(headset.calls().is_empty());
        assert_eq!(read(&path), "on");
    }

    #[test]
    fn toggle_sidetone_when_off_writes_default_and_marks_on() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "off").unwrap();
        let headset = MockHeadset::available();

        let result = toggle_sidetone(&headset, 50, &path).unwrap();

        assert!(result);
        assert_eq!(headset.calls(), vec![50]);
        assert_eq!(read(&path), "on");
    }

    #[test]
    fn toggle_sidetone_when_missing_writes_default_and_marks_on() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        let headset = MockHeadset::available();

        let result = toggle_sidetone(&headset, 64, &path).unwrap();

        assert!(result);
        assert_eq!(headset.calls(), vec![64]);
        assert_eq!(read(&path), "on");
    }

    #[test]
    fn toggle_sidetone_when_on_writes_zero_and_marks_off() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "on").unwrap();
        let headset = MockHeadset::available();

        let result = toggle_sidetone(&headset, 50, &path).unwrap();

        assert!(!result);
        assert_eq!(headset.calls(), vec![0]);
        assert_eq!(read(&path), "off");
    }

    #[test]
    fn toggle_sidetone_skips_writes_without_sidetone_support() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        let headset = MockHeadset::new(Ok(status(false)));

        let result = toggle_sidetone(&headset, 50, &path).unwrap();

        assert!(!result);
        assert!(headset.calls().is_empty());
        assert!(!path.exists());
    }

    #[test]
    fn toggle_sidetone_fails_closed_when_status_errors() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "on").unwrap();
        let headset = MockHeadset::missing();

        let result = toggle_sidetone(&headset, 50, &path).unwrap();

        assert!(result);
        assert!(headset.calls().is_empty());
        assert_eq!(read(&path), "on");
    }

    #[test]
    fn toggle_sidetone_twice_returns_to_start() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        let headset = MockHeadset::available();

        assert!(toggle_sidetone(&headset, 60, &path).unwrap());
        assert!(!toggle_sidetone(&headset, 60, &path).unwrap());
        assert!(toggle_sidetone(&headset, 60, &path).unwrap());

        assert_eq!(headset.calls(), vec![60, 0, 60]);
        assert_eq!(read(&path), "on");
    }

    #[test]
    fn toggle_sidetone_clamps_default_above_max() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        let headset = MockHeadset::available();

        toggle_sidetone(&headset, 200, &path).unwrap();

        assert_eq!(headset.calls(), vec![SIDETONE_MAX]);
        assert_eq!(read(&path), "on");
    }

    #[test]
    fn toggle_sidetone_backend_failure_returns_error_for_off() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "off").unwrap();
        let mut headset = MockHeadset::available();
        headset.fail_set = true;

        let error = toggle_sidetone(&headset, 40, &path).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::Other);
        assert_eq!(headset.calls(), vec![40]);
        assert_eq!(read(&path), "off");
    }

    #[test]
    fn toggle_sidetone_backend_failure_keeps_on_state() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "on").unwrap();
        let mut headset = MockHeadset::available();
        headset.fail_set = true;

        assert!(toggle_sidetone(&headset, 40, &path).is_err());
        assert_eq!(read(&path), "on");
    }

    #[test]
    fn toggle_sidetone_creates_missing_parent_directories() {
        let dir = temp_dir();
        let path = dir.path().join("nested").join("deeper").join("state");
        let headset = MockHeadset::available();

        let result = toggle_sidetone(&headset, 30, &path).unwrap();

        assert!(result);
        assert!(path.exists());
        assert_eq!(read(&path), "on");
    }

    // -- change_sidetone ---------------------------------------------------

    #[test]
    fn change_sidetone_increase_clamps_and_persists() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        save_level(&level_path, 120).unwrap();
        let headset = MockHeadset::available();

        let outcome = change_sidetone(
            &headset,
            SidetoneChange::Increase(20),
            &config_with_default(0),
            &level_path,
            &state_path,
        )
        .unwrap();

        assert_eq!(outcome, SidetoneChangeOutcome::Changed(SIDETONE_MAX));
        assert_eq!(headset.calls(), vec![SIDETONE_MAX]);
        assert_eq!(saved_level(&level_path), Some(SIDETONE_MAX));
        assert_eq!(read(&state_path), "on");
    }

    #[test]
    fn change_sidetone_decrease_clamps_to_zero_and_marks_off() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        save_level(&level_path, 5).unwrap();
        save_toggle_state(&state_path, true).unwrap();
        let headset = MockHeadset::available();

        let outcome = change_sidetone(
            &headset,
            SidetoneChange::Decrease(10),
            &config_with_default(0),
            &level_path,
            &state_path,
        )
        .unwrap();

        assert_eq!(outcome, SidetoneChangeOutcome::Changed(0));
        assert_eq!(headset.calls(), vec![0]);
        assert_eq!(saved_level(&level_path), Some(0));
        assert_eq!(read(&state_path), "off");
    }

    #[test]
    fn change_sidetone_set_writes_the_absolute_level() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        save_level(&level_path, 10).unwrap();
        let headset = MockHeadset::available();

        let outcome = change_sidetone(
            &headset,
            SidetoneChange::Set(64),
            &config_with_default(0),
            &level_path,
            &state_path,
        )
        .unwrap();

        assert_eq!(outcome, SidetoneChangeOutcome::Changed(64));
        assert_eq!(headset.calls(), vec![64]);
        assert_eq!(saved_level(&level_path), Some(64));
        assert_eq!(read(&state_path), "on");
    }

    #[test]
    fn change_sidetone_clamps_absolute_values_above_max() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        let headset = MockHeadset::available();

        let outcome = change_sidetone(
            &headset,
            SidetoneChange::Set(200),
            &config_with_default(0),
            &level_path,
            &state_path,
        )
        .unwrap();

        assert_eq!(outcome, SidetoneChangeOutcome::Changed(SIDETONE_MAX));
        assert_eq!(headset.calls(), vec![SIDETONE_MAX]);
    }

    #[test]
    fn change_sidetone_starts_from_the_configured_default() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        let headset = MockHeadset::available();

        let outcome = change_sidetone(
            &headset,
            SidetoneChange::Increase(5),
            &config_with_default(30),
            &level_path,
            &state_path,
        )
        .unwrap();

        assert_eq!(outcome, SidetoneChangeOutcome::Changed(35));
        assert_eq!(headset.calls(), vec![35]);
        assert_eq!(saved_level(&level_path), Some(35));
    }

    #[test]
    fn change_sidetone_prefers_the_reported_level_over_saved_and_default() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        save_level(&level_path, 10).unwrap();
        let headset = MockHeadset::readable_sidetone(50);

        let outcome = change_sidetone(
            &headset,
            SidetoneChange::Increase(1),
            &config_with_default(20),
            &level_path,
            &state_path,
        )
        .unwrap();

        assert_eq!(outcome, SidetoneChangeOutcome::Changed(51));
        assert_eq!(headset.calls(), vec![51]);
        assert_eq!(saved_level(&level_path), Some(51));
    }

    #[test]
    fn change_sidetone_at_the_limit_is_a_noop() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        save_level(&level_path, SIDETONE_MAX).unwrap();
        let headset = MockHeadset::available();

        let outcome = change_sidetone(
            &headset,
            SidetoneChange::Increase(1),
            &config_with_default(0),
            &level_path,
            &state_path,
        )
        .unwrap();

        assert_eq!(outcome, SidetoneChangeOutcome::Unchanged(SIDETONE_MAX));
        assert!(headset.calls().is_empty());
        assert!(!state_path.exists());
    }

    #[test]
    fn change_sidetone_decrease_at_zero_is_a_noop() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        let headset = MockHeadset::available();

        let outcome = change_sidetone(
            &headset,
            SidetoneChange::Decrease(5),
            &config_with_default(0),
            &level_path,
            &state_path,
        )
        .unwrap();

        assert_eq!(outcome, SidetoneChangeOutcome::Unchanged(0));
        assert!(headset.calls().is_empty());
        assert!(!level_path.exists());
        assert!(!state_path.exists());
    }

    #[test]
    fn change_sidetone_skips_devices_without_sidetone_support() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        let headset = MockHeadset::new(Ok(status(false)));

        let outcome = change_sidetone(
            &headset,
            SidetoneChange::Increase(10),
            &config_with_default(30),
            &level_path,
            &state_path,
        )
        .unwrap();

        assert_eq!(outcome, SidetoneChangeOutcome::Unsupported);
        assert!(headset.calls().is_empty());
        assert!(!level_path.exists());
        assert!(!state_path.exists());
    }

    #[test]
    fn change_sidetone_fails_when_status_is_unavailable() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        let headset = MockHeadset::missing();

        let error = change_sidetone(
            &headset,
            SidetoneChange::Increase(1),
            &config_with_default(30),
            &level_path,
            &state_path,
        )
        .unwrap_err();

        assert_eq!(error.to_string(), "no supported headset found");
        assert!(headset.calls().is_empty());
        assert!(!level_path.exists());
        assert!(!state_path.exists());
    }

    #[test]
    fn change_sidetone_backend_failure_keeps_persisted_state() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        save_level(&level_path, 10).unwrap();
        save_toggle_state(&state_path, false).unwrap();
        let mut headset = MockHeadset::available();
        headset.fail_set = true;

        let error = change_sidetone(
            &headset,
            SidetoneChange::Increase(1),
            &config_with_default(0),
            &level_path,
            &state_path,
        )
        .unwrap_err();

        assert_eq!(error.to_string(), "headsetcontrol exited with status 1");
        assert_eq!(headset.calls(), vec![11]);
        assert_eq!(saved_level(&level_path), Some(10));
        assert_eq!(read(&state_path), "off");
    }

    #[test]
    fn change_sidetone_propagates_persistence_failures() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");
        std::fs::create_dir(&state_path).unwrap();
        let headset = MockHeadset::available();

        let result = change_sidetone(
            &headset,
            SidetoneChange::Set(40),
            &config_with_default(0),
            &level_path,
            &state_path,
        );

        assert!(result.is_err());
        assert_eq!(headset.calls(), vec![40]);
    }

    // -- save_sidetone_state -----------------------------------------------

    #[test]
    fn save_sidetone_state_writes_level_and_on_state() {
        let dir = temp_dir();
        let level_path = dir.path().join("nested").join("level");
        let state_path = dir.path().join("nested").join("state");

        save_sidetone_state(&level_path, &state_path, 64).unwrap();

        assert_eq!(read(&level_path), "64");
        assert_eq!(read(&state_path), "on");
    }

    #[test]
    fn save_sidetone_state_marks_zero_as_off() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");

        save_sidetone_state(&level_path, &state_path, 0).unwrap();

        assert_eq!(read(&level_path), "0");
        assert_eq!(read(&state_path), "off");
    }

    #[test]
    fn save_sidetone_state_clamps_above_max() {
        let dir = temp_dir();
        let level_path = dir.path().join("level");
        let state_path = dir.path().join("state");

        save_sidetone_state(&level_path, &state_path, 200).unwrap();

        assert_eq!(read(&level_path), SIDETONE_MAX.to_string());
        assert_eq!(read(&state_path), "on");
    }

    // -- save_toggle_state -------------------------------------------------

    #[test]
    fn save_toggle_state_writes_on() {
        let dir = temp_dir();
        let path = dir.path().join("state");

        save_toggle_state(&path, true).unwrap();

        assert_eq!(read(&path), "on");
    }

    #[test]
    fn save_toggle_state_writes_off() {
        let dir = temp_dir();
        let path = dir.path().join("state");

        save_toggle_state(&path, false).unwrap();

        assert_eq!(read(&path), "off");
    }

    #[test]
    fn save_toggle_state_creates_nested_directories() {
        let dir = temp_dir();
        let path = dir.path().join("a").join("b").join("c").join("state");

        save_toggle_state(&path, true).unwrap();

        assert!(path.exists());
        assert_eq!(read(&path), "on");
    }

    #[test]
    fn save_toggle_state_overwrites_existing_content() {
        let dir = temp_dir();
        let path = dir.path().join("state");
        std::fs::write(&path, "on\n").unwrap();

        save_toggle_state(&path, false).unwrap();
        assert_eq!(read(&path), "off");

        save_toggle_state(&path, true).unwrap();
        assert_eq!(read(&path), "on");
    }

    #[test]
    fn load_device_states_infers_equalizer_mode_from_old_files() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));

        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nequalizer_curve = [0.0, 2.0, -2.0]\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        assert_eq!(
            states.get(active).unwrap().equalizer_mode,
            Some(EqualizerMode::Custom)
        );
        assert_eq!(
            states.get(active).unwrap().equalizer_curve,
            Some(vec![0.0, 2.0, -2.0])
        );

        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nparametric_equalizer = [{ freq = 1000, gain = 2.0, q = 1.0, kind = \"peaking\" }]\n",
        )
        .unwrap();
        let states = load_device_states(&path, active);
        assert_eq!(
            states.get(active).unwrap().equalizer_mode,
            Some(EqualizerMode::Parametric)
        );

        // Both drafts present: curve wins as the more specific old marker.
        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nequalizer_curve = [0.0]\nparametric_equalizer = [{ freq = 1000, gain = 2.0, q = 1.0, kind = \"peaking\" }]\n",
        )
        .unwrap();
        assert_eq!(
            load_device_states(&path, active)
                .get(active)
                .unwrap()
                .equalizer_mode,
            Some(EqualizerMode::Custom)
        );

        std::fs::write(&path, "[devices.\"f00b:a00c\"]\nequalizer_preset = 2\n").unwrap();
        assert_eq!(
            load_device_states(&path, active)
                .get(active)
                .unwrap()
                .equalizer_mode,
            Some(EqualizerMode::Preset)
        );

        std::fs::write(&path, "equalizer_curve = [1.0, 1.0]\n").unwrap();
        assert_eq!(
            load_device_states(&path, active)
                .get(active)
                .unwrap()
                .equalizer_mode,
            Some(EqualizerMode::Custom)
        );
    }

    #[test]
    fn load_device_states_keeps_explicit_equalizer_mode_and_drafts() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let active = Some(DeviceId::new(0xf00b, 0xa00c));
        std::fs::write(
            &path,
            "[devices.\"f00b:a00c\"]\nequalizer_mode = \"preset\"\nequalizer_curve = [0.0, 0.5]\nparametric_equalizer = [{ freq = 1000, gain = 2.0, q = 1.0, kind = \"peaking\" }]\nvolume_limiter = true\n",
        )
        .unwrap();

        let states = load_device_states(&path, active);
        let state = states.get(active).unwrap();
        assert_eq!(state.equalizer_mode, Some(EqualizerMode::Preset));
        assert_eq!(state.equalizer_curve, Some(vec![0.0, 0.5]));
        assert_eq!(state.parametric_equalizer.as_ref().unwrap().len(), 1);
        assert_eq!(state.volume_limiter, Some(true));
    }

    #[test]
    fn write_equalizer_helpers_update_mode_and_preserve_drafts() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let headset = MockHeadset::available();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        let bands = [0.0, 2.0, 4.0, 2.0, 0.0, -2.0];
        let parametric = vec![ParametricBand {
            freq: 1000,
            gain: 2.0,
            q: 1.0,
            kind: crate::equalizer::ParametricKind::Peaking,
        }];

        write_equalizer_curve(&headset, &bands, &mut states, device, &path).unwrap();
        assert_eq!(*headset.equalizer_calls.borrow(), vec![bands.to_vec()]);
        let cached = states.get(device).unwrap();
        assert_eq!(cached.equalizer_curve, Some(bands.to_vec()));
        assert_eq!(cached.equalizer_mode, Some(EqualizerMode::Custom));

        write_parametric_equalizer(&headset, &parametric, &mut states, device, &path).unwrap();
        assert_eq!(
            *headset.parametric_equalizer_calls.borrow(),
            vec![parametric.clone()]
        );
        let cached = states.get(device).unwrap();
        assert_eq!(cached.parametric_equalizer, Some(parametric.clone()));
        assert_eq!(cached.equalizer_mode, Some(EqualizerMode::Parametric));
        // Drafts survive mode switches.
        assert_eq!(cached.equalizer_curve, Some(bands.to_vec()));

        write_equalizer_preset(&headset, 1, &mut states, device, &path).unwrap();
        assert_eq!(*headset.equalizer_preset_calls.borrow(), vec![1]);
        let cached = states.get(device).unwrap();
        assert_eq!(cached.equalizer_mode, Some(EqualizerMode::Preset));
        assert_eq!(cached.equalizer_curve, Some(bands.to_vec()));
        assert_eq!(cached.parametric_equalizer, Some(parametric.clone()));

        let reloaded = load_device_states(&path, device);
        assert_eq!(reloaded.get(device), Some(cached));
    }

    #[test]
    fn write_volume_limiter_persists_and_rolls_back_on_failure() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        let headset = MockHeadset::available();

        write_volume_limiter(&headset, true, &mut states, device, &path).unwrap();
        assert_eq!(*headset.volume_limiter_calls.borrow(), vec![true]);
        assert_eq!(states.get(device).unwrap().volume_limiter, Some(true));
        assert_eq!(
            load_device_states(&path, device)
                .get(device)
                .unwrap()
                .volume_limiter,
            Some(true)
        );

        let mut failing = MockHeadset::available();
        failing.fail_set = true;
        let before = read(&path);
        assert!(write_volume_limiter(&failing, false, &mut states, device, &path).is_err());
        assert_eq!(states.get(device).unwrap().volume_limiter, Some(true));
        assert_eq!(read(&path), before);
    }

    #[test]
    fn equalizer_write_failures_and_save_failures_roll_back() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let mut states = DeviceStates::default();
        states.devices.insert(
            device_key(device),
            DeviceState {
                equalizer_curve: Some(vec![1.0, 1.0]),
                equalizer_mode: Some(EqualizerMode::Preset),
                ..DeviceState::default()
            },
        );
        let snapshot = states.clone();

        let mut failing = MockHeadset::available();
        failing.fail_set = true;
        assert!(write_equalizer_curve(&failing, &[2.0, 2.0], &mut states, device, &path).is_err());
        assert!(
            write_parametric_equalizer(
                &failing,
                &[ParametricBand {
                    freq: 1000,
                    gain: 0.0,
                    q: 1.0,
                    kind: crate::equalizer::ParametricKind::Peaking,
                }],
                &mut states,
                device,
                &path
            )
            .is_err()
        );
        assert_eq!(states, snapshot);
        assert!(!path.exists());

        let failing_path = dir.path().join("directory-in-the-way");
        std::fs::create_dir(&failing_path).unwrap();
        let headset = MockHeadset::available();
        let error =
            write_equalizer_curve(&headset, &[2.0, 2.0], &mut states, device, &failing_path)
                .unwrap_err();
        assert!(error.contains("could not save device state"), "{error}");
        assert_eq!(states, snapshot);

        let error = write_parametric_equalizer(
            &headset,
            &[ParametricBand {
                freq: 1000,
                gain: 0.0,
                q: 1.0,
                kind: crate::equalizer::ParametricKind::Peaking,
            }],
            &mut states,
            device,
            &failing_path,
        )
        .unwrap_err();
        assert!(error.contains("could not save device state"), "{error}");
        assert_eq!(states, snapshot);

        let error =
            write_equalizer_preset(&headset, 1, &mut states, device, &failing_path).unwrap_err();
        assert!(error.contains("could not save device state"), "{error}");
        assert_eq!(states, snapshot);
    }

    #[test]
    fn apply_custom_profile_snaps_gains_writes_and_updates_cache() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let info = EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        let status = status_with_equalizer(Some(info));
        let headset = MockHeadset::new(Ok(status.clone()));
        let profile = EqProfile::Custom(vec![0.3, 20.0, -20.0]);
        let mut states = DeviceStates::default();

        let applied = apply_equalizer_profile(
            &headset,
            "Bass",
            &profile,
            &status,
            &mut states,
            device,
            &path,
        )
        .unwrap();

        assert_eq!(
            applied,
            AppliedEqProfile {
                kind: "custom",
                bands: 3
            }
        );
        assert_eq!(
            *headset.equalizer_calls.borrow(),
            vec![vec![0.5, 12.0, -12.0]]
        );
        let cached = states.get(device).unwrap();
        assert_eq!(cached.equalizer_curve, Some(vec![0.5, 12.0, -12.0]));
        assert_eq!(cached.equalizer_mode, Some(EqualizerMode::Custom));
        assert_eq!(
            load_device_states(&path, device)
                .get(device)
                .unwrap()
                .equalizer_curve,
            Some(vec![0.5, 12.0, -12.0])
        );
    }

    #[test]
    fn apply_parametric_profile_writes_bands_and_updates_mode() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let info = EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        let status = status_with_equalizer(Some(info));
        let headset = MockHeadset::new(Ok(status.clone()));
        let bands = vec![
            parametric_band(250, -2.0, 1.0, ParametricKind::LowShelf),
            parametric_band(1000, 3.0, 2.0, ParametricKind::Peaking),
        ];
        let profile = EqProfile::Parametric(bands.clone());
        let mut states = DeviceStates::default();
        states.entry(device).equalizer_curve = Some(vec![1.0, 1.0, 1.0]);

        let applied = apply_equalizer_profile(
            &headset,
            "Vocal",
            &profile,
            &status,
            &mut states,
            device,
            &path,
        )
        .unwrap();

        assert_eq!(
            applied,
            AppliedEqProfile {
                kind: "parametric",
                bands: 2
            }
        );
        assert_eq!(
            *headset.parametric_equalizer_calls.borrow(),
            vec![bands.clone()]
        );
        let cached = states.get(device).unwrap();
        assert_eq!(cached.parametric_equalizer, Some(bands.clone()));
        assert_eq!(cached.equalizer_mode, Some(EqualizerMode::Parametric));
        assert_eq!(cached.equalizer_curve, Some(vec![1.0, 1.0, 1.0]));
        assert_eq!(
            load_device_states(&path, device)
                .get(device)
                .unwrap()
                .parametric_equalizer,
            Some(bands)
        );
    }

    #[test]
    fn apply_custom_profile_without_metadata_reports_clear_error() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let status = status_with_capabilities(&["equalizer"], None);
        let headset = MockHeadset::new(Ok(status.clone()));
        let profile = EqProfile::Custom(vec![1.0, 2.0, 3.0]);
        let mut states = DeviceStates::default();

        let error = apply_equalizer_profile(
            &headset,
            "Bass",
            &profile,
            &status,
            &mut states,
            device,
            &path,
        )
        .unwrap_err();

        assert!(error.contains("Profile \"Bass\""), "{error}");
        assert!(
            error.contains("does not report equalizer information"),
            "{error}"
        );
        assert!(headset.equalizer_calls.borrow().is_empty());
        assert_eq!(states, DeviceStates::default());
        assert!(!path.exists());
    }

    #[test]
    fn apply_custom_profile_requires_equalizer_capability() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let info = EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        let status = status_with_capabilities(&["parametric equalizer"], Some(info));
        let headset = MockHeadset::new(Ok(status.clone()));
        let profile = EqProfile::Custom(vec![1.0, 2.0, 3.0]);
        let mut states = DeviceStates::default();
        states.entry(device).equalizer_mode = Some(EqualizerMode::Preset);
        let snapshot = states.clone();

        let error = apply_equalizer_profile(
            &headset,
            "Bass",
            &profile,
            &status,
            &mut states,
            device,
            &path,
        )
        .unwrap_err();

        assert!(error.contains("Profile \"Bass\""), "{error}");
        assert!(
            error.contains("does not support the \"equalizer\" capability"),
            "{error}"
        );
        assert!(headset.equalizer_calls.borrow().is_empty());
        assert_eq!(states, snapshot);
        assert!(!path.exists());
    }

    #[test]
    fn apply_parametric_profile_requires_parametric_equalizer_capability() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let info = EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        let status = status_with_capabilities(&["equalizer"], Some(info));
        let headset = MockHeadset::new(Ok(status.clone()));
        let profile = EqProfile::Parametric(vec![parametric_band(
            250,
            -2.0,
            1.0,
            ParametricKind::LowShelf,
        )]);
        let mut states = DeviceStates::default();
        states.entry(device).equalizer_mode = Some(EqualizerMode::Preset);
        let snapshot = states.clone();

        let error = apply_equalizer_profile(
            &headset,
            "Vocal",
            &profile,
            &status,
            &mut states,
            device,
            &path,
        )
        .unwrap_err();

        assert!(error.contains("Profile \"Vocal\""), "{error}");
        assert!(
            error.contains("does not support the \"parametric equalizer\" capability"),
            "{error}"
        );
        assert!(headset.parametric_equalizer_calls.borrow().is_empty());
        assert_eq!(states, snapshot);
        assert!(!path.exists());
    }

    #[test]
    fn apply_profile_validation_failure_names_profile_and_leaves_cache_untouched() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let info = EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        let status = status_with_equalizer(Some(info));
        let headset = MockHeadset::new(Ok(status.clone()));
        let mut states = DeviceStates::default();
        states.entry(device).equalizer_mode = Some(EqualizerMode::Preset);
        let snapshot = states.clone();

        let error = apply_equalizer_profile(
            &headset,
            "Short",
            &EqProfile::Custom(vec![0.0, 0.0]),
            &status,
            &mut states,
            device,
            &path,
        )
        .unwrap_err();
        assert!(error.contains("Profile \"Short\""), "{error}");
        assert!(error.contains("needs 3 bands"), "{error}");

        let loud = EqProfile::Parametric(vec![parametric_band(
            1000,
            20.0,
            1.0,
            ParametricKind::Peaking,
        )]);
        let error =
            apply_equalizer_profile(&headset, "Loud", &loud, &status, &mut states, device, &path)
                .unwrap_err();
        assert!(error.contains("Profile \"Loud\""), "{error}");
        assert!(error.contains("gain"), "{error}");

        assert!(headset.equalizer_calls.borrow().is_empty());
        assert!(headset.parametric_equalizer_calls.borrow().is_empty());
        assert_eq!(states, snapshot);
        assert!(!path.exists());
    }

    #[test]
    fn apply_profile_write_failure_leaves_cache_unchanged() {
        let dir = temp_dir();
        let path = dir.path().join("device-state");
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let info = EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        let status = status_with_equalizer(Some(info));
        let mut headset = MockHeadset::new(Ok(status.clone()));
        headset.fail_set = true;
        let mut states = DeviceStates::default();
        states.entry(device).equalizer_curve = Some(vec![1.0, 1.0, 1.0]);
        states.entry(device).equalizer_mode = Some(EqualizerMode::Preset);
        let snapshot = states.clone();

        let error = apply_equalizer_profile(
            &headset,
            "Bass",
            &EqProfile::Custom(vec![2.0, 2.0, 2.0]),
            &status,
            &mut states,
            device,
            &path,
        )
        .unwrap_err();

        assert!(
            error.contains("headsetcontrol exited with status 1"),
            "{error}"
        );
        assert_eq!(states, snapshot);
        assert!(!path.exists());
    }

    #[test]
    fn apply_profile_cache_save_failure_rolls_back_state() {
        let dir = temp_dir();
        let failing_path = dir.path().join("state-is-a-directory");
        std::fs::create_dir(&failing_path).unwrap();
        let device = Some(DeviceId::new(0xf00b, 0xa00c));
        let info = EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        let status = status_with_equalizer(Some(info));
        let headset = MockHeadset::new(Ok(status.clone()));
        let mut states = DeviceStates::default();
        states.entry(device).equalizer_curve = Some(vec![1.0, 1.0, 1.0]);
        let snapshot = states.clone();

        let error = apply_equalizer_profile(
            &headset,
            "Bass",
            &EqProfile::Custom(vec![2.0, 2.0, 2.0]),
            &status,
            &mut states,
            device,
            &failing_path,
        )
        .unwrap_err();

        assert!(error.contains("could not save device state"), "{error}");
        assert_eq!(states, snapshot);
        assert_eq!(*headset.equalizer_calls.borrow(), vec![vec![2.0, 2.0, 2.0]]);
    }
}
