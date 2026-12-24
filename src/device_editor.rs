//! In-TUI device controls modal.
//!
//! The modal shows only the controls and readings the connected device
//! supports. Lights, light color, notification sound, voice prompts, volume,
//! volume limiter, ANC, the equalizer hub with preset cycling and custom and
//! parametric equalizer editors, microphone controls, power-off time,
//! Bluetooth and ANC startup/button controls are writable; microphone status
//! is read-only. Chatmix is read-only and not shown here.

use crate::app::{
    BT_CALL_VOLUME_MAX, DEFAULT_MIC_MUTE_LED_BRIGHTNESS, DEFAULT_MIC_VOLUME, DEFAULT_VOLUME,
    INACTIVE_TIME_MAX, MIC_MUTE_LED_MAX, MIC_VOLUME_MAX, UiState, device_key,
};
use crate::color_picker::{ColorPicker, ColorPickerAction, ColorPickerLayout};
use crate::eq_profiles::{
    self, EqProfile, EqProfiles, MAX_PROFILE_NAME_CHARS, validate_custom_profile,
    validate_parametric_profile, validate_profile_name,
};
use crate::equalizer::{
    EqualizerInfo, EqualizerMode, ParametricBand, ParametricKind, validate_equalizer_curve,
    validate_parametric_bands,
};
use crate::headset::{AncButtonModes, AncMode, AncStartupMode, NoiseFilter, Rgb, SIDETONE_MAX};
use crate::input::PAGE_STEP;
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;
use std::path::{Path, PathBuf};

/// Default shown for Bluetooth call volume when the cache has no value.
pub const DEFAULT_BT_CALL_VOLUME: u8 = 50;

/// Fallback light color shown and compared when the cache has none.
pub const DEFAULT_LIGHT_COLOR: Rgb = Rgb::new(255, 255, 255);

/// Message shown when the hex color input cannot be parsed.
pub const LIGHT_COLOR_ERROR: &str = "Light color must be 6 hex digits";

/// Upper bound for parametric equalizer bands (guards against typos).
pub const MAX_PARAMETRIC_BANDS: usize = 16;
/// Frequency bounds enforced by the parametric editor.
pub const PARAMETRIC_FREQ_MIN: u16 = 20;
pub const PARAMETRIC_FREQ_MAX: u16 = 20_000;
/// Q bounds enforced by the parametric editor.
pub const PARAMETRIC_Q_MIN: f64 = 0.1;
pub const PARAMETRIC_Q_MAX: f64 = 20.0;

/// Fallback gain metadata used by the parametric editor when device info is missing.
const PARAMETRIC_FALLBACK_GAIN_INFO: EqualizerInfo = EqualizerInfo {
    bands: 1,
    baseline: 0.0,
    step: 0.5,
    min: -12.0,
    max: 12.0,
};

/// Warning shown when leaving an equalizer editor with unsaved changes.
pub const UNSAVED_CHANGES_WARNING: &str = "Unsaved changes — F2 apply, Esc again to discard";

/// Maximum number of undo snapshots kept per equalizer editor.
pub const UNDO_HISTORY_LIMIT: usize = 16;

fn has_shortcut_modifier(modifiers: KeyModifiers) -> bool {
    modifiers.intersects(
        KeyModifiers::CONTROL
            | KeyModifiers::ALT
            | KeyModifiers::SUPER
            | KeyModifiers::HYPER
            | KeyModifiers::META,
    )
}

/// Inline prompt used while saving an equalizer profile with `F5`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProfilePrompt {
    Name { buffer: String },
    ConfirmOverwrite { name: String },
}

impl ProfilePrompt {
    fn name() -> Self {
        Self::Name {
            buffer: String::new(),
        }
    }

    pub(crate) fn text(&self) -> String {
        match self {
            Self::Name { buffer } => format!("Profile name: [{buffer}_]"),
            Self::ConfirmOverwrite { name } => format!("Overwrite profile \"{name}\"?"),
        }
    }

    pub(crate) fn footer_hint(&self) -> &'static str {
        match self {
            Self::Name { .. } => "Enter save • Esc cancel",
            Self::ConfirmOverwrite { .. } => "Enter/y overwrite • Esc/n cancel",
        }
    }

    fn handle_key<F>(&mut self, code: KeyCode, exists: F) -> Result<ProfilePromptOutcome, String>
    where
        F: Fn(&str) -> bool,
    {
        match self {
            Self::Name { buffer } => match code {
                KeyCode::Char(character) => {
                    if character.is_control() {
                        return Err("Profile name cannot contain control characters".to_string());
                    }
                    if buffer.chars().count() >= MAX_PROFILE_NAME_CHARS {
                        return Err(format!(
                            "Profile name must be at most {MAX_PROFILE_NAME_CHARS} characters"
                        ));
                    }
                    buffer.push(character);
                    Ok(ProfilePromptOutcome::Continue)
                }
                KeyCode::Backspace => {
                    buffer.pop();
                    Ok(ProfilePromptOutcome::Continue)
                }
                KeyCode::Enter => {
                    let name = validate_profile_name(buffer)?;
                    if exists(&name) {
                        *self = Self::ConfirmOverwrite { name };
                        Ok(ProfilePromptOutcome::Continue)
                    } else {
                        Ok(ProfilePromptOutcome::Save(name))
                    }
                }
                KeyCode::Esc => Ok(ProfilePromptOutcome::Cancel),
                _ => Ok(ProfilePromptOutcome::Continue),
            },
            Self::ConfirmOverwrite { name } => match code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                    Ok(ProfilePromptOutcome::Save(name.clone()))
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    Ok(ProfilePromptOutcome::Cancel)
                }
                _ => Ok(ProfilePromptOutcome::Continue),
            },
        }
    }
}

enum ProfilePromptOutcome {
    Continue,
    Cancel,
    Save(String),
}

/// Load-overlay state shared by both equalizer editors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProfileOverlay {
    selected: usize,
    delete_confirm: Option<String>,
}

impl ProfileOverlay {
    fn new() -> Self {
        Self {
            selected: 0,
            delete_confirm: None,
        }
    }

    pub(crate) fn selected(&self) -> usize {
        self.selected
    }

    pub(crate) fn delete_confirm(&self) -> Option<&str> {
        self.delete_confirm.as_deref()
    }

    fn clamp(&mut self, total: usize) {
        if total == 0 {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(total - 1);
        }
    }

    fn handle_key(&mut self, code: KeyCode, names: &[String]) -> ProfileOverlayAction {
        let total = names.len();
        self.clamp(total);
        if let Some(name) = self.delete_confirm.clone() {
            return match code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                    self.delete_confirm = None;
                    ProfileOverlayAction::Delete(name)
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.delete_confirm = None;
                    ProfileOverlayAction::Continue
                }
                _ => ProfileOverlayAction::Continue,
            };
        }

        match code {
            KeyCode::Up | KeyCode::BackTab => {
                if total > 0 {
                    self.selected = (self.selected.min(total - 1) + total - 1) % total;
                }
                ProfileOverlayAction::Continue
            }
            KeyCode::Down | KeyCode::Tab => {
                if total > 0 {
                    self.selected = (self.selected.min(total - 1) + 1) % total;
                }
                ProfileOverlayAction::Continue
            }
            KeyCode::PageUp => {
                if total > 0 {
                    self.selected = self.selected.min(total - 1).saturating_sub(PAGE_STEP);
                }
                ProfileOverlayAction::Continue
            }
            KeyCode::PageDown => {
                if total > 0 {
                    self.selected = (self.selected.min(total - 1) + PAGE_STEP).min(total - 1);
                }
                ProfileOverlayAction::Continue
            }
            KeyCode::Home => {
                self.selected = 0;
                ProfileOverlayAction::Continue
            }
            KeyCode::End => {
                self.selected = total.saturating_sub(1);
                ProfileOverlayAction::Continue
            }
            KeyCode::Enter => match names.get(self.selected) {
                Some(name) => ProfileOverlayAction::Load(name.clone()),
                None => ProfileOverlayAction::Continue,
            },
            KeyCode::Char('d') | KeyCode::Delete => match names.get(self.selected) {
                Some(name) => {
                    self.delete_confirm = Some(name.clone());
                    ProfileOverlayAction::Continue
                }
                None => ProfileOverlayAction::Continue,
            },
            KeyCode::Esc => ProfileOverlayAction::Close,
            _ => ProfileOverlayAction::Continue,
        }
    }
}

enum ProfileOverlayAction {
    Continue,
    Close,
    Load(String),
    Delete(String),
}

/// One available row in the device controls modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceRow {
    Lights,
    LightColor,
    NotificationSound,
    VoicePrompts,
    Volume,
    VolumeLimiter,
    Anc,
    Equalizer,
    MicVolume,
    NoiseFilter,
    RotateToMute,
    MicMuteLedBrightness,
    InactiveTime,
    BtWhenPoweredOn,
    BtCallVolume,
    AncStartupMode,
    AncButtonModes,
    Mic,
    MicAttached,
}

impl DeviceRow {
    fn numeric_label(self) -> Option<&'static str> {
        match self {
            DeviceRow::Volume => Some("Volume"),
            DeviceRow::MicVolume => Some("Mic volume"),
            DeviceRow::InactiveTime => Some("Inactive time"),
            DeviceRow::BtCallVolume => Some("BT call volume"),
            _ => None,
        }
    }

    fn numeric_max(self) -> Option<u8> {
        match self {
            DeviceRow::Volume => Some(SIDETONE_MAX),
            DeviceRow::MicVolume => Some(MIC_VOLUME_MAX),
            DeviceRow::InactiveTime => Some(INACTIVE_TIME_MAX),
            DeviceRow::BtCallVolume => Some(BT_CALL_VOLUME_MAX),
            _ => None,
        }
    }
}

/// What the event loop should do after the device modal handled a key.
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceOutcome {
    Continue,
    Close,
    /// The user asked to write this lights state to the device.
    SetLights(bool),
    /// The user asked to write this volume level to the device.
    SetVolume(u8),
    /// The user asked to write this volume limiter state to the device.
    SetVolumeLimiter(bool),
    /// The user asked to write this ANC mode to the device.
    SetAnc(AncMode),
    /// The user asked to write this equalizer preset index to the device.
    SetEqualizerPreset(u8),
    /// The user asked to write this microphone volume level to the device.
    SetMicVolume(u8),
    /// The user asked to write this microphone noise filter to the device.
    SetNoiseFilter(NoiseFilter),
    /// The user asked to write this rotate-to-mute setting to the device.
    SetRotateToMute(bool),
    /// The user asked to write this microphone mute LED brightness to the
    /// device.
    SetMicMuteLedBrightness(u8),
    /// The user asked to write this RGB light color to the device.
    SetLightColor(Rgb),
    /// The user asked to write this notification sound setting to the device.
    SetNotificationSound(bool),
    /// The user asked to write this voice prompt setting to the device.
    SetVoicePrompts(bool),
    /// The user asked to write this idle power-off time to the device.
    SetInactiveTime(u8),
    /// The user asked to write this Bluetooth-when-powered-on setting.
    SetBtWhenPoweredOn(bool),
    /// The user asked to write this Bluetooth call volume to the device.
    SetBtCallVolume(u8),
    /// The user asked to write this ANC startup mode to the device.
    SetAncStartupMode(AncStartupMode),
    /// The user asked to write these ANC button modes to the device.
    SetAncButtonModes(AncButtonModes),
    /// The user asked to write this custom equalizer curve to the device.
    SetEqualizerCurve(Vec<f64>),
    /// The user asked to write this parametric equalizer to the device.
    SetParametricEqualizer(Vec<ParametricBand>),
}

/// Draft state for the ANC button modes subview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonModesEditor {
    modes: AncButtonModes,
    selected: usize,
}

impl ButtonModesEditor {
    /// Checkbox labels in display and `--anc-button-modes` arg order.
    pub const LABELS: [&'static str; 3] = ["Off", "Noise cancelling", "Ambient"];

    pub fn selected(&self) -> usize {
        self.selected
    }

    #[cfg(test)]
    pub fn modes(&self) -> AncButtonModes {
        self.modes
    }

    pub fn is_checked(&self, index: usize) -> bool {
        match index {
            0 => self.modes.off,
            1 => self.modes.anc,
            2 => self.modes.ambient,
            _ => false,
        }
    }

    fn toggle_selected(&mut self) {
        match self.selected {
            0 => self.modes.off = !self.modes.off,
            1 => self.modes.anc = !self.modes.anc,
            2 => self.modes.ambient = !self.modes.ambient,
            _ => {}
        }
    }

    fn next(&mut self, total: usize) {
        if total > 0 {
            self.selected = (self.selected + 1) % total;
        }
    }

    fn previous(&mut self, total: usize) {
        if total > 0 {
            self.selected = (self.selected + total - 1) % total;
        }
    }
}

/// Which screen of the device modal is currently active.
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceView {
    List,
    AncButtonModes(ButtonModesEditor),
    EqualizerHub(EqualizerHub),
    EqualizerCurve(CustomEqEditor),
    Parametric(ParametricEditor),
}

/// Available equalizer modes in the hub subview and the selected mode index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EqualizerHub {
    modes: Vec<EqualizerMode>,
    selected: usize,
}

impl EqualizerHub {
    /// Modes available from the device capabilities, in hub order.
    pub fn modes(&self) -> &[EqualizerMode] {
        &self.modes
    }

    /// Index of the selected mode in `modes()`.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Currently selected mode, or `None` when no modes are available.
    pub fn selected_mode(&self) -> Option<EqualizerMode> {
        self.modes.get(self.selected).copied()
    }

    fn next(&mut self) {
        let total = self.modes.len();
        if total == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(total - 1);
        self.selected = (current + 1) % total;
    }

    fn previous(&mut self) {
        let total = self.modes.len();
        if total == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(total - 1);
        self.selected = (current + total - 1) % total;
    }

    fn page_down(&mut self) {
        let total = self.modes.len();
        if total == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(total - 1);
        self.selected = (current + PAGE_STEP).min(total - 1);
    }

    fn page_up(&mut self) {
        let total = self.modes.len();
        if total == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(total - 1);
        self.selected = current.saturating_sub(PAGE_STEP);
    }
}

/// Gain numeric input attached to one custom equalizer band.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CustomGainInput {
    band: usize,
    value: DecimalInput,
}

/// Draft state of the custom equalizer band editor.
#[derive(Debug, Clone, PartialEq)]
pub struct CustomEqEditor {
    pub info: EqualizerInfo,
    pub bands: Vec<f64>,
    selected: usize,
    input: Option<CustomGainInput>,
    original: Box<[f64]>,
    history: Vec<Vec<f64>>,
    discard_warned: bool,
    profile_prompt: Option<ProfilePrompt>,
    profile_overlay: Option<ProfileOverlay>,
}

impl CustomEqEditor {
    fn new(info: EqualizerInfo, bands: Vec<f64>) -> Self {
        Self {
            info,
            original: bands.clone().into_boxed_slice(),
            bands,
            selected: 0,
            input: None,
            history: Vec::new(),
            discard_warned: false,
            profile_prompt: None,
            profile_overlay: None,
        }
    }

    pub(crate) fn profile_prompt(&self) -> Option<&ProfilePrompt> {
        self.profile_prompt.as_ref()
    }

    pub(crate) fn profile_overlay(&self) -> Option<&ProfileOverlay> {
        self.profile_overlay.as_ref()
    }

    fn load_profile(&mut self, bands: Vec<f64>) {
        self.input = None;
        self.discard_warned = false;
        if self.bands != bands {
            let snapshot = self.bands.clone();
            self.bands = bands;
            self.push_history(snapshot);
        }
        if self.bands.is_empty() {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(self.bands.len() - 1);
        }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Whether the draft differs from the values loaded when the editor opened.
    pub fn is_dirty(&self) -> bool {
        self.bands.as_slice() != self.original.as_ref()
    }

    pub fn is_editing(&self) -> bool {
        self.input.is_some()
    }

    pub fn edit_buffer(&self) -> Option<&str> {
        self.input.as_ref().map(|input| input.value.buffer())
    }

    fn push_history(&mut self, snapshot: Vec<f64>) {
        if self.history.len() == UNDO_HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.history.push(snapshot);
    }

    fn adjust_selected(&mut self, steps: f64) {
        let Some(value) = self.bands.get(self.selected).copied() else {
            return;
        };
        let next = self.info.snap_gain(value + steps * self.info.step);
        if next == value {
            return;
        }
        let snapshot = self.bands.clone();
        self.bands[self.selected] = next;
        self.push_history(snapshot);
    }

    fn start_input(&mut self) {
        let Some(value) = self.bands.get(self.selected).copied() else {
            return;
        };
        self.input = Some(CustomGainInput {
            band: self.selected,
            value: DecimalInput::new(format_number(value)),
        });
    }

    fn edit_char(&mut self, character: char) -> Result<(), String> {
        let Some(input) = self.input.as_mut() else {
            return Ok(());
        };
        input.value.push(character)
    }

    fn backspace(&mut self) {
        if let Some(input) = self.input.as_mut() {
            input.value.backspace();
        }
    }

    fn confirm_input(&mut self) -> Result<(), String> {
        let Some(input) = self.input.as_ref() else {
            return Ok(());
        };
        let value = input.value.parse("Gain")?;
        let band_index = input.band;
        self.input = None;
        let Some(current) = self.bands.get(band_index).copied() else {
            return Ok(());
        };
        let next = self.info.snap_gain(value);
        if next == current {
            return Ok(());
        }
        let snapshot = self.bands.clone();
        self.bands[band_index] = next;
        self.push_history(snapshot);
        Ok(())
    }

    fn reset_selected(&mut self) {
        let baseline = self.info.clamp_gain(self.info.baseline);
        let Some(value) = self.bands.get(self.selected).copied() else {
            return;
        };
        if value == baseline {
            return;
        }
        let snapshot = self.bands.clone();
        self.bands[self.selected] = baseline;
        self.push_history(snapshot);
    }

    fn reset_all(&mut self) {
        let baseline = self.info.clamp_gain(self.info.baseline);
        if self.bands.iter().all(|value| *value == baseline) {
            return;
        }
        let snapshot = self.bands.clone();
        self.bands.fill(baseline);
        self.push_history(snapshot);
    }

    fn undo(&mut self) -> bool {
        let Some(snapshot) = self.history.pop() else {
            return false;
        };
        self.bands = snapshot;
        if self.bands.is_empty() {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(self.bands.len() - 1);
        }
        true
    }
}

/// Fields of a parametric band that can be selected in the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParametricField {
    Freq,
    Gain,
    Q,
    Kind,
}

impl ParametricField {
    pub const ALL: [Self; 4] = [Self::Freq, Self::Gain, Self::Q, Self::Kind];

    pub fn label(self) -> &'static str {
        match self {
            Self::Freq => "Frequency",
            Self::Gain => "Gain",
            Self::Q => "Q",
            Self::Kind => "Type",
        }
    }
}

/// Inline decimal editor shared by the numeric device rows.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NumericEdit {
    row: DeviceRow,
    buffer: String,
    /// True when the buffer was prefilled with Enter and the next digit should
    /// replace it instead of appending.
    fresh: bool,
}

impl NumericEdit {
    fn label(&self) -> &'static str {
        self.row.numeric_label().unwrap_or("Value")
    }

    fn max(&self) -> u8 {
        self.row.numeric_max().unwrap_or(0)
    }

    fn validation_message(&self) -> String {
        format!("{} must be between 0 and {}", self.label(), self.max())
    }
}

/// Reusable decimal input buffer shared by the numeric equalizer fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DecimalInput {
    buffer: String,
    fresh: bool,
}

impl DecimalInput {
    pub(crate) fn new(buffer: impl Into<String>) -> Self {
        Self {
            buffer: buffer.into(),
            fresh: true,
        }
    }

    pub(crate) fn buffer(&self) -> &str {
        &self.buffer
    }

    /// Append one typed character, rejecting invalid input without altering
    /// the buffer. The first edit replaces a freshly prefilled value.
    pub(crate) fn push(&mut self, character: char) -> Result<(), String> {
        let current = if self.fresh { "" } else { self.buffer.as_str() };
        if !character.is_ascii_digit() {
            match character {
                '-' if current.is_empty() => {}
                '-' => return Err("'-' is only allowed at the start".to_string()),
                '.' if current.contains('.') => {
                    return Err("Only one decimal point is allowed".to_string());
                }
                '.' => {}
                _ => {
                    return Err(format!(
                        "Invalid character '{character}' — use digits, '-' and '.'"
                    ));
                }
            }
        }
        if self.fresh {
            self.buffer.clear();
            self.fresh = false;
        }
        self.buffer.push(character);
        Ok(())
    }

    pub(crate) fn backspace(&mut self) {
        self.buffer.pop();
        self.fresh = false;
    }

    pub(crate) fn parse(&self, label: &str) -> Result<f64, String> {
        self.buffer
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or_else(|| format!("Invalid {label} value"))
    }
}

#[derive(Debug, Clone, PartialEq)]
struct NumericInput {
    band: usize,
    field: ParametricField,
    value: DecimalInput,
}

/// Undo snapshot for the parametric editor, including the selected band.
#[derive(Debug, Clone, PartialEq)]
struct ParametricSnapshot {
    bands: Vec<ParametricBand>,
    selected_band: usize,
}

/// Draft state of the structured parametric equalizer editor.
#[derive(Debug, Clone, PartialEq)]
pub struct ParametricEditor {
    pub info: Option<EqualizerInfo>,
    pub bands: Vec<ParametricBand>,
    selected_band: usize,
    selected_field: usize,
    input: Option<NumericInput>,
    original: Box<[ParametricBand]>,
    history: Vec<ParametricSnapshot>,
    discard_warned: bool,
    profile_prompt: Option<ProfilePrompt>,
    profile_overlay: Option<ProfileOverlay>,
}

impl ParametricEditor {
    fn new(info: Option<EqualizerInfo>, bands: Vec<ParametricBand>) -> Self {
        Self {
            info,
            original: bands.clone().into_boxed_slice(),
            bands,
            selected_band: 0,
            selected_field: 0,
            input: None,
            history: Vec::new(),
            discard_warned: false,
            profile_prompt: None,
            profile_overlay: None,
        }
    }

    pub(crate) fn profile_prompt(&self) -> Option<&ProfilePrompt> {
        self.profile_prompt.as_ref()
    }

    pub(crate) fn profile_overlay(&self) -> Option<&ProfileOverlay> {
        self.profile_overlay.as_ref()
    }

    fn load_profile(&mut self, bands: Vec<ParametricBand>) {
        self.input = None;
        self.discard_warned = false;
        if self.bands != bands {
            let snapshot = self.snapshot();
            self.bands = bands;
            self.push_history(snapshot);
        }
        if self.bands.is_empty() {
            self.selected_band = 0;
        } else {
            self.selected_band = self.selected_band.min(self.bands.len() - 1);
        }
    }

    pub fn selected_band(&self) -> usize {
        self.selected_band
    }

    /// Whether the draft differs from the bands loaded when the editor opened.
    pub fn is_dirty(&self) -> bool {
        self.bands.as_slice() != self.original.as_ref()
    }

    fn snapshot(&self) -> ParametricSnapshot {
        ParametricSnapshot {
            bands: self.bands.clone(),
            selected_band: self.selected_band,
        }
    }

    fn push_history(&mut self, snapshot: ParametricSnapshot) {
        if self.history.len() == UNDO_HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.history.push(snapshot);
    }

    fn undo(&mut self) -> bool {
        let Some(snapshot) = self.history.pop() else {
            return false;
        };
        self.bands = snapshot.bands;
        if self.bands.is_empty() {
            self.selected_band = 0;
        } else {
            self.selected_band = snapshot.selected_band.min(self.bands.len() - 1);
        }
        true
    }

    pub fn selected_field(&self) -> ParametricField {
        ParametricField::ALL[self.selected_field]
    }

    pub fn is_editing(&self) -> bool {
        self.input.is_some()
    }

    pub fn edit_buffer(&self) -> Option<&str> {
        self.input.as_ref().map(|input| input.value.buffer())
    }

    fn gain_info(&self) -> EqualizerInfo {
        self.info.unwrap_or(PARAMETRIC_FALLBACK_GAIN_INFO)
    }

    fn next_band(&mut self) {
        let total = self.bands.len();
        if total == 0 {
            self.selected_band = 0;
            return;
        }
        self.selected_band = (self.selected_band.min(total - 1) + 1) % total;
    }

    fn previous_band(&mut self) {
        let total = self.bands.len();
        if total == 0 {
            self.selected_band = 0;
            return;
        }
        let current = self.selected_band.min(total - 1);
        self.selected_band = (current + total - 1) % total;
    }

    fn next_field(&mut self) {
        self.selected_field = (self.selected_field + 1) % ParametricField::ALL.len();
    }

    fn previous_field(&mut self) {
        self.selected_field =
            (self.selected_field + ParametricField::ALL.len() - 1) % ParametricField::ALL.len();
    }

    fn adjust_selected(&mut self, direction: i8, coarse: bool) {
        let field = self.selected_field();
        let gain_info = self.gain_info();
        let before = self.snapshot();
        let Some(band) = self.bands.get_mut(self.selected_band) else {
            return;
        };
        match field {
            ParametricField::Freq => {
                band.freq = if coarse {
                    coarse_frequency(band.freq, direction)
                } else {
                    step_frequency(band.freq, direction)
                };
            }
            ParametricField::Gain => {
                let steps = if coarse { 5.0 } else { 1.0 };
                band.gain =
                    gain_info.snap_gain(band.gain + f64::from(direction) * steps * gain_info.step);
            }
            ParametricField::Q => {
                band.q = adjust_q(band.q, direction, coarse);
            }
            ParametricField::Kind => {
                if !coarse {
                    band.kind = if direction > 0 {
                        band.kind.next()
                    } else {
                        band.kind.previous()
                    };
                }
            }
        }
        if self.bands != before.bands {
            self.push_history(before);
        }
    }

    fn cycle_selected_kind(&mut self) {
        if self.selected_band >= self.bands.len() {
            return;
        }
        let before = self.snapshot();
        if let Some(band) = self.bands.get_mut(self.selected_band) {
            band.kind = band.kind.next();
        }
        if self.bands != before.bands {
            self.push_history(before);
        }
    }

    fn start_input(&mut self) {
        let Some(band) = self.bands.get(self.selected_band) else {
            return;
        };
        let field = self.selected_field();
        let buffer = match field {
            ParametricField::Freq => band.freq.to_string(),
            ParametricField::Gain => format_number(band.gain),
            ParametricField::Q => format_number(band.q),
            ParametricField::Kind => return,
        };
        self.input = Some(NumericInput {
            band: self.selected_band,
            field,
            value: DecimalInput::new(buffer),
        });
    }

    fn edit_char(&mut self, character: char) -> Result<(), String> {
        let Some(input) = self.input.as_mut() else {
            return Ok(());
        };
        input.value.push(character)
    }

    fn backspace(&mut self) {
        if let Some(input) = self.input.as_mut() {
            input.value.backspace();
        }
    }

    fn confirm_input(&mut self) -> Result<(), String> {
        let Some(input) = self.input.as_ref() else {
            return Ok(());
        };
        let value = input.value.parse(input.field.label())?;
        let field = input.field;
        let band_index = input.band;
        let gain_info = self.gain_info();
        self.input = None;
        let before = self.snapshot();
        let Some(band) = self.bands.get_mut(band_index) else {
            return Ok(());
        };
        match field {
            ParametricField::Freq => {
                let clamped = value
                    .clamp(
                        f64::from(PARAMETRIC_FREQ_MIN),
                        f64::from(PARAMETRIC_FREQ_MAX),
                    )
                    .round();
                band.freq = clamped as u16;
            }
            ParametricField::Gain => {
                band.gain = gain_info.snap_gain(value);
            }
            ParametricField::Q => {
                band.q = normalize_f64(value.clamp(PARAMETRIC_Q_MIN, PARAMETRIC_Q_MAX));
            }
            ParametricField::Kind => {}
        }
        if self.bands != before.bands {
            self.push_history(before);
        }
        Ok(())
    }

    fn add_band(&mut self) -> Option<String> {
        if self.bands.len() >= MAX_PARAMETRIC_BANDS {
            return Some(format!(
                "Parametric EQ supports at most {MAX_PARAMETRIC_BANDS} bands"
            ));
        }
        let selected = if self.bands.is_empty() {
            0
        } else {
            self.selected_band.min(self.bands.len() - 1)
        };
        let frequency = new_band_frequency(&self.bands, selected);
        let mut band = default_parametric_band(self.info.as_ref());
        band.freq = frequency;
        let snapshot = self.snapshot();
        let insert_at = if self.bands.is_empty() {
            0
        } else {
            selected + 1
        };
        self.bands.insert(insert_at, band);
        self.selected_band = insert_at;
        self.push_history(snapshot);
        None
    }

    fn delete_selected(&mut self) -> Option<String> {
        if self.bands.len() <= 1 {
            return Some("Parametric EQ needs at least one band".to_string());
        }
        let snapshot = self.snapshot();
        let selected = self.selected_band.min(self.bands.len() - 1);
        self.bands.remove(selected);
        self.selected_band = if selected >= self.bands.len() {
            self.bands.len() - 1
        } else {
            selected
        };
        self.push_history(snapshot);
        None
    }

    fn sort_bands(&mut self) {
        if self.bands.len() <= 1 {
            return;
        }
        let selected = self.selected_band.min(self.bands.len() - 1);
        let before = self.bands.clone();
        let mut order: Vec<usize> = (0..self.bands.len()).collect();
        order.sort_by_key(|&index| self.bands[index].freq);
        let sorted: Vec<ParametricBand> = order
            .iter()
            .map(|&index| self.bands[index].clone())
            .collect();
        if sorted == self.bands {
            return;
        }
        let selected_index = order
            .iter()
            .position(|&index| index == selected)
            .unwrap_or(0);
        self.bands = sorted;
        self.selected_band = selected_index;
        self.push_history(ParametricSnapshot {
            bands: before,
            selected_band: selected,
        });
    }
}

/// Persisted profile store and file context for the current device.
#[derive(Debug, Clone, PartialEq)]
struct ProfileContext {
    profiles: EqProfiles,
    device_key: String,
    path: Option<PathBuf>,
    /// False when the loaded file had warnings and must not be overwritten.
    writable: bool,
}

impl Default for ProfileContext {
    fn default() -> Self {
        Self {
            profiles: EqProfiles::default(),
            device_key: String::new(),
            path: None,
            writable: true,
        }
    }
}

/// State of the device controls modal.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceEditor {
    pub device_name: String,
    pub capabilities: Vec<String>,
    pub mic_muted: Option<bool>,
    pub mic_attached: Option<bool>,
    pub lights_on: bool,
    /// Locally remembered RGB light color; `None` displays as white.
    pub light_color: Option<Rgb>,
    pub notification_sound: bool,
    pub voice_prompts: bool,
    /// Volume displayed in the modal (status read wins over the local cache).
    pub volume: u8,
    /// Volume read reported by the device, when available.
    pub volume_reported: Option<u8>,
    pub volume_limiter: bool,
    pub anc_mode: AncMode,
    pub equalizer_presets: Vec<String>,
    pub equalizer_presets_count: Option<u8>,
    /// Selected equalizer preset index (0-based, matching `-p`).
    pub equalizer_preset: u8,
    /// Microphone gain level displayed in the modal.
    pub mic_volume: u8,
    /// Microphone noise filter displayed in the modal.
    pub noise_filter: NoiseFilter,
    /// Whether raising the boom arm mutes the microphone.
    pub rotate_to_mute: bool,
    /// Microphone mute LED brightness displayed in the modal.
    pub mic_mute_led_brightness: u8,
    /// Idle power-off time in minutes; `0` means never.
    pub inactive_time: u8,
    pub bt_when_powered_on: bool,
    pub bt_call_volume: u8,
    pub anc_startup_mode: AncStartupMode,
    pub anc_button_modes: AncButtonModes,
    pub equalizer_info: Option<EqualizerInfo>,
    pub equalizer_preset_curves: Vec<Vec<f64>>,
    pub equalizer_curve: Option<Vec<f64>>,
    pub parametric_equalizer: Option<Vec<ParametricBand>>,
    pub equalizer_mode: Option<EqualizerMode>,
    numeric_edit: Option<NumericEdit>,
    view: DeviceView,
    color_picker: Option<ColorPicker>,
    selected: usize,
    profile_context: Box<ProfileContext>,
    pub message: Option<String>,
}

impl DeviceEditor {
    /// Build a modal from a device snapshot and the remembered lights state.
    pub fn new(
        device_name: impl Into<String>,
        capabilities: Vec<String>,
        mic_muted: Option<bool>,
        mic_attached: Option<bool>,
        lights_on: bool,
    ) -> Self {
        Self {
            device_name: device_name.into(),
            capabilities,
            mic_muted,
            mic_attached,
            lights_on,
            light_color: None,
            notification_sound: false,
            voice_prompts: false,
            volume: DEFAULT_VOLUME,
            volume_reported: None,
            volume_limiter: false,
            anc_mode: AncMode::default(),
            equalizer_presets: Vec::new(),
            equalizer_presets_count: None,
            equalizer_preset: 0,
            mic_volume: DEFAULT_MIC_VOLUME,
            noise_filter: NoiseFilter::default(),
            rotate_to_mute: false,
            mic_mute_led_brightness: DEFAULT_MIC_MUTE_LED_BRIGHTNESS,
            inactive_time: 0,
            bt_when_powered_on: false,
            bt_call_volume: DEFAULT_BT_CALL_VOLUME,
            anc_startup_mode: AncStartupMode::default(),
            anc_button_modes: AncButtonModes::default(),
            equalizer_info: None,
            equalizer_preset_curves: Vec::new(),
            equalizer_curve: None,
            parametric_equalizer: None,
            equalizer_mode: None,
            numeric_edit: None,
            view: DeviceView::List,
            color_picker: None,
            selected: 0,
            profile_context: Box::new(ProfileContext::default()),
            message: None,
        }
    }

    /// Build a modal from the current UI state.
    pub fn from_state(state: &UiState) -> Self {
        let mut editor = Self::new(
            state.device_name.clone(),
            state.capabilities.clone(),
            state.mic_muted,
            state.mic_attached,
            state.lights_on,
        );
        editor.volume = state.current_volume();
        editor.volume_reported = state.reported_volume;
        editor.volume_limiter = state.device_state.volume_limiter.unwrap_or(false);
        editor.anc_mode = state.current_anc();
        editor.equalizer_presets = state.equalizer_presets.clone();
        editor.equalizer_presets_count = state.equalizer_presets_count;
        editor.equalizer_preset = state.device_state.equalizer_preset.unwrap_or(0);
        editor.mic_volume = state.current_mic_volume();
        editor.noise_filter = state.current_noise_filter();
        editor.rotate_to_mute = state.current_rotate_to_mute();
        editor.mic_mute_led_brightness = state.current_mic_mute_led_brightness();
        editor.inactive_time = state
            .device_state
            .inactive_time
            .unwrap_or(0)
            .min(INACTIVE_TIME_MAX);
        editor.bt_when_powered_on = state.device_state.bt_when_powered_on.unwrap_or(false);
        editor.bt_call_volume = state
            .device_state
            .bt_call_volume
            .unwrap_or(DEFAULT_BT_CALL_VOLUME)
            .min(BT_CALL_VOLUME_MAX);
        editor.anc_startup_mode = state.device_state.anc_startup_mode.unwrap_or_default();
        editor.anc_button_modes = state.device_state.anc_button_modes.unwrap_or_default();
        editor.light_color = state.device_state.light_color;
        editor.notification_sound = state.device_state.notification_sound.unwrap_or(false);
        editor.voice_prompts = state.device_state.voice_prompts.unwrap_or(false);
        editor.equalizer_info = state.equalizer_info;
        editor.equalizer_preset_curves = state.equalizer_preset_curves.clone();
        editor.equalizer_curve = state.device_state.equalizer_curve.clone();
        editor.parametric_equalizer = state.device_state.parametric_equalizer.clone();
        editor.equalizer_mode = state.device_state.equalizer_mode;
        editor.profile_context.device_key = device_key(state.device_id);
        editor
    }

    /// Load saved profiles for `device_key` from `path`.
    ///
    /// Returns warnings for unreadable files or skipped invalid entries; a
    /// missing file is an empty store without warnings.
    pub fn configure_profiles(
        &mut self,
        device_key: impl Into<String>,
        path: &Path,
    ) -> Vec<String> {
        self.profile_context.device_key = device_key.into();
        self.profile_context.path = Some(path.to_path_buf());
        let loaded = eq_profiles::load(path);
        self.profile_context.profiles = loaded.profiles;
        self.profile_context.writable = loaded.writable;
        loaded.warnings
    }

    /// Replace the in-memory profile store for tests.
    #[cfg(test)]
    pub fn set_profiles(&mut self, device_key: impl Into<String>, profiles: EqProfiles) {
        self.profile_context.device_key = device_key.into();
        self.profile_context.profiles = profiles;
    }

    /// Number of saved profiles for the active profile device key.
    pub fn profile_count(&self) -> usize {
        self.profile_context
            .profiles
            .count_for(&self.profile_context.device_key)
    }

    /// Profiles for the active device in deterministic name order.
    pub(crate) fn device_profiles(&self) -> Vec<(&str, &EqProfile)> {
        self.profile_context
            .profiles
            .profiles_for(&self.profile_context.device_key)
            .map(|profiles| {
                profiles
                    .iter()
                    .map(|(name, profile)| (name.as_str(), profile))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn profile_names(&self) -> Vec<String> {
        self.profile_context
            .profiles
            .profiles_for(&self.profile_context.device_key)
            .map(|profiles| profiles.keys().cloned().collect())
            .unwrap_or_default()
    }

    fn profile_exists(&self, name: &str) -> bool {
        self.profile_context
            .profiles
            .get(&self.profile_context.device_key, name)
            .is_some()
    }

    fn save_profile(&mut self, name: &str, profile: EqProfile) {
        let Some(path) = self.profile_context.path.clone() else {
            self.message =
                Some("Could not save profile: profiles file is not configured".to_string());
            return;
        };
        if !self.profile_context.writable {
            self.message = Some(format!(
                "Could not save profile \"{name}\": profiles file is invalid or unreadable; left untouched"
            ));
            return;
        }
        let mut updated = self.profile_context.profiles.clone();
        updated.insert(&self.profile_context.device_key, name.to_string(), profile);
        match eq_profiles::save_to_path(&path, &updated) {
            Ok(()) => {
                self.profile_context.profiles = updated;
                self.message = Some(format!("Saved profile \"{name}\""));
            }
            Err(error) => {
                self.message = Some(format!("Could not save profile \"{name}\": {error}"));
            }
        }
    }

    fn save_custom_profile(&mut self, editor: &CustomEqEditor, name: &str) {
        let profile = EqProfile::Custom(editor.bands.clone());
        match validate_custom_profile(name, &profile, &editor.info) {
            Ok(bands) => self.save_profile(name, EqProfile::Custom(bands)),
            Err(error) => self.message = Some(error),
        }
    }

    fn save_parametric_profile(&mut self, editor: &ParametricEditor, name: &str) {
        let profile = EqProfile::Parametric(editor.bands.clone());
        match validate_parametric_profile(name, &profile, editor.info.as_ref()) {
            Ok(bands) => self.save_profile(name, EqProfile::Parametric(bands)),
            Err(error) => self.message = Some(error),
        }
    }

    fn delete_profile(&mut self, name: &str) {
        let Some(path) = self.profile_context.path.clone() else {
            self.message =
                Some("Could not delete profile: profiles file is not configured".to_string());
            return;
        };
        if !self.profile_context.writable {
            self.message = Some(format!(
                "Could not delete profile \"{name}\": profiles file is invalid or unreadable; left untouched"
            ));
            return;
        }
        let mut updated = self.profile_context.profiles.clone();
        if updated
            .remove(&self.profile_context.device_key, name)
            .is_none()
        {
            return;
        }
        match eq_profiles::save_to_path(&path, &updated) {
            Ok(()) => {
                self.profile_context.profiles = updated;
                self.message = Some(format!("Deleted profile \"{name}\""));
            }
            Err(error) => {
                self.message = Some(format!("Could not delete profile \"{name}\": {error}"));
            }
        }
    }

    fn handle_custom_profile_prompt_key(&mut self, editor: &mut CustomEqEditor, code: KeyCode) {
        let outcome = {
            let Some(prompt) = editor.profile_prompt.as_mut() else {
                return;
            };
            prompt.handle_key(code, |name| self.profile_exists(name))
        };
        match outcome {
            Ok(ProfilePromptOutcome::Continue) => self.message = None,
            Ok(ProfilePromptOutcome::Cancel) => {
                editor.profile_prompt = None;
                self.message = None;
            }
            Ok(ProfilePromptOutcome::Save(name)) => {
                editor.profile_prompt = None;
                self.save_custom_profile(editor, &name);
            }
            Err(error) => self.message = Some(error),
        }
    }

    fn handle_parametric_profile_prompt_key(
        &mut self,
        editor: &mut ParametricEditor,
        code: KeyCode,
    ) {
        let outcome = {
            let Some(prompt) = editor.profile_prompt.as_mut() else {
                return;
            };
            prompt.handle_key(code, |name| self.profile_exists(name))
        };
        match outcome {
            Ok(ProfilePromptOutcome::Continue) => self.message = None,
            Ok(ProfilePromptOutcome::Cancel) => {
                editor.profile_prompt = None;
                self.message = None;
            }
            Ok(ProfilePromptOutcome::Save(name)) => {
                editor.profile_prompt = None;
                self.save_parametric_profile(editor, &name);
            }
            Err(error) => self.message = Some(error),
        }
    }

    fn handle_custom_profile_overlay_key(&mut self, editor: &mut CustomEqEditor, code: KeyCode) {
        let names = self.profile_names();
        let action = match editor.profile_overlay.as_mut() {
            Some(overlay) => overlay.handle_key(code, &names),
            None => return,
        };
        match action {
            ProfileOverlayAction::Continue => self.message = None,
            ProfileOverlayAction::Close => {
                editor.profile_overlay = None;
                self.message = None;
            }
            ProfileOverlayAction::Load(name) => {
                let Some(profile) = self
                    .profile_context
                    .profiles
                    .get(&self.profile_context.device_key, &name)
                    .cloned()
                else {
                    return;
                };
                match validate_custom_profile(&name, &profile, &editor.info) {
                    Ok(bands) => {
                        editor.load_profile(bands);
                        editor.profile_overlay = None;
                        self.message = Some(format!("Loaded profile \"{name}\""));
                    }
                    Err(error) => self.message = Some(error),
                }
            }
            ProfileOverlayAction::Delete(name) => {
                self.delete_profile(&name);
                if let Some(overlay) = editor.profile_overlay.as_mut() {
                    overlay.clamp(self.profile_count());
                }
            }
        }
    }

    fn handle_parametric_profile_overlay_key(
        &mut self,
        editor: &mut ParametricEditor,
        code: KeyCode,
    ) {
        let names = self.profile_names();
        let action = match editor.profile_overlay.as_mut() {
            Some(overlay) => overlay.handle_key(code, &names),
            None => return,
        };
        match action {
            ProfileOverlayAction::Continue => self.message = None,
            ProfileOverlayAction::Close => {
                editor.profile_overlay = None;
                self.message = None;
            }
            ProfileOverlayAction::Load(name) => {
                let Some(profile) = self
                    .profile_context
                    .profiles
                    .get(&self.profile_context.device_key, &name)
                    .cloned()
                else {
                    return;
                };
                match validate_parametric_profile(&name, &profile, editor.info.as_ref()) {
                    Ok(bands) => {
                        editor.load_profile(bands);
                        editor.profile_overlay = None;
                        self.message = Some(format!("Loaded profile \"{name}\""));
                    }
                    Err(error) => self.message = Some(error),
                }
            }
            ProfileOverlayAction::Delete(name) => {
                self.delete_profile(&name);
                if let Some(overlay) = editor.profile_overlay.as_mut() {
                    overlay.clamp(self.profile_count());
                }
            }
        }
    }

    /// Currently active subview.
    pub fn view(&self) -> &DeviceView {
        &self.view
    }

    /// Return from an equalizer subview to the control list after its write
    /// succeeded.
    pub fn finish_write(&mut self) {
        self.view = DeviceView::List;
    }

    /// Mutable view access for tests.
    #[cfg(test)]
    pub fn view_mut(&mut self) -> &mut DeviceView {
        &mut self.view
    }

    fn has_capability(&self, capability: &str) -> bool {
        self.capabilities
            .iter()
            .any(|reported| reported == capability)
    }

    /// Rows shown for this device, in display order.
    ///
    /// Only capabilities and readings the device actually reports produce a
    /// row, so unsupported devices yield an empty list.
    pub fn rows(&self) -> Vec<DeviceRow> {
        let mut rows = Vec::new();

        if self.has_capability("lights") {
            rows.push(DeviceRow::Lights);
        }

        if self.has_capability("light color") {
            rows.push(DeviceRow::LightColor);
        }

        if self.has_capability("notification sound") {
            rows.push(DeviceRow::NotificationSound);
        }

        if self.has_capability("voice prompts") {
            rows.push(DeviceRow::VoicePrompts);
        }

        if self.has_capability("headset volume") || self.volume_reported.is_some() {
            rows.push(DeviceRow::Volume);
        }

        if self.has_capability("volume limiter") {
            rows.push(DeviceRow::VolumeLimiter);
        }

        if self.has_capability("anc") {
            rows.push(DeviceRow::Anc);
        }

        if self.has_capability("equalizer preset")
            || self.has_capability("equalizer")
            || self.has_capability("parametric equalizer")
        {
            rows.push(DeviceRow::Equalizer);
        }

        if self.has_capability("microphone volume") {
            rows.push(DeviceRow::MicVolume);
        }

        if self.has_capability("microphone noise filter") {
            rows.push(DeviceRow::NoiseFilter);
        }

        if self.has_capability("rotate to mute") {
            rows.push(DeviceRow::RotateToMute);
        }

        if self.has_capability("microphone mute led brightness") {
            rows.push(DeviceRow::MicMuteLedBrightness);
        }

        if self.has_capability("inactive time") {
            rows.push(DeviceRow::InactiveTime);
        }

        if self.has_capability("bluetooth when powered on") {
            rows.push(DeviceRow::BtWhenPoweredOn);
        }

        if self.has_capability("bluetooth call volume") {
            rows.push(DeviceRow::BtCallVolume);
        }

        if self.has_capability("anc startup mode") {
            rows.push(DeviceRow::AncStartupMode);
        }

        if self.has_capability("anc button modes") {
            rows.push(DeviceRow::AncButtonModes);
        }

        if self.mic_muted.is_some() || self.has_capability("microphone mute status") {
            rows.push(DeviceRow::Mic);
        }

        if self.mic_attached.is_some() || self.has_capability("microphone attachment status") {
            rows.push(DeviceRow::MicAttached);
        }

        rows
    }

    /// Index of the selected row.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The currently selected row, or `None` when there are no controls.
    pub fn selected_row(&self) -> Option<DeviceRow> {
        self.rows().get(self.selected).copied()
    }

    /// Draft editor for the ANC button modes subview, when active.
    #[cfg(test)]
    pub fn button_modes_editor(&self) -> Option<&ButtonModesEditor> {
        match &self.view {
            DeviceView::AncButtonModes(editor) => Some(editor),
            _ => None,
        }
    }

    /// Whether any numeric row value is currently being typed.
    pub fn is_editing_numeric(&self) -> bool {
        self.numeric_edit.is_some()
    }

    /// Row whose numeric value is currently being typed, if any.
    pub fn editing_row(&self) -> Option<DeviceRow> {
        self.numeric_edit.as_ref().map(|edit| edit.row)
    }

    /// Row whose numeric value is currently being typed, if any.
    pub fn numeric_edit_row(&self) -> Option<DeviceRow> {
        self.editing_row()
    }

    /// Current numeric edit buffer, or an empty string when not editing.
    pub fn edit_buffer(&self) -> &str {
        self.numeric_edit
            .as_ref()
            .map(|edit| edit.buffer.as_str())
            .unwrap_or("")
    }

    /// Whether `row` is currently being edited as a number.
    pub fn is_editing_row(&self, row: DeviceRow) -> bool {
        self.editing_row() == Some(row)
    }

    fn row_edit_buffer(&self, row: DeviceRow) -> &str {
        self.numeric_edit
            .as_ref()
            .filter(|edit| edit.row == row)
            .map(|edit| edit.buffer.as_str())
            .unwrap_or("")
    }

    /// Whether the volume value is currently being typed.
    pub fn is_editing_volume(&self) -> bool {
        self.is_editing_row(DeviceRow::Volume)
    }

    /// Current volume edit buffer.
    pub fn volume_buffer(&self) -> &str {
        self.row_edit_buffer(DeviceRow::Volume)
    }

    /// Whether the microphone volume value is currently being typed.
    pub fn is_editing_mic_volume(&self) -> bool {
        self.is_editing_row(DeviceRow::MicVolume)
    }

    /// Current microphone volume edit buffer.
    pub fn mic_volume_buffer(&self) -> &str {
        self.row_edit_buffer(DeviceRow::MicVolume)
    }

    /// Human readable inactive time, with `0` shown as `Never`.
    pub fn inactive_time_label(&self) -> String {
        if self.inactive_time == 0 {
            "Never".to_string()
        } else {
            format!("{} min", self.inactive_time)
        }
    }

    /// Bluetooth call volume formatted as `level/100`.
    pub fn bt_call_volume_label(&self) -> String {
        format!("{}/{}", self.bt_call_volume, BT_CALL_VOLUME_MAX)
    }

    /// Summary of the active ANC button modes for the list row.
    pub fn anc_button_modes_label(&self) -> String {
        let mut labels = Vec::new();
        if self.anc_button_modes.off {
            labels.push("Off");
        }
        if self.anc_button_modes.anc {
            labels.push("Noise cancelling");
        }
        if self.anc_button_modes.ambient {
            labels.push("Ambient");
        }
        if labels.is_empty() {
            "Not configured".to_string()
        } else {
            labels.join(", ")
        }
    }

    /// Open light color picker popup, if any.
    pub(crate) fn color_picker(&self) -> Option<&ColorPicker> {
        self.color_picker.as_ref()
    }

    /// Whether the light color picker popup is open.
    pub(crate) fn is_color_picker_open(&self) -> bool {
        self.color_picker.is_some()
    }

    /// Effective light color shown and compared, defaulting to white.
    pub fn current_light_color(&self) -> Rgb {
        self.light_color.unwrap_or(DEFAULT_LIGHT_COLOR)
    }

    /// Number of selectable equalizer presets.
    pub fn equalizer_preset_count(&self) -> usize {
        if self.equalizer_presets.is_empty() {
            usize::from(self.equalizer_presets_count.unwrap_or(0)).max(1)
        } else {
            self.equalizer_presets.len()
        }
    }

    /// Selected equalizer preset index normalized to the available presets.
    pub fn equalizer_preset_index(&self) -> usize {
        usize::from(self.equalizer_preset) % self.equalizer_preset_count()
    }

    /// Display name of the preset at `index`, falling back to `Preset N`.
    pub fn equalizer_preset_name(&self, index: usize) -> String {
        self.equalizer_presets
            .get(index)
            .cloned()
            .unwrap_or_else(|| format!("Preset {}", index + 1))
    }

    /// Human readable label such as `flat (1/4)`.
    pub fn equalizer_preset_label(&self) -> String {
        let index = self.equalizer_preset_index();
        format!(
            "{} ({}/{})",
            self.equalizer_preset_name(index),
            index + 1,
            self.equalizer_preset_count()
        )
    }

    /// Equalizer modes available from the device capabilities in hub order.
    pub fn available_equalizer_modes(&self) -> Vec<EqualizerMode> {
        let mut modes = Vec::new();
        if self.has_capability("equalizer preset") {
            modes.push(EqualizerMode::Preset);
        }
        if self.has_capability("equalizer") {
            modes.push(EqualizerMode::Custom);
        }
        if self.has_capability("parametric equalizer") {
            modes.push(EqualizerMode::Parametric);
        }
        modes
    }

    /// Active equalizer mode, limited to the modes the device supports.
    ///
    /// A cached mode is kept only when it is available. Otherwise this falls
    /// back to preset when supported, to the first available mode, or to preset
    /// when the device reports no equalizer capability at all.
    pub fn active_equalizer_mode(&self) -> EqualizerMode {
        let modes = self.available_equalizer_modes();
        if let Some(cached) = self.equalizer_mode
            && modes.contains(&cached)
        {
            return cached;
        }
        if modes.contains(&EqualizerMode::Preset) {
            return EqualizerMode::Preset;
        }
        modes.first().copied().unwrap_or(EqualizerMode::Preset)
    }

    fn custom_equalizer_band_count(&self) -> usize {
        self.equalizer_curve
            .as_ref()
            .map(Vec::len)
            .or_else(|| self.equalizer_info.map(|info| usize::from(info.bands)))
            .unwrap_or(0)
    }

    /// Detail shown next to `mode` in the equalizer hub.
    pub fn equalizer_mode_detail(&self, mode: EqualizerMode) -> String {
        match mode {
            EqualizerMode::Preset => self.equalizer_preset_label(),
            EqualizerMode::Custom => format!("{} bands", self.custom_equalizer_band_count()),
            EqualizerMode::Parametric => match &self.parametric_equalizer {
                Some(bands) => format!("{} bands", bands.len()),
                None => "not configured".to_string(),
            },
        }
    }

    /// Value part of the single `Equalizer:` row, e.g. `preset · flat (1/4)`.
    pub fn equalizer_label(&self) -> String {
        match self.active_equalizer_mode() {
            EqualizerMode::Preset => format!("preset · {}", self.equalizer_preset_label()),
            EqualizerMode::Custom => {
                format!("custom ({} bands)", self.custom_equalizer_band_count())
            }
            EqualizerMode::Parametric => match &self.parametric_equalizer {
                Some(bands) => format!("parametric ({} bands)", bands.len()),
                None => "parametric (not configured)".to_string(),
            },
        }
    }

    fn initial_curve_source(&self) -> Vec<f64> {
        if let Some(curve) = self
            .equalizer_curve
            .as_ref()
            .filter(|curve| !curve.is_empty())
        {
            return curve.clone();
        }
        if let Some(curve) = self
            .equalizer_preset_curves
            .get(self.equalizer_preset_index())
            .filter(|curve| !curve.is_empty())
        {
            return curve.clone();
        }
        Vec::new()
    }

    fn open_equalizer_hub(&mut self) {
        let modes = self.available_equalizer_modes();
        let active = self.active_equalizer_mode();
        let selected = modes.iter().position(|mode| *mode == active).unwrap_or(0);
        self.view = DeviceView::EqualizerHub(EqualizerHub { modes, selected });
        self.message = None;
    }

    fn open_custom_equalizer(&mut self) {
        let source = self.initial_curve_source();
        let info = self.equalizer_info.unwrap_or_else(|| {
            let bands = if source.is_empty() {
                10
            } else {
                source.len().min(usize::from(u8::MAX)) as u8
            };
            EqualizerInfo::fallback(bands)
        });
        let count = usize::from(info.bands);
        let baseline = info.clamp_gain(info.baseline);
        let mut bands = Vec::with_capacity(count);
        for index in 0..count {
            let value = source.get(index).copied().unwrap_or(baseline);
            bands.push(info.clamp_gain(value));
        }
        self.view = DeviceView::EqualizerCurve(CustomEqEditor::new(info, bands));
        self.message = None;
    }

    fn open_parametric_equalizer(&mut self) {
        let bands = self
            .parametric_equalizer
            .clone()
            .filter(|bands| !bands.is_empty())
            .unwrap_or_else(|| vec![default_parametric_band(self.equalizer_info.as_ref())]);
        self.view = DeviceView::Parametric(ParametricEditor::new(self.equalizer_info, bands));
        self.message = None;
    }

    fn next(&mut self, total: usize) {
        if total == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(total - 1);
        self.selected = (current + 1) % total;
    }

    fn previous(&mut self, total: usize) {
        if total == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(total - 1);
        self.selected = (current + total - 1) % total;
    }

    fn page_down(&mut self, total: usize) {
        if total == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(total - 1);
        self.selected = (current + PAGE_STEP).min(total - 1);
    }

    fn page_up(&mut self, total: usize) {
        if total == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(total - 1);
        self.selected = current.saturating_sub(PAGE_STEP);
    }

    /// Apply one key press to the device modal.
    pub fn handle_key(&mut self, key: KeyEvent) -> DeviceOutcome {
        if key.kind == KeyEventKind::Release {
            return DeviceOutcome::Continue;
        }

        if self.color_picker.is_some() {
            return self.handle_color_picker_key(key);
        }

        if matches!(self.view, DeviceView::AncButtonModes(_)) {
            return self.handle_button_modes_key(key);
        }
        if matches!(self.view, DeviceView::EqualizerHub(_)) {
            return self.handle_equalizer_hub_key(key);
        }
        if matches!(self.view, DeviceView::EqualizerCurve(_)) {
            return self.handle_custom_equalizer_key(key);
        }
        if matches!(self.view, DeviceView::Parametric(_)) {
            return self.handle_parametric_key(key);
        }

        if self.is_editing_numeric() {
            return self.handle_numeric_edit(key);
        }

        self.handle_list_key(key)
    }

    fn handle_list_key(&mut self, key: KeyEvent) -> DeviceOutcome {
        let total = self.rows().len();

        match key.code {
            KeyCode::Up => {
                self.previous(total);
                DeviceOutcome::Continue
            }
            KeyCode::Down => {
                self.next(total);
                DeviceOutcome::Continue
            }
            KeyCode::Left | KeyCode::Right => DeviceOutcome::Continue,
            KeyCode::BackTab => {
                self.previous(total);
                DeviceOutcome::Continue
            }
            KeyCode::Tab => {
                self.next(total);
                DeviceOutcome::Continue
            }
            KeyCode::PageUp => {
                self.page_up(total);
                DeviceOutcome::Continue
            }
            KeyCode::PageDown => {
                self.page_down(total);
                DeviceOutcome::Continue
            }
            KeyCode::Home => {
                self.selected = 0;
                DeviceOutcome::Continue
            }
            KeyCode::End => {
                self.selected = total.saturating_sub(1);
                DeviceOutcome::Continue
            }
            KeyCode::Esc => DeviceOutcome::Close,
            KeyCode::Enter => self.activate(),
            KeyCode::Char(' ') => self.activate_space(),
            _ => DeviceOutcome::Continue,
        }
    }

    fn handle_button_modes_key(&mut self, key: KeyEvent) -> DeviceOutcome {
        let total = ButtonModesEditor::LABELS.len();

        match key.code {
            KeyCode::Up | KeyCode::BackTab => {
                if let DeviceView::AncButtonModes(editor) = &mut self.view {
                    editor.previous(total);
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::Down | KeyCode::Tab => {
                if let DeviceView::AncButtonModes(editor) = &mut self.view {
                    editor.next(total);
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::Home => {
                if let DeviceView::AncButtonModes(editor) = &mut self.view {
                    editor.selected = 0;
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::End => {
                if let DeviceView::AncButtonModes(editor) = &mut self.view {
                    editor.selected = total.saturating_sub(1);
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let DeviceView::AncButtonModes(editor) = &mut self.view {
                    editor.toggle_selected();
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::F(2) => {
                let modes = match &self.view {
                    DeviceView::AncButtonModes(editor) => editor.modes,
                    _ => return DeviceOutcome::Continue,
                };

                if modes.count() == 0 {
                    self.message = Some("Select at least one mode".to_string());
                    DeviceOutcome::Continue
                } else {
                    self.view = DeviceView::List;
                    self.message = None;
                    DeviceOutcome::SetAncButtonModes(modes)
                }
            }
            KeyCode::Esc => {
                self.view = DeviceView::List;
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Backspace => DeviceOutcome::Continue,
            _ => DeviceOutcome::Continue,
        }
    }

    fn activate(&mut self) -> DeviceOutcome {
        match self.selected_row() {
            Some(DeviceRow::Lights) => DeviceOutcome::SetLights(!self.lights_on),
            Some(DeviceRow::LightColor) => {
                self.open_color_picker();
                DeviceOutcome::Continue
            }
            Some(DeviceRow::NotificationSound) => {
                self.message = None;
                DeviceOutcome::SetNotificationSound(!self.notification_sound)
            }
            Some(DeviceRow::VoicePrompts) => {
                self.message = None;
                DeviceOutcome::SetVoicePrompts(!self.voice_prompts)
            }
            Some(DeviceRow::Volume) => {
                self.begin_numeric_edit(DeviceRow::Volume);
                DeviceOutcome::Continue
            }
            Some(DeviceRow::VolumeLimiter) => DeviceOutcome::SetVolumeLimiter(!self.volume_limiter),
            Some(DeviceRow::Anc) => self.next_anc(),
            Some(DeviceRow::Equalizer) => {
                self.open_equalizer_hub();
                DeviceOutcome::Continue
            }
            Some(DeviceRow::MicVolume) => {
                self.begin_numeric_edit(DeviceRow::MicVolume);
                DeviceOutcome::Continue
            }
            Some(DeviceRow::NoiseFilter) => self.next_noise_filter(),
            Some(DeviceRow::RotateToMute) => {
                self.message = None;
                DeviceOutcome::SetRotateToMute(!self.rotate_to_mute)
            }
            Some(DeviceRow::MicMuteLedBrightness) => self.next_mic_mute_led_brightness(),
            Some(DeviceRow::InactiveTime) => {
                self.begin_numeric_edit(DeviceRow::InactiveTime);
                DeviceOutcome::Continue
            }
            Some(DeviceRow::BtWhenPoweredOn) => self.toggle_bt_when_powered_on(),
            Some(DeviceRow::BtCallVolume) => {
                self.begin_numeric_edit(DeviceRow::BtCallVolume);
                DeviceOutcome::Continue
            }
            Some(DeviceRow::AncStartupMode) => self.next_anc_startup_mode(),
            Some(DeviceRow::AncButtonModes) => {
                self.open_anc_button_modes();
                DeviceOutcome::Continue
            }
            Some(DeviceRow::Mic | DeviceRow::MicAttached) | None => DeviceOutcome::Continue,
        }
    }

    fn activate_space(&mut self) -> DeviceOutcome {
        match self.selected_row() {
            Some(
                DeviceRow::Lights
                | DeviceRow::LightColor
                | DeviceRow::NotificationSound
                | DeviceRow::VoicePrompts
                | DeviceRow::VolumeLimiter
                | DeviceRow::Anc
                | DeviceRow::Equalizer
                | DeviceRow::NoiseFilter
                | DeviceRow::RotateToMute
                | DeviceRow::MicMuteLedBrightness
                | DeviceRow::BtWhenPoweredOn
                | DeviceRow::AncStartupMode
                | DeviceRow::AncButtonModes,
            ) => self.activate(),
            Some(
                DeviceRow::Volume
                | DeviceRow::MicVolume
                | DeviceRow::InactiveTime
                | DeviceRow::BtCallVolume
                | DeviceRow::Mic
                | DeviceRow::MicAttached,
            )
            | None => DeviceOutcome::Continue,
        }
    }

    fn handle_equalizer_hub_key(&mut self, key: KeyEvent) -> DeviceOutcome {
        let total = match &self.view {
            DeviceView::EqualizerHub(hub) => hub.modes().len(),
            _ => return DeviceOutcome::Continue,
        };

        match key.code {
            KeyCode::Up | KeyCode::BackTab => {
                if let DeviceView::EqualizerHub(hub) = &mut self.view {
                    hub.previous();
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::Down | KeyCode::Tab => {
                if let DeviceView::EqualizerHub(hub) = &mut self.view {
                    hub.next();
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::PageUp => {
                if let DeviceView::EqualizerHub(hub) = &mut self.view {
                    hub.page_up();
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::PageDown => {
                if let DeviceView::EqualizerHub(hub) = &mut self.view {
                    hub.page_down();
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::Home => {
                if let DeviceView::EqualizerHub(hub) = &mut self.view {
                    hub.selected = 0;
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::End => {
                if let DeviceView::EqualizerHub(hub) = &mut self.view {
                    hub.selected = total.saturating_sub(1);
                }
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::Esc => {
                self.view = DeviceView::List;
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.activate_equalizer_hub(),
            _ => DeviceOutcome::Continue,
        }
    }

    fn activate_equalizer_hub(&mut self) -> DeviceOutcome {
        let mode = match &self.view {
            DeviceView::EqualizerHub(hub) => hub.selected_mode(),
            _ => None,
        };

        match mode {
            Some(EqualizerMode::Preset) => self.cycle_equalizer_preset_from_hub(),
            Some(EqualizerMode::Custom) => {
                if self.has_capability("equalizer") {
                    self.open_custom_equalizer();
                }
                DeviceOutcome::Continue
            }
            Some(EqualizerMode::Parametric) => {
                if self.has_capability("parametric equalizer") {
                    self.open_parametric_equalizer();
                }
                DeviceOutcome::Continue
            }
            None => DeviceOutcome::Continue,
        }
    }

    fn cycle_equalizer_preset_from_hub(&mut self) -> DeviceOutcome {
        let count = self.equalizer_preset_count();
        let current = self.equalizer_preset_index();
        let next = (current + 1) % count;
        let active = self.active_equalizer_mode();

        if active == EqualizerMode::Preset && next == current {
            DeviceOutcome::Continue
        } else {
            self.message = None;
            DeviceOutcome::SetEqualizerPreset(next as u8)
        }
    }

    fn next_anc(&mut self) -> DeviceOutcome {
        let next = self.anc_mode.next();
        self.message = None;
        DeviceOutcome::SetAnc(next)
    }

    fn next_noise_filter(&mut self) -> DeviceOutcome {
        let next = self.noise_filter.next();
        self.message = None;
        DeviceOutcome::SetNoiseFilter(next)
    }

    fn next_mic_mute_led_brightness(&mut self) -> DeviceOutcome {
        let current = self.mic_mute_led_brightness.min(MIC_MUTE_LED_MAX);
        let next = (current + 1) % (MIC_MUTE_LED_MAX + 1);
        self.message = None;
        DeviceOutcome::SetMicMuteLedBrightness(next)
    }

    fn toggle_bt_when_powered_on(&mut self) -> DeviceOutcome {
        self.message = None;
        DeviceOutcome::SetBtWhenPoweredOn(!self.bt_when_powered_on)
    }

    fn next_anc_startup_mode(&mut self) -> DeviceOutcome {
        let next = self.anc_startup_mode.next();
        self.message = None;
        DeviceOutcome::SetAncStartupMode(next)
    }

    fn open_anc_button_modes(&mut self) {
        self.message = None;
        self.view = DeviceView::AncButtonModes(ButtonModesEditor {
            modes: self.anc_button_modes,
            selected: 0,
        });
    }

    fn numeric_value(&self, row: DeviceRow) -> Option<u8> {
        match row {
            DeviceRow::Volume => Some(self.volume),
            DeviceRow::MicVolume => Some(self.mic_volume),
            DeviceRow::InactiveTime => Some(self.inactive_time),
            DeviceRow::BtCallVolume => Some(self.bt_call_volume),
            _ => None,
        }
    }

    fn numeric_outcome(row: DeviceRow, value: u8) -> DeviceOutcome {
        match row {
            DeviceRow::Volume => DeviceOutcome::SetVolume(value),
            DeviceRow::MicVolume => DeviceOutcome::SetMicVolume(value),
            DeviceRow::InactiveTime => DeviceOutcome::SetInactiveTime(value),
            DeviceRow::BtCallVolume => DeviceOutcome::SetBtCallVolume(value),
            _ => DeviceOutcome::Continue,
        }
    }

    fn open_color_picker(&mut self) {
        self.color_picker = Some(ColorPicker::new(self.current_light_color()));
        self.message = None;
    }

    fn handle_color_picker_key(&mut self, key: KeyEvent) -> DeviceOutcome {
        if has_shortcut_modifier(key.modifiers) {
            return DeviceOutcome::Continue;
        }
        let Some(picker) = self.color_picker.as_mut() else {
            return DeviceOutcome::Continue;
        };
        match picker.handle_key_code(key.code) {
            ColorPickerAction::Continue => DeviceOutcome::Continue,
            ColorPickerAction::Close => {
                self.color_picker = None;
                self.message = None;
                DeviceOutcome::Continue
            }
            ColorPickerAction::Apply(color) => {
                self.color_picker = None;
                self.message = None;
                DeviceOutcome::SetLightColor(color)
            }
        }
    }

    /// Route a terminal mouse event to the open light color picker.
    ///
    /// `area` is the popup layout area in terminal coordinates. In grid mode,
    /// hover updates the highlighted swatch without writing and a left click
    /// selects and applies the swatch through the same outcome path as
    /// Enter/Space. Hex mode ignores mouse events so the buffer and highlight
    /// cannot desync.
    pub(crate) fn handle_picker_mouse(&mut self, mouse: MouseEvent, area: Rect) -> DeviceOutcome {
        let Some(picker) = self.color_picker.as_ref() else {
            return DeviceOutcome::Continue;
        };
        if picker.is_hex_mode() {
            return DeviceOutcome::Continue;
        }
        let layout = ColorPickerLayout::new(area);
        let Some((row, col)) = layout.cell_at(mouse.column, mouse.row) else {
            return DeviceOutcome::Continue;
        };
        match mouse.kind {
            MouseEventKind::Moved => {
                if let Some(picker) = self.color_picker.as_mut() {
                    picker.hover_cell(row, col);
                }
                DeviceOutcome::Continue
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let Some(picker) = self.color_picker.as_mut() else {
                    return DeviceOutcome::Continue;
                };
                match picker.click_cell(row, col) {
                    ColorPickerAction::Continue => DeviceOutcome::Continue,
                    ColorPickerAction::Close => {
                        self.color_picker = None;
                        self.message = None;
                        DeviceOutcome::Continue
                    }
                    ColorPickerAction::Apply(color) => {
                        self.color_picker = None;
                        self.message = None;
                        DeviceOutcome::SetLightColor(color)
                    }
                }
            }
            _ => DeviceOutcome::Continue,
        }
    }

    fn handle_custom_equalizer_key(&mut self, key: KeyEvent) -> DeviceOutcome {
        let view = std::mem::replace(&mut self.view, DeviceView::List);
        let DeviceView::EqualizerCurve(mut editor) = view else {
            return DeviceOutcome::Continue;
        };
        if key.code != KeyCode::Esc && editor.discard_warned {
            editor.discard_warned = false;
            if self.message.as_deref() == Some(UNSAVED_CHANGES_WARNING) {
                self.message = None;
            }
        }

        if editor.input.is_some() {
            match key.code {
                KeyCode::Char(character) => match editor.edit_char(character) {
                    Ok(()) => self.message = None,
                    Err(error) => self.message = Some(error),
                },
                KeyCode::Backspace => {
                    editor.backspace();
                    self.message = None;
                }
                KeyCode::Enter => match editor.confirm_input() {
                    Ok(()) => self.message = None,
                    Err(error) => self.message = Some(error),
                },
                KeyCode::Esc => {
                    editor.input = None;
                    editor.discard_warned = false;
                    self.message = None;
                }
                _ => {}
            }
            self.view = DeviceView::EqualizerCurve(editor);
            return DeviceOutcome::Continue;
        }

        if editor.profile_prompt.is_some() {
            if !has_shortcut_modifier(key.modifiers) {
                self.handle_custom_profile_prompt_key(&mut editor, key.code);
            }
            self.view = DeviceView::EqualizerCurve(editor);
            return DeviceOutcome::Continue;
        }
        if editor.profile_overlay.is_some() {
            if !has_shortcut_modifier(key.modifiers) {
                self.handle_custom_profile_overlay_key(&mut editor, key.code);
            }
            self.view = DeviceView::EqualizerCurve(editor);
            return DeviceOutcome::Continue;
        }

        match key.code {
            KeyCode::Esc => {
                if !editor.is_dirty() {
                    editor.discard_warned = false;
                    self.message = None;
                } else if editor.discard_warned {
                    editor.discard_warned = false;
                    self.message = None;
                    return DeviceOutcome::Continue;
                } else {
                    editor.discard_warned = true;
                    self.message = Some(UNSAVED_CHANGES_WARNING.to_string());
                    self.view = DeviceView::EqualizerCurve(editor);
                }
                DeviceOutcome::Continue
            }
            KeyCode::F(2) => match validate_equalizer_curve(&editor.bands, &editor.info) {
                Ok(bands) => {
                    self.message = None;
                    self.view = DeviceView::EqualizerCurve(editor);
                    DeviceOutcome::SetEqualizerCurve(bands)
                }
                Err(error) => {
                    self.message = Some(error);
                    self.view = DeviceView::EqualizerCurve(editor);
                    DeviceOutcome::Continue
                }
            },
            KeyCode::F(5) => {
                editor.profile_prompt = Some(ProfilePrompt::name());
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::F(6) => {
                editor.profile_overlay = Some(ProfileOverlay::new());
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::Left => {
                let total = editor.bands.len();
                if total > 0 {
                    editor.selected = (editor.selected + total - 1) % total;
                }
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::Right => {
                let total = editor.bands.len();
                if total > 0 {
                    editor.selected = (editor.selected + 1) % total;
                }
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::Home => {
                editor.selected = 0;
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::End => {
                editor.selected = editor.bands.len().saturating_sub(1);
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::Up => {
                editor.adjust_selected(1.0);
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::Down => {
                editor.adjust_selected(-1.0);
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::PageUp => {
                editor.adjust_selected(5.0);
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::PageDown => {
                editor.adjust_selected(-5.0);
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::Enter => {
                editor.start_input();
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::Char('r') => {
                editor.reset_selected();
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::Char('R') => {
                editor.reset_all();
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            KeyCode::Char('u') => {
                editor.undo();
                self.message = None;
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
            _ => {
                self.view = DeviceView::EqualizerCurve(editor);
                DeviceOutcome::Continue
            }
        }
    }

    fn handle_parametric_key(&mut self, key: KeyEvent) -> DeviceOutcome {
        let view = std::mem::replace(&mut self.view, DeviceView::List);
        let DeviceView::Parametric(mut editor) = view else {
            return DeviceOutcome::Continue;
        };
        if key.code != KeyCode::Esc && editor.discard_warned {
            editor.discard_warned = false;
            if self.message.as_deref() == Some(UNSAVED_CHANGES_WARNING) {
                self.message = None;
            }
        }

        let mut outcome = DeviceOutcome::Continue;
        let mut keep_view = true;

        if editor.input.is_some() {
            match key.code {
                KeyCode::Char(character) => match editor.edit_char(character) {
                    Ok(()) => self.message = None,
                    Err(error) => self.message = Some(error),
                },
                KeyCode::Backspace => {
                    editor.backspace();
                    self.message = None;
                }
                KeyCode::Enter => match editor.confirm_input() {
                    Ok(()) => self.message = None,
                    Err(error) => self.message = Some(error),
                },
                KeyCode::Esc => {
                    editor.input = None;
                    editor.discard_warned = false;
                    self.message = None;
                }
                _ => {}
            }
        } else if editor.profile_prompt.is_some() {
            if !has_shortcut_modifier(key.modifiers) {
                self.handle_parametric_profile_prompt_key(&mut editor, key.code);
            }
        } else if editor.profile_overlay.is_some() {
            if !has_shortcut_modifier(key.modifiers) {
                self.handle_parametric_profile_overlay_key(&mut editor, key.code);
            }
        } else {
            match key.code {
                KeyCode::Esc => {
                    if !editor.is_dirty() || editor.discard_warned {
                        editor.discard_warned = false;
                        self.message = None;
                        keep_view = false;
                    } else {
                        editor.discard_warned = true;
                        self.message = Some(UNSAVED_CHANGES_WARNING.to_string());
                    }
                }
                KeyCode::F(2) => {
                    match validate_parametric_bands(&editor.bands, editor.info.as_ref()) {
                        Ok(()) => {
                            self.message = None;
                            outcome = DeviceOutcome::SetParametricEqualizer(editor.bands.clone());
                        }
                        Err(error) => self.message = Some(error),
                    }
                }
                KeyCode::F(5) => {
                    editor.profile_prompt = Some(ProfilePrompt::name());
                    self.message = None;
                }
                KeyCode::F(6) => {
                    editor.profile_overlay = Some(ProfileOverlay::new());
                    self.message = None;
                }
                KeyCode::Left => {
                    editor.previous_band();
                    self.message = None;
                }
                KeyCode::Right => {
                    editor.next_band();
                    self.message = None;
                }
                KeyCode::Tab => {
                    editor.next_field();
                    self.message = None;
                }
                KeyCode::BackTab => {
                    editor.previous_field();
                    self.message = None;
                }
                KeyCode::Home => {
                    editor.selected_band = 0;
                    self.message = None;
                }
                KeyCode::End => {
                    editor.selected_band = editor.bands.len().saturating_sub(1);
                    self.message = None;
                }
                KeyCode::Up => {
                    editor.adjust_selected(1, false);
                    self.message = None;
                }
                KeyCode::Down => {
                    editor.adjust_selected(-1, false);
                    self.message = None;
                }
                KeyCode::PageUp => {
                    editor.adjust_selected(1, true);
                    self.message = None;
                }
                KeyCode::PageDown => {
                    editor.adjust_selected(-1, true);
                    self.message = None;
                }
                KeyCode::Enter => {
                    if editor.selected_field() == ParametricField::Kind {
                        editor.cycle_selected_kind();
                    } else {
                        editor.start_input();
                    }
                    self.message = None;
                }
                KeyCode::Char(' ') => {
                    if editor.selected_field() == ParametricField::Kind {
                        editor.cycle_selected_kind();
                    }
                    self.message = None;
                }
                KeyCode::Char('a') | KeyCode::Char('A') => {
                    self.message = editor.add_band();
                }
                KeyCode::Char('d') | KeyCode::Delete => {
                    self.message = editor.delete_selected();
                }
                KeyCode::Char('s') => {
                    editor.sort_bands();
                    self.message = None;
                }
                KeyCode::Char('u') => {
                    editor.undo();
                    self.message = None;
                }
                _ => {}
            }
        }

        if keep_view {
            self.view = DeviceView::Parametric(editor);
        }
        outcome
    }

    fn begin_numeric_edit(&mut self, row: DeviceRow) {
        let Some(value) = self.numeric_value(row) else {
            return;
        };
        self.numeric_edit = Some(NumericEdit {
            row,
            buffer: value.to_string(),
            // Let the first typed digit replace the prefilled value.
            fresh: true,
        });
        self.message = None;
    }

    fn handle_numeric_edit(&mut self, key: KeyEvent) -> DeviceOutcome {
        let Some(edit) = self.numeric_edit.clone() else {
            return DeviceOutcome::Continue;
        };

        match key.code {
            KeyCode::Char(character) if character.is_ascii_digit() => {
                let buffer = if edit.fresh {
                    String::new()
                } else {
                    edit.buffer.clone()
                };

                let candidate = format!("{buffer}{character}");
                match candidate.parse::<u16>() {
                    Ok(value) if value <= u16::from(edit.max()) => {
                        self.numeric_edit = Some(NumericEdit {
                            row: edit.row,
                            buffer: candidate,
                            fresh: false,
                        });
                        self.message = None;
                    }
                    _ => {
                        self.numeric_edit = Some(NumericEdit {
                            row: edit.row,
                            buffer: edit.buffer.clone(),
                            fresh: false,
                        });
                        self.message = Some(edit.validation_message());
                    }
                }
                DeviceOutcome::Continue
            }
            KeyCode::Backspace => {
                let mut buffer = edit.buffer;
                buffer.pop();
                self.numeric_edit = Some(NumericEdit {
                    row: edit.row,
                    buffer,
                    fresh: false,
                });
                self.message = None;
                DeviceOutcome::Continue
            }
            KeyCode::Enter => match edit.buffer.parse::<u16>() {
                Ok(value) if value <= u16::from(edit.max()) => {
                    let level = value as u8;
                    self.numeric_edit = None;
                    self.message = None;

                    if level == self.numeric_value(edit.row).unwrap_or(0) {
                        DeviceOutcome::Continue
                    } else {
                        Self::numeric_outcome(edit.row, level)
                    }
                }
                _ => {
                    self.message = Some(edit.validation_message());
                    DeviceOutcome::Continue
                }
            },
            KeyCode::Esc => {
                self.numeric_edit = None;
                self.message = None;
                DeviceOutcome::Continue
            }
            _ => DeviceOutcome::Continue,
        }
    }
}

fn default_parametric_band(info: Option<&EqualizerInfo>) -> ParametricBand {
    ParametricBand {
        freq: 1000,
        gain: info.map_or(0.0, |info| info.clamp_gain(info.baseline)),
        q: 1.0,
        kind: ParametricKind::Peaking,
    }
}

/// One twelfth-octave frequency step, rounded and clamped to the editor
/// bounds. Outside the bounds the step always moves by at least 1 Hz so
/// rounding cannot stall the adjustment.
fn step_frequency(freq: u16, direction: i8) -> u16 {
    let ratio = 2f64.powf(1.0 / 12.0);
    let raw = if direction > 0 {
        (f64::from(freq) * ratio).round()
    } else {
        (f64::from(freq) / ratio).round()
    };
    let mut next = raw.clamp(
        f64::from(PARAMETRIC_FREQ_MIN),
        f64::from(PARAMETRIC_FREQ_MAX),
    ) as u16;
    if direction > 0 && freq < PARAMETRIC_FREQ_MAX && next <= freq {
        next = freq.saturating_add(1).min(PARAMETRIC_FREQ_MAX);
    }
    if direction < 0 && freq > PARAMETRIC_FREQ_MIN && next >= freq {
        next = freq.saturating_sub(1).max(PARAMETRIC_FREQ_MIN);
    }
    next
}

/// Coarse frequency step: double or halve, rounded and clamped.
fn coarse_frequency(freq: u16, direction: i8) -> u16 {
    let raw = if direction > 0 {
        u32::from(freq).saturating_mul(2)
    } else {
        (f64::from(freq) / 2.0).round() as u32
    };
    raw.clamp(
        u32::from(PARAMETRIC_FREQ_MIN),
        u32::from(PARAMETRIC_FREQ_MAX),
    ) as u16
}

/// Normalize Q to two decimals and clamp it to the editor bounds.
fn normalize_q(value: f64) -> f64 {
    let rounded = (value * 100.0).round() / 100.0;
    let clamped = rounded.clamp(PARAMETRIC_Q_MIN, PARAMETRIC_Q_MAX);
    if clamped == 0.0 { 0.0 } else { clamped }
}

/// Multiplicative Q step: x1.1/x/1.1, or x2/x/2 when coarse.
fn adjust_q(q: f64, direction: i8, coarse: bool) -> f64 {
    let factor = if coarse { 2.0 } else { 1.1 };
    let value = if direction > 0 {
        q * factor
    } else {
        q / factor
    };
    normalize_q(value)
}

/// Deterministically derive a frequency for a band inserted after `selected`.
///
/// Uses the nearest other band by absolute frequency distance (ties prefer
/// the lower frequency, then the earlier band) and takes the rounded geometric
/// midpoint, clamped to `20..=20000`. If rounding or duplicate frequencies
/// collapse the midpoint onto the selected band, moves one Hz toward the
/// interior of the range. Falls back to `1000 Hz` when there is no neighbor.
fn new_band_frequency(bands: &[ParametricBand], selected: usize) -> u16 {
    let Some(current) = bands.get(selected) else {
        return 1000;
    };
    let mut nearest: Option<(u32, u16, usize)> = None;
    for (index, band) in bands.iter().enumerate() {
        if index == selected {
            continue;
        }
        let candidate = (
            u32::from(band.freq.abs_diff(current.freq)),
            band.freq,
            index,
        );
        if nearest.is_none_or(|existing| candidate < existing) {
            nearest = Some(candidate);
        }
    }
    let Some((_, neighbor_freq, _)) = nearest else {
        return 1000;
    };
    let midpoint = (f64::from(current.freq) * f64::from(neighbor_freq))
        .sqrt()
        .round() as u32;
    let midpoint = midpoint.clamp(
        u32::from(PARAMETRIC_FREQ_MIN),
        u32::from(PARAMETRIC_FREQ_MAX),
    ) as u16;
    if midpoint != current.freq {
        return midpoint;
    }
    if current.freq < PARAMETRIC_FREQ_MAX {
        current.freq.saturating_add(1).max(PARAMETRIC_FREQ_MIN)
    } else {
        current.freq.saturating_sub(1).min(PARAMETRIC_FREQ_MAX)
    }
}

fn format_number(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        value.to_string()
    }
}

fn normalize_f64(value: f64) -> f64 {
    let rounded = (value * 1e9).round() / 1e9;
    if rounded == 0.0 { 0.0 } else { rounded }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{
        KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn empty_editor() -> DeviceEditor {
        DeviceEditor::new("Test Device", Vec::new(), None, None, false)
    }

    fn full_editor() -> DeviceEditor {
        DeviceEditor::new(
            "Test Device",
            vec![
                "lights".to_string(),
                "microphone mute status".to_string(),
                "microphone attachment status".to_string(),
            ],
            Some(false),
            Some(true),
            false,
        )
    }

    #[test]
    fn rows_are_empty_without_capabilities_or_readings() {
        let editor = empty_editor();

        assert!(editor.rows().is_empty());
        assert_eq!(editor.selected_row(), None);
    }

    #[test]
    fn lights_row_depends_on_the_lights_capability() {
        let editor = DeviceEditor::new("Device", vec!["lights".to_string()], None, None, false);

        assert_eq!(editor.rows(), vec![DeviceRow::Lights]);
    }

    #[test]
    fn mic_rows_depend_on_readings_or_capabilities() {
        let with_reads = DeviceEditor::new("Device", Vec::new(), Some(true), Some(false), false);
        assert_eq!(
            with_reads.rows(),
            vec![DeviceRow::Mic, DeviceRow::MicAttached]
        );

        let with_caps = DeviceEditor::new(
            "Device",
            vec![
                "microphone mute status".to_string(),
                "microphone attachment status".to_string(),
            ],
            None,
            None,
            false,
        );
        assert_eq!(
            with_caps.rows(),
            vec![DeviceRow::Mic, DeviceRow::MicAttached]
        );
    }

    #[test]
    fn chatmix_capability_does_not_add_a_row() {
        let editor = DeviceEditor::new("Device", vec!["chatmix".to_string()], None, None, false);
        assert!(editor.rows().is_empty());
    }

    #[test]
    fn full_device_lists_all_rows_in_order() {
        assert_eq!(
            full_editor().rows(),
            vec![DeviceRow::Lights, DeviceRow::Mic, DeviceRow::MicAttached]
        );
    }

    #[test]
    fn navigation_wraps_and_supports_tab_home_end() {
        let mut editor = full_editor();

        assert_eq!(editor.selected_row(), Some(DeviceRow::Lights));

        editor.handle_key(press(KeyCode::Down));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Mic));

        editor.handle_key(press(KeyCode::Tab));
        assert_eq!(editor.selected_row(), Some(DeviceRow::MicAttached));

        editor.handle_key(press(KeyCode::BackTab));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Mic));

        editor.handle_key(press(KeyCode::Up));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Lights));

        editor.handle_key(press(KeyCode::Up));
        assert_eq!(editor.selected_row(), Some(DeviceRow::MicAttached));

        editor.handle_key(press(KeyCode::Home));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Lights));

        editor.handle_key(press(KeyCode::End));
        assert_eq!(editor.selected_row(), Some(DeviceRow::MicAttached));

        editor.handle_key(press(KeyCode::Down));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Lights));
    }

    #[test]
    fn navigation_on_an_empty_modal_does_not_panic() {
        let mut editor = empty_editor();

        for code in [
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Home,
            KeyCode::End,
        ] {
            assert_eq!(editor.handle_key(press(code)), DeviceOutcome::Continue);
            assert_eq!(editor.selected(), 0);
        }

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
    }

    #[test]
    fn page_keys_move_by_a_fixed_step_and_clamp_without_wrapping() {
        let mut editor = all_controls_editor();
        let last = editor.rows().len() - 1;

        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(editor.selected(), PAGE_STEP);
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(editor.selected(), PAGE_STEP * 2);
        for _ in 0..10 {
            editor.handle_key(press(KeyCode::PageDown));
        }
        assert_eq!(editor.selected(), last);

        editor.handle_key(press(KeyCode::PageUp));
        assert_eq!(editor.selected(), last.saturating_sub(PAGE_STEP));
        for _ in 0..10 {
            editor.handle_key(press(KeyCode::PageUp));
        }
        assert_eq!(editor.selected(), 0);
    }

    #[test]
    fn page_keys_do_not_interfere_with_numeric_edit_or_button_modes_subview() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::Volume);
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('9')));
        let selected = editor.selected();

        for code in [KeyCode::PageDown, KeyCode::PageUp] {
            assert_eq!(editor.handle_key(press(code)), DeviceOutcome::Continue);
            assert_eq!(editor.selected(), selected);
            assert!(editor.is_editing_volume());
            assert_eq!(editor.volume_buffer(), "9");
        }

        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["anc button modes".to_string()],
            None,
            None,
            false,
        );
        editor.handle_key(press(KeyCode::Enter));
        let selected_mode = match editor.view() {
            DeviceView::AncButtonModes(subview) => subview.selected(),
            other => panic!("expected button modes subview, got {other:?}"),
        };
        for code in [KeyCode::PageDown, KeyCode::PageUp] {
            assert_eq!(editor.handle_key(press(code)), DeviceOutcome::Continue);
            match editor.view() {
                DeviceView::AncButtonModes(subview) => {
                    assert_eq!(subview.selected(), selected_mode)
                }
                other => panic!("expected button modes subview, got {other:?}"),
            }
        }
    }

    #[test]
    fn escape_closes_the_modal() {
        let mut editor = full_editor();

        assert_eq!(editor.handle_key(press(KeyCode::Esc)), DeviceOutcome::Close);
    }

    #[test]
    fn enter_and_space_toggle_lights() {
        let mut editor = full_editor();

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::SetLights(true)
        );
        editor.lights_on = true;
        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::SetLights(false)
        );
    }

    #[test]
    fn enter_on_read_only_rows_is_a_noop() {
        let mut editor = full_editor();

        editor.handle_key(press(KeyCode::Down));
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        editor.handle_key(press(KeyCode::Down));
        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
    }

    #[test]
    fn release_events_are_ignored() {
        let mut editor = full_editor();
        let release = KeyEvent {
            code: KeyCode::Enter,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
            state: crossterm::event::KeyEventState::NONE,
        };

        assert_eq!(editor.handle_key(release), DeviceOutcome::Continue);
        assert_eq!(editor.handle_key(press(KeyCode::Esc)), DeviceOutcome::Close);
    }

    #[test]
    fn from_state_copies_the_device_snapshot() {
        let mut state = UiState::new(10, crate::cli::Mode::Normal);
        state.device_name = "Test Device".to_string();
        state.capabilities = vec!["lights".to_string()];
        state.mic_muted = Some(true);
        state.mic_attached = Some(false);
        state.chatmix = Some(64);
        state.lights_on = true;

        let editor = DeviceEditor::from_state(&state);

        assert_eq!(editor.device_name, "Test Device");
        assert_eq!(editor.rows(), full_without_caps());
        assert_eq!(editor.mic_muted, Some(true));
        assert!(editor.lights_on);
    }

    fn full_without_caps() -> Vec<DeviceRow> {
        vec![DeviceRow::Lights, DeviceRow::Mic, DeviceRow::MicAttached]
    }

    fn apply_outcome(editor: &mut DeviceEditor, outcome: DeviceOutcome) {
        match outcome {
            DeviceOutcome::SetLights(on) => editor.lights_on = on,
            DeviceOutcome::SetVolume(level) => {
                editor.volume = level;
                editor.volume_reported = None;
            }
            DeviceOutcome::SetVolumeLimiter(on) => editor.volume_limiter = on,
            DeviceOutcome::SetAnc(mode) => editor.anc_mode = mode,
            DeviceOutcome::SetEqualizerPreset(index) => {
                editor.equalizer_preset = index;
                editor.equalizer_mode = Some(EqualizerMode::Preset);
            }
            DeviceOutcome::SetEqualizerCurve(bands) => {
                editor.equalizer_curve = Some(bands);
                editor.equalizer_mode = Some(EqualizerMode::Custom);
            }
            DeviceOutcome::SetParametricEqualizer(bands) => {
                editor.parametric_equalizer = Some(bands);
                editor.equalizer_mode = Some(EqualizerMode::Parametric);
            }
            DeviceOutcome::SetMicVolume(level) => editor.mic_volume = level,
            DeviceOutcome::SetNoiseFilter(filter) => editor.noise_filter = filter,
            DeviceOutcome::SetRotateToMute(on) => editor.rotate_to_mute = on,
            DeviceOutcome::SetMicMuteLedBrightness(brightness) => {
                editor.mic_mute_led_brightness = brightness;
            }
            DeviceOutcome::SetLightColor(color) => {
                editor.light_color = Some(color);
                editor.lights_on = true;
            }
            DeviceOutcome::SetNotificationSound(on) => editor.notification_sound = on,
            DeviceOutcome::SetVoicePrompts(on) => editor.voice_prompts = on,
            DeviceOutcome::SetInactiveTime(minutes) => {
                editor.inactive_time = minutes.min(INACTIVE_TIME_MAX);
            }
            DeviceOutcome::SetBtWhenPoweredOn(on) => editor.bt_when_powered_on = on,
            DeviceOutcome::SetBtCallVolume(level) => {
                editor.bt_call_volume = level.min(BT_CALL_VOLUME_MAX);
            }
            DeviceOutcome::SetAncStartupMode(mode) => editor.anc_startup_mode = mode,
            DeviceOutcome::SetAncButtonModes(modes) => editor.anc_button_modes = modes,
            DeviceOutcome::Continue | DeviceOutcome::Close => {}
        }
    }

    fn select_row(editor: &mut DeviceEditor, row: DeviceRow) {
        for _ in 0..editor.rows().len() {
            if editor.selected_row() == Some(row) {
                return;
            }
            editor.handle_key(press(KeyCode::Down));
        }
        panic!("row {row:?} not available");
    }

    fn all_controls_editor() -> DeviceEditor {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![
                "lights".to_string(),
                "light color".to_string(),
                "notification sound".to_string(),
                "voice prompts".to_string(),
                "headset volume".to_string(),
                "volume limiter".to_string(),
                "anc".to_string(),
                "equalizer preset".to_string(),
                "equalizer".to_string(),
                "parametric equalizer".to_string(),
                "microphone volume".to_string(),
                "microphone noise filter".to_string(),
                "rotate to mute".to_string(),
                "microphone mute led brightness".to_string(),
                "inactive time".to_string(),
                "bluetooth when powered on".to_string(),
                "bluetooth call volume".to_string(),
                "anc startup mode".to_string(),
                "anc button modes".to_string(),
                "microphone mute status".to_string(),
                "microphone attachment status".to_string(),
            ],
            Some(false),
            Some(true),
            false,
        );
        editor.volume_reported = Some(77);
        editor.equalizer_presets = vec![
            "flat".to_string(),
            "bass boost".to_string(),
            "treble boost".to_string(),
            "v-shape".to_string(),
        ];
        editor.equalizer_presets_count = Some(4);
        editor
    }

    #[test]
    fn volume_anc_and_eq_rows_depend_on_capabilities_and_reads() {
        for (capability, expected) in [
            ("headset volume", DeviceRow::Volume),
            ("anc", DeviceRow::Anc),
            ("equalizer preset", DeviceRow::Equalizer),
        ] {
            let editor =
                DeviceEditor::new("Device", vec![capability.to_string()], None, None, false);

            assert_eq!(editor.rows(), vec![expected], "{capability}");
        }

        let mut editor = DeviceEditor::new("Device", Vec::new(), None, None, false);
        editor.volume_reported = Some(77);
        assert_eq!(editor.rows(), vec![DeviceRow::Volume]);
        editor.volume_reported = None;
        assert!(editor.rows().is_empty());
    }

    #[test]
    fn all_controls_are_listed_in_display_order() {
        assert_eq!(
            all_controls_editor().rows(),
            vec![
                DeviceRow::Lights,
                DeviceRow::LightColor,
                DeviceRow::NotificationSound,
                DeviceRow::VoicePrompts,
                DeviceRow::Volume,
                DeviceRow::VolumeLimiter,
                DeviceRow::Anc,
                DeviceRow::Equalizer,
                DeviceRow::MicVolume,
                DeviceRow::NoiseFilter,
                DeviceRow::RotateToMute,
                DeviceRow::MicMuteLedBrightness,
                DeviceRow::InactiveTime,
                DeviceRow::BtWhenPoweredOn,
                DeviceRow::BtCallVolume,
                DeviceRow::AncStartupMode,
                DeviceRow::AncButtonModes,
                DeviceRow::Mic,
                DeviceRow::MicAttached,
            ]
        );
    }

    #[test]
    fn lights_sound_rows_depend_on_exact_capabilities() {
        for (capability, expected) in [
            ("light color", DeviceRow::LightColor),
            ("notification sound", DeviceRow::NotificationSound),
            ("voice prompts", DeviceRow::VoicePrompts),
        ] {
            let editor =
                DeviceEditor::new("Device", vec![capability.to_string()], None, None, false);

            assert_eq!(editor.rows(), vec![expected], "{capability}");
        }

        for capability in [
            "lightcolor",
            "light colour",
            "notifications",
            "voice prompt",
        ] {
            let editor =
                DeviceEditor::new("Device", vec![capability.to_string()], None, None, false);
            assert!(editor.rows().is_empty(), "{capability}");
        }
    }

    #[test]
    fn enter_starts_volume_digit_edit_and_commits_a_new_level() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::Volume);

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(editor.is_editing_volume());
        assert_eq!(editor.volume_buffer(), "77");

        editor.handle_key(press(KeyCode::Char('6')));
        editor.handle_key(press(KeyCode::Char('4')));
        assert_eq!(editor.volume_buffer(), "64");

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::SetVolume(64)
        );
        assert!(!editor.is_editing_volume());
    }

    #[test]
    fn committing_the_same_volume_is_a_noop() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::Volume);
        editor.handle_key(press(KeyCode::Enter));

        for digit in ['7', '7'] {
            editor.handle_key(press(KeyCode::Char(digit)));
        }

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_volume());
        assert_eq!(editor.volume, 77);
    }

    #[test]
    fn volume_digits_above_max_are_rejected_with_a_message() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::Volume);
        editor.handle_key(press(KeyCode::Enter));

        for digit in ['1', '2'] {
            editor.handle_key(press(KeyCode::Char(digit)));
        }
        editor.handle_key(press(KeyCode::Char('9')));

        assert_eq!(editor.volume_buffer(), "12");
        assert_eq!(
            editor.message.as_deref(),
            Some("Volume must be between 0 and 128")
        );
    }

    #[test]
    fn volume_edit_rejects_an_empty_buffer_and_supports_backspace() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::Volume);
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Backspace));
        editor.handle_key(press(KeyCode::Backspace));

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(editor.is_editing_volume());
        assert_eq!(
            editor.message.as_deref(),
            Some("Volume must be between 0 and 128")
        );

        editor.handle_key(press(KeyCode::Char('5')));
        assert_eq!(editor.volume_buffer(), "5");
        editor.handle_key(press(KeyCode::Backspace));
        assert_eq!(editor.volume_buffer(), "");
    }

    #[test]
    fn escape_cancels_volume_editing_without_closing_the_modal() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::Volume);
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('9')));

        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_volume());
        assert_eq!(editor.volume, 77);
        assert_eq!(editor.message, None);

        assert_eq!(editor.handle_key(press(KeyCode::Esc)), DeviceOutcome::Close);
    }

    #[test]
    fn space_does_not_start_volume_editing() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::Volume);

        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_volume());
    }

    #[test]
    fn arrows_on_volume_row_navigate_instead_of_changing_volume() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::Volume);
        assert_eq!(editor.selected_row(), Some(DeviceRow::Volume));
        let before = editor.volume;

        for (key, expected_row) in [
            (KeyCode::Down, Some(DeviceRow::VolumeLimiter)),
            (KeyCode::Down, Some(DeviceRow::Anc)),
            (KeyCode::Up, Some(DeviceRow::VolumeLimiter)),
            (KeyCode::Up, Some(DeviceRow::Volume)),
            (KeyCode::Up, Some(DeviceRow::VoicePrompts)),
            (KeyCode::Down, Some(DeviceRow::Volume)),
        ] {
            let outcome = editor.handle_key(press(key));
            assert_eq!(outcome, DeviceOutcome::Continue);
            assert_eq!(editor.selected_row(), expected_row);
            assert_eq!(editor.volume, before);
        }

        for key in [KeyCode::Left, KeyCode::Right] {
            assert_eq!(editor.handle_key(press(key)), DeviceOutcome::Continue);
            assert_eq!(editor.selected_row(), Some(DeviceRow::Volume));
            assert_eq!(editor.volume, before);
        }
    }

    #[test]
    fn enter_cycles_anc_off_noise_cancelling_and_ambient() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::Anc);

        assert_eq!(editor.selected_row(), Some(DeviceRow::Anc));
        assert_eq!(editor.anc_mode, AncMode::Off);

        for expected in [AncMode::NoiseCancelling, AncMode::Ambient, AncMode::Off] {
            let outcome = editor.handle_key(press(KeyCode::Enter));
            assert_eq!(outcome, DeviceOutcome::SetAnc(expected));
            apply_outcome(&mut editor, outcome);
            assert_eq!(editor.anc_mode, expected);
        }
    }

    #[test]
    fn space_also_cycles_anc() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::Anc);

        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::SetAnc(AncMode::NoiseCancelling)
        );
    }

    #[test]
    fn enter_cycles_equalizer_presets_and_wraps_around() {
        let mut editor = all_controls_editor();
        editor.equalizer_preset = 3;
        select_row(&mut editor, DeviceRow::Equalizer);

        assert_eq!(editor.selected_row(), Some(DeviceRow::Equalizer));
        assert_eq!(editor.equalizer_preset_label(), "v-shape (4/4)");
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));

        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetEqualizerPreset(0));
        apply_outcome(&mut editor, outcome);
        assert_eq!(editor.equalizer_preset_label(), "flat (1/4)");

        let outcome = editor.handle_key(press(KeyCode::Char(' ')));
        assert_eq!(outcome, DeviceOutcome::SetEqualizerPreset(1));
        apply_outcome(&mut editor, outcome);
        assert_eq!(editor.equalizer_preset_label(), "bass boost (2/4)");
    }

    #[test]
    fn equalizer_presets_fall_back_to_generic_names_for_the_reported_count() {
        let mut editor = DeviceEditor::new(
            "Device",
            vec!["equalizer preset".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_presets_count = Some(4);

        assert_eq!(editor.rows(), vec![DeviceRow::Equalizer]);
        assert_eq!(editor.equalizer_preset_label(), "Preset 1 (1/4)");
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));

        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetEqualizerPreset(1));
        apply_outcome(&mut editor, outcome);
        assert_eq!(editor.equalizer_preset_label(), "Preset 2 (2/4)");
    }

    #[test]
    fn a_single_equalizer_preset_is_not_rewritten() {
        let mut editor = DeviceEditor::new(
            "Device",
            vec!["equalizer preset".to_string()],
            None,
            None,
            false,
        );

        assert_eq!(editor.equalizer_preset_label(), "Preset 1 (1/1)");
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
    }

    fn hub(editor: &DeviceEditor) -> &EqualizerHub {
        match editor.view() {
            DeviceView::EqualizerHub(hub) => hub,
            other => panic!("expected equalizer hub, got {other:?}"),
        }
    }

    #[test]
    fn equalizer_row_appears_for_any_equalizer_capability() {
        for capability in ["equalizer preset", "equalizer", "parametric equalizer"] {
            let editor =
                DeviceEditor::new("Device", vec![capability.to_string()], None, None, false);
            assert_eq!(editor.rows(), vec![DeviceRow::Equalizer], "{capability}");
        }

        for capabilities in [
            vec!["equalizer preset", "equalizer"],
            vec!["equalizer preset", "parametric equalizer"],
            vec!["equalizer", "parametric equalizer"],
            vec!["equalizer preset", "equalizer", "parametric equalizer"],
        ] {
            let editor = DeviceEditor::new(
                "Device",
                capabilities.iter().map(|cap| cap.to_string()).collect(),
                None,
                None,
                false,
            );
            assert_eq!(
                editor.rows(),
                vec![DeviceRow::Equalizer],
                "{capabilities:?}"
            );
        }

        let empty = DeviceEditor::new("Device", Vec::new(), None, None, false);
        assert!(empty.rows().is_empty());

        let other = DeviceEditor::new("Device", vec!["lights".to_string()], None, None, false);
        assert!(
            !other.rows().contains(&DeviceRow::Equalizer),
            "{:?}",
            other.rows()
        );
    }

    #[test]
    fn equalizer_hub_lists_only_available_modes_in_order() {
        for (capabilities, expected) in [
            (vec!["equalizer preset"], vec![EqualizerMode::Preset]),
            (vec!["equalizer"], vec![EqualizerMode::Custom]),
            (
                vec!["parametric equalizer"],
                vec![EqualizerMode::Parametric],
            ),
            (
                vec!["equalizer preset", "equalizer", "parametric equalizer"],
                vec![
                    EqualizerMode::Preset,
                    EqualizerMode::Custom,
                    EqualizerMode::Parametric,
                ],
            ),
        ] {
            let mut editor = eq_editor(&capabilities);
            editor.handle_key(press(KeyCode::Enter));
            assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));
            assert_eq!(
                hub(&editor).modes(),
                expected.as_slice(),
                "{capabilities:?}"
            );
        }

        let mut editor = eq_editor(&["equalizer preset"]);
        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));
    }

    #[test]
    fn equalizer_hub_selects_active_mode_or_first_available() {
        for (mode, expected_index, expected_mode) in [
            (None, 0, EqualizerMode::Preset),
            (Some(EqualizerMode::Preset), 0, EqualizerMode::Preset),
            (Some(EqualizerMode::Custom), 1, EqualizerMode::Custom),
            (
                Some(EqualizerMode::Parametric),
                2,
                EqualizerMode::Parametric,
            ),
        ] {
            let mut editor = eq_editor(&["equalizer preset", "equalizer", "parametric equalizer"]);
            editor.equalizer_mode = mode;
            editor.handle_key(press(KeyCode::Enter));
            let hub = hub(&editor);
            assert_eq!(hub.selected(), expected_index, "{mode:?}");
            assert_eq!(hub.selected_mode(), Some(expected_mode), "{mode:?}");
        }

        let mut editor = eq_editor(&["equalizer preset", "equalizer"]);
        editor.equalizer_mode = Some(EqualizerMode::Parametric);
        editor.handle_key(press(KeyCode::Enter));
        assert_eq!(hub(&editor).selected(), 0);
        assert_eq!(hub(&editor).selected_mode(), Some(EqualizerMode::Preset));

        let mut editor = eq_editor(&["equalizer"]);
        editor.equalizer_mode = Some(EqualizerMode::Preset);
        editor.handle_key(press(KeyCode::Enter));
        assert_eq!(hub(&editor).selected(), 0);
        assert_eq!(hub(&editor).selected_mode(), Some(EqualizerMode::Custom));
    }

    #[test]
    fn equalizer_hub_navigation_wraps_clamps_and_ignores_other_keys() {
        let mut editor = eq_editor(&["equalizer preset", "equalizer", "parametric equalizer"]);
        editor.handle_key(press(KeyCode::Enter));
        assert_eq!(hub(&editor).selected(), 0);

        for (key, expected) in [
            (KeyCode::Up, 2),
            (KeyCode::Tab, 0),
            (KeyCode::Down, 1),
            (KeyCode::BackTab, 0),
            (KeyCode::End, 2),
            (KeyCode::Home, 0),
            (KeyCode::PageDown, 2),
            (KeyCode::PageUp, 0),
        ] {
            assert_eq!(
                editor.handle_key(press(key)),
                DeviceOutcome::Continue,
                "{key:?}"
            );
            assert_eq!(hub(&editor).selected(), expected, "{key:?}");
        }

        for code in [
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Char('q'),
            KeyCode::Char('a'),
        ] {
            assert_eq!(
                editor.handle_key(press(code)),
                DeviceOutcome::Continue,
                "{code:?}"
            );
            assert_eq!(hub(&editor).selected(), 0, "{code:?}");
        }
    }

    #[test]
    fn equalizer_hub_preset_cycling_wraps_and_handles_mode_switch() {
        let mut editor = eq_editor(&["equalizer preset", "equalizer", "parametric equalizer"]);
        editor.equalizer_presets = vec!["flat".to_string(), "bass".to_string()];
        editor.equalizer_presets_count = Some(2);
        editor.equalizer_preset = 1;
        editor.equalizer_mode = Some(EqualizerMode::Custom);
        editor.handle_key(press(KeyCode::Enter));
        assert_eq!(hub(&editor).selected(), 1);
        editor.handle_key(press(KeyCode::Home));
        assert_eq!(hub(&editor).selected(), 0);

        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetEqualizerPreset(0));
        apply_outcome(&mut editor, outcome);
        assert_eq!(editor.equalizer_mode, Some(EqualizerMode::Preset));
        assert_eq!(editor.equalizer_label(), "preset · flat (1/2)");

        let outcome = editor.handle_key(press(KeyCode::Char(' ')));
        assert_eq!(outcome, DeviceOutcome::SetEqualizerPreset(1));
        apply_outcome(&mut editor, outcome);
        assert_eq!(editor.equalizer_label(), "preset · bass (2/2)");
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));

        // Switching to preset from another active mode writes even when the
        // preset index does not change; staying in preset mode skips it.
        let mut single = eq_editor(&["equalizer preset", "equalizer"]);
        single.equalizer_presets = vec!["flat".to_string()];
        single.equalizer_presets_count = Some(1);
        single.equalizer_preset = 0;
        single.equalizer_mode = Some(EqualizerMode::Custom);
        single.handle_key(press(KeyCode::Enter));
        assert_eq!(hub(&single).selected(), 1);
        single.handle_key(press(KeyCode::Up));
        assert_eq!(hub(&single).selected(), 0);
        let outcome = single.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetEqualizerPreset(0));
        apply_outcome(&mut single, outcome);
        assert_eq!(single.equalizer_mode, Some(EqualizerMode::Preset));
        assert_eq!(
            single.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
    }

    #[test]
    fn equalizer_hub_opens_custom_and_parametric_editors() {
        let mut custom = eq_editor(&["equalizer preset", "equalizer", "parametric equalizer"]);
        custom.equalizer_mode = Some(EqualizerMode::Custom);
        custom.handle_key(press(KeyCode::Enter));
        assert_eq!(hub(&custom).selected_mode(), Some(EqualizerMode::Custom));
        assert_eq!(
            custom.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(custom.view(), DeviceView::EqualizerCurve(_)));

        let mut parametric = eq_editor(&["equalizer preset", "equalizer", "parametric equalizer"]);
        parametric.handle_key(press(KeyCode::Enter));
        parametric.handle_key(press(KeyCode::End));
        assert_eq!(
            hub(&parametric).selected_mode(),
            Some(EqualizerMode::Parametric)
        );
        assert_eq!(
            parametric.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert!(matches!(parametric.view(), DeviceView::Parametric(_)));
    }

    #[test]
    fn escape_from_equalizer_hub_returns_to_list_and_preserves_selection() {
        let mut editor = eq_editor(&full_eq_capabilities());
        select_row(&mut editor, DeviceRow::Equalizer);
        let selected = editor.selected();
        assert_eq!(selected, 4);

        editor.handle_key(press(KeyCode::Enter));
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));
        editor.handle_key(press(KeyCode::Down));
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert_eq!(editor.view(), &DeviceView::List);
        assert_eq!(editor.selected(), selected);
        assert_eq!(editor.selected_row(), Some(DeviceRow::Equalizer));
        assert_eq!(editor.message, None);

        assert_eq!(editor.handle_key(press(KeyCode::Esc)), DeviceOutcome::Close);
    }

    #[test]
    fn from_state_uses_read_volume_and_remembers_local_controls() {
        let mut state = UiState::new(10, crate::cli::Mode::Normal);
        state.device_name = "Test Device".to_string();
        state.capabilities = vec![
            "headset volume".to_string(),
            "anc".to_string(),
            "equalizer preset".to_string(),
        ];
        state.reported_volume = Some(55);
        state.device_state = crate::app::DeviceState {
            volume: Some(30),
            anc: Some(AncMode::Ambient),
            equalizer_preset: Some(2),
            lights_on: None,
            ..crate::app::DeviceState::default()
        };
        state.equalizer_presets =
            vec!["flat".to_string(), "bass".to_string(), "treble".to_string()];
        state.equalizer_presets_count = Some(3);

        let editor = DeviceEditor::from_state(&state);

        assert_eq!(editor.volume, 55);
        assert_eq!(editor.volume_reported, Some(55));
        assert_eq!(editor.anc_mode, AncMode::Ambient);
        assert_eq!(editor.equalizer_preset, 2);
        assert_eq!(editor.equalizer_preset_label(), "treble (3/3)");
    }

    #[test]
    fn from_state_falls_back_to_cached_volume_without_a_read() {
        let mut state = UiState::new(10, crate::cli::Mode::Normal);
        state.device_state.volume = Some(30);

        let editor = DeviceEditor::from_state(&state);

        assert_eq!(editor.volume, 30);
        assert_eq!(editor.volume_reported, None);
    }

    fn mic_controls_editor() -> DeviceEditor {
        DeviceEditor::new(
            "Test Device",
            vec![
                "microphone volume".to_string(),
                "microphone noise filter".to_string(),
                "rotate to mute".to_string(),
                "microphone mute led brightness".to_string(),
            ],
            None,
            None,
            false,
        )
    }

    #[test]
    fn mic_control_rows_use_exact_capabilities() {
        for (capability, expected) in [
            ("microphone volume", DeviceRow::MicVolume),
            ("microphone noise filter", DeviceRow::NoiseFilter),
            ("rotate to mute", DeviceRow::RotateToMute),
            (
                "microphone mute led brightness",
                DeviceRow::MicMuteLedBrightness,
            ),
        ] {
            let editor =
                DeviceEditor::new("Device", vec![capability.to_string()], None, None, false);
            assert_eq!(editor.rows(), vec![expected], "{capability}");
        }

        for capability in [
            "microphone",
            "noise filter",
            "rotate to mute enabled",
            "microphone mute led",
        ] {
            let editor =
                DeviceEditor::new("Device", vec![capability.to_string()], None, None, false);
            assert!(editor.rows().is_empty(), "{capability}");
        }

        let read_only = DeviceEditor::new("Device", Vec::new(), Some(false), Some(true), false);
        assert_eq!(
            read_only.rows(),
            vec![DeviceRow::Mic, DeviceRow::MicAttached]
        );

        let editor = mic_controls_editor();
        assert_eq!(
            editor.rows(),
            vec![
                DeviceRow::MicVolume,
                DeviceRow::NoiseFilter,
                DeviceRow::RotateToMute,
                DeviceRow::MicMuteLedBrightness,
            ]
        );
    }

    #[test]
    fn all_controls_including_mic_rows_are_listed_in_display_order() {
        let editor = DeviceEditor::new(
            "Device",
            vec![
                "lights".to_string(),
                "headset volume".to_string(),
                "volume limiter".to_string(),
                "anc".to_string(),
                "equalizer preset".to_string(),
                "equalizer".to_string(),
                "parametric equalizer".to_string(),
                "microphone volume".to_string(),
                "microphone noise filter".to_string(),
                "rotate to mute".to_string(),
                "microphone mute led brightness".to_string(),
                "microphone mute status".to_string(),
                "microphone attachment status".to_string(),
            ],
            Some(false),
            Some(true),
            false,
        );

        assert_eq!(
            editor.rows(),
            vec![
                DeviceRow::Lights,
                DeviceRow::Volume,
                DeviceRow::VolumeLimiter,
                DeviceRow::Anc,
                DeviceRow::Equalizer,
                DeviceRow::MicVolume,
                DeviceRow::NoiseFilter,
                DeviceRow::RotateToMute,
                DeviceRow::MicMuteLedBrightness,
                DeviceRow::Mic,
                DeviceRow::MicAttached,
            ]
        );
    }

    #[test]
    fn mic_control_rows_start_with_display_defaults() {
        let editor = mic_controls_editor();

        assert_eq!(editor.mic_volume, 64);
        assert_eq!(editor.noise_filter, NoiseFilter::Off);
        assert!(!editor.rotate_to_mute);
        assert_eq!(editor.mic_mute_led_brightness, 1);
    }

    #[test]
    fn enter_and_space_cycle_the_noise_filter() {
        let mut editor = mic_controls_editor();
        editor.handle_key(press(KeyCode::Down));
        assert_eq!(editor.selected_row(), Some(DeviceRow::NoiseFilter));
        assert_eq!(editor.noise_filter, NoiseFilter::Off);

        for (key, expected) in [
            (KeyCode::Enter, NoiseFilter::Low),
            (KeyCode::Char(' '), NoiseFilter::High),
            (KeyCode::Enter, NoiseFilter::Off),
        ] {
            let outcome = editor.handle_key(press(key));
            assert_eq!(outcome, DeviceOutcome::SetNoiseFilter(expected));
            apply_outcome(&mut editor, outcome);
            assert_eq!(editor.noise_filter, expected);
        }
    }

    #[test]
    fn enter_and_space_toggle_rotate_to_mute() {
        let mut editor = mic_controls_editor();
        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Down));
        assert_eq!(editor.selected_row(), Some(DeviceRow::RotateToMute));
        assert!(!editor.rotate_to_mute);

        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetRotateToMute(true));
        apply_outcome(&mut editor, outcome);
        assert!(editor.rotate_to_mute);

        let outcome = editor.handle_key(press(KeyCode::Char(' ')));
        assert_eq!(outcome, DeviceOutcome::SetRotateToMute(false));
        apply_outcome(&mut editor, outcome);
        assert!(!editor.rotate_to_mute);
    }

    #[test]
    fn enter_and_space_cycle_the_mic_mute_led_brightness() {
        let mut editor = mic_controls_editor();
        for _ in 0..3 {
            editor.handle_key(press(KeyCode::Down));
        }
        assert_eq!(editor.selected_row(), Some(DeviceRow::MicMuteLedBrightness));
        assert_eq!(editor.mic_mute_led_brightness, 1);

        for (key, expected) in [
            (KeyCode::Enter, 2),
            (KeyCode::Char(' '), 3),
            (KeyCode::Enter, 0),
            (KeyCode::Char(' '), 1),
        ] {
            let outcome = editor.handle_key(press(key));
            assert_eq!(outcome, DeviceOutcome::SetMicMuteLedBrightness(expected));
            assert_eq!(editor.numeric_edit_row(), None);
            apply_outcome(&mut editor, outcome);
            assert_eq!(editor.mic_mute_led_brightness, expected);
        }
    }

    #[test]
    fn enter_starts_mic_volume_edit_and_commits_a_new_level() {
        let mut editor = mic_controls_editor();
        assert_eq!(editor.selected_row(), Some(DeviceRow::MicVolume));

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(editor.is_editing_mic_volume());
        assert!(!editor.is_editing_volume());
        assert_eq!(editor.mic_volume_buffer(), "64");

        editor.handle_key(press(KeyCode::Char('7')));
        editor.handle_key(press(KeyCode::Char('2')));
        assert_eq!(editor.mic_volume_buffer(), "72");

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::SetMicVolume(72)
        );
        assert!(!editor.is_editing_mic_volume());
    }

    #[test]
    fn committing_the_same_mic_volume_is_a_noop() {
        let mut editor = mic_controls_editor();
        editor.handle_key(press(KeyCode::Enter));

        for digit in ['6', '4'] {
            editor.handle_key(press(KeyCode::Char(digit)));
        }

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_mic_volume());
        assert_eq!(editor.mic_volume, 64);
    }

    #[test]
    fn mic_volume_digits_above_max_are_rejected_with_a_message() {
        let mut editor = mic_controls_editor();
        editor.handle_key(press(KeyCode::Enter));

        for digit in ['1', '2'] {
            editor.handle_key(press(KeyCode::Char(digit)));
        }
        editor.handle_key(press(KeyCode::Char('9')));

        assert_eq!(editor.mic_volume_buffer(), "12");
        assert_eq!(
            editor.message.as_deref(),
            Some("Mic volume must be between 0 and 128")
        );
    }

    #[test]
    fn mic_volume_edit_rejects_an_empty_buffer_and_supports_backspace() {
        let mut editor = mic_controls_editor();
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Backspace));
        editor.handle_key(press(KeyCode::Backspace));

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(editor.is_editing_mic_volume());
        assert_eq!(
            editor.message.as_deref(),
            Some("Mic volume must be between 0 and 128")
        );

        editor.handle_key(press(KeyCode::Char('5')));
        assert_eq!(editor.mic_volume_buffer(), "5");
        editor.handle_key(press(KeyCode::Backspace));
        assert_eq!(editor.mic_volume_buffer(), "");
    }

    #[test]
    fn escape_cancels_mic_volume_editing_without_closing_the_modal() {
        let mut editor = mic_controls_editor();
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('9')));

        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_mic_volume());
        assert_eq!(editor.mic_volume, 64);
        assert_eq!(editor.message, None);

        assert_eq!(editor.handle_key(press(KeyCode::Esc)), DeviceOutcome::Close);
    }

    #[test]
    fn space_does_not_start_mic_volume_editing() {
        let mut editor = mic_controls_editor();

        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_mic_volume());
    }

    #[test]
    fn from_state_copies_mic_control_values() {
        let mut state = UiState::new(10, crate::cli::Mode::Normal);
        state.device_name = "Test Device".to_string();
        state.capabilities = vec![
            "microphone volume".to_string(),
            "microphone noise filter".to_string(),
            "rotate to mute".to_string(),
            "microphone mute led brightness".to_string(),
        ];
        state.device_state = crate::app::DeviceState {
            mic_volume: Some(100),
            noise_filter: Some(NoiseFilter::High),
            rotate_to_mute: Some(true),
            mic_mute_led_brightness: Some(2),
            ..crate::app::DeviceState::default()
        };

        let editor = DeviceEditor::from_state(&state);

        assert_eq!(editor.mic_volume, 100);
        assert_eq!(editor.noise_filter, NoiseFilter::High);
        assert!(editor.rotate_to_mute);
        assert_eq!(editor.mic_mute_led_brightness, 2);
        assert_eq!(
            editor.rows(),
            vec![
                DeviceRow::MicVolume,
                DeviceRow::NoiseFilter,
                DeviceRow::RotateToMute,
                DeviceRow::MicMuteLedBrightness,
            ]
        );
    }

    #[test]
    fn from_state_uses_mic_display_defaults_when_cache_is_empty() {
        let state = UiState::new(10, crate::cli::Mode::Normal);

        let editor = DeviceEditor::from_state(&state);

        assert_eq!(editor.mic_volume, 64);
        assert_eq!(editor.noise_filter, NoiseFilter::Off);
        assert!(!editor.rotate_to_mute);
        assert_eq!(editor.mic_mute_led_brightness, 1);
    }

    // -- lights and sounds --------------------------------------------------

    fn light_color_editor() -> DeviceEditor {
        DeviceEditor::new("Device", vec!["light color".to_string()], None, None, false)
    }

    fn open_picker(editor: &mut DeviceEditor) {
        select_row(editor, DeviceRow::LightColor);
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(editor.is_color_picker_open());
    }

    #[test]
    fn light_color_defaults_to_white_and_enter_or_space_opens_the_picker() {
        assert_eq!(
            light_color_editor().current_light_color(),
            Rgb::new(255, 255, 255)
        );

        let mut editor = light_color_editor();
        open_picker(&mut editor);
        let picker = editor.color_picker().expect("picker open");
        assert_eq!(picker.highlighted_color(), Rgb::new(255, 255, 255));
        assert_eq!((picker.row(), picker.col()), (0, 7));
        assert!(!picker.is_hex_mode());

        let mut space = light_color_editor();
        assert_eq!(
            space.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert!(space.is_color_picker_open());
        assert_eq!(space.current_light_color(), Rgb::new(255, 255, 255));
    }

    #[test]
    fn picker_navigation_applies_with_enter_or_space_and_closes_first() {
        let mut editor = light_color_editor();
        open_picker(&mut editor);
        editor.handle_key(press(KeyCode::Home));
        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Down));
        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetLightColor(Rgb::new(255, 0, 0)));
        assert!(!editor.is_color_picker_open());

        let mut editor = light_color_editor();
        open_picker(&mut editor);
        editor.handle_key(press(KeyCode::Home));
        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Right));
        let outcome = editor.handle_key(press(KeyCode::Char(' ')));
        assert_eq!(outcome, DeviceOutcome::SetLightColor(Rgb::new(255, 128, 0)));
        assert!(!editor.is_color_picker_open());
    }

    #[test]
    fn picker_ignores_other_keys_and_blocks_the_list_while_open() {
        let mut editor = DeviceEditor::new(
            "Device",
            vec!["lights".to_string(), "light color".to_string()],
            None,
            None,
            false,
        );
        open_picker(&mut editor);
        let selected_before = editor.selected();
        assert_eq!(editor.selected_row(), Some(DeviceRow::LightColor));

        for character in ['x', 'm', 'q', '1', '#'] {
            assert_eq!(
                editor.handle_key(press(KeyCode::Char(character))),
                DeviceOutcome::Continue
            );
        }
        assert_eq!(editor.selected(), selected_before);
        assert!(editor.is_color_picker_open());

        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_color_picker_open());
        assert_eq!(editor.selected_row(), Some(DeviceRow::LightColor));
        assert_eq!(editor.handle_key(press(KeyCode::Esc)), DeviceOutcome::Close);
    }

    #[test]
    fn picker_hex_mode_replaces_prefill_and_accepts_optional_hash() {
        let mut editor = light_color_editor();
        editor.light_color = Some(Rgb::new(0, 0, 255));
        open_picker(&mut editor);
        editor.handle_key(press(KeyCode::Tab));
        assert!(editor.color_picker().unwrap().is_hex_mode());
        assert_eq!(editor.color_picker().unwrap().hex_buffer(), "0000ff");

        for character in ['#', '1', 'A', '2', 'b', '3', 'C'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        assert_eq!(editor.color_picker().unwrap().hex_buffer(), "1a2b3c");
        assert_eq!(
            editor.color_picker().unwrap().hex_preview(),
            Some(Rgb::new(0x1a, 0x2b, 0x3c))
        );
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::SetLightColor(Rgb::new(0x1a, 0x2b, 0x3c))
        );
        assert!(!editor.is_color_picker_open());
    }

    #[test]
    fn picker_hex_mode_replaces_prefill_on_the_first_digit() {
        let mut editor = light_color_editor();
        editor.light_color = Some(Rgb::new(0, 0, 255));
        open_picker(&mut editor);
        editor.handle_key(press(KeyCode::Tab));

        for character in ['f', 'f', '0', '0', 'a', 'a'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }

        assert_eq!(editor.color_picker().unwrap().hex_buffer(), "ff00aa");
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::SetLightColor(Rgb::new(0xff, 0x00, 0xaa))
        );
    }

    #[test]
    fn picker_hex_mode_ignores_hash_and_non_hex_and_supports_backspace() {
        let mut editor = light_color_editor();
        open_picker(&mut editor);
        editor.handle_key(press(KeyCode::Tab));

        for character in ['#', 'g', 'Z', ' ', '-', '!'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        assert_eq!(editor.color_picker().unwrap().hex_buffer(), "ffffff");

        for _ in 0..6 {
            editor.handle_key(press(KeyCode::Backspace));
        }
        assert_eq!(editor.color_picker().unwrap().hex_buffer(), "");
        assert_eq!(editor.color_picker().unwrap().hex_preview(), None);

        for character in ['a', 'b', 'c', 'd', 'e', 'f', '9'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        assert_eq!(editor.color_picker().unwrap().hex_buffer(), "abcdef");
    }

    #[test]
    fn picker_hex_mode_rejects_incomplete_and_empty_input_and_stays_open() {
        let mut editor = light_color_editor();
        open_picker(&mut editor);
        editor.handle_key(press(KeyCode::Tab));

        for character in ['f', 'f', 'f'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(editor.is_color_picker_open());
        assert!(editor.color_picker().unwrap().is_hex_mode());
        assert_eq!(
            editor.color_picker().unwrap().error(),
            Some(LIGHT_COLOR_ERROR)
        );
        assert_eq!(editor.color_picker().unwrap().hex_buffer(), "fff");

        for character in ['0', '0', '0'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        assert_eq!(editor.color_picker().unwrap().error(), None);
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::SetLightColor(Rgb::new(0xff, 0xf0, 0x00))
        );

        let mut empty = light_color_editor();
        open_picker(&mut empty);
        empty.handle_key(press(KeyCode::Tab));
        for _ in 0..6 {
            empty.handle_key(press(KeyCode::Backspace));
        }
        assert_eq!(
            empty.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(empty.is_color_picker_open());
        assert_eq!(
            empty.color_picker().unwrap().error(),
            Some(LIGHT_COLOR_ERROR)
        );
    }

    #[test]
    fn committing_the_same_light_color_closes_picker_without_write() {
        let mut editor = light_color_editor();
        editor.light_color = Some(Rgb::new(0, 0, 255));
        open_picker(&mut editor);
        assert_eq!(
            editor.color_picker().unwrap().highlighted_color(),
            Rgb::new(0, 0, 255)
        );
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_color_picker_open());

        // The white fallback is also unchanged when the cache has no color.
        let mut white = light_color_editor();
        open_picker(&mut white);
        assert_eq!(
            white.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert!(!white.is_color_picker_open());

        // An unchanged hex value closes without writing too.
        let mut hex = light_color_editor();
        hex.light_color = Some(Rgb::new(0, 0, 255));
        open_picker(&mut hex);
        hex.handle_key(press(KeyCode::Tab));
        for character in ['0', '0', '0', '0', 'f', 'f'] {
            hex.handle_key(press(KeyCode::Char(character)));
        }
        assert_eq!(
            hex.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(!hex.is_color_picker_open());
    }

    #[test]
    fn escape_closes_the_picker_without_closing_the_device_modal() {
        let mut editor = light_color_editor();
        open_picker(&mut editor);
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Char('1')));
        editor.handle_key(press(KeyCode::Enter));
        assert!(editor.color_picker().unwrap().error().is_some());

        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_color_picker_open());
        assert_eq!(editor.message, None);
        assert_eq!(editor.handle_key(press(KeyCode::Esc)), DeviceOutcome::Close);
    }

    #[test]
    fn picker_ignores_unsupported_shortcut_modifiers() {
        let mut editor = light_color_editor();
        open_picker(&mut editor);
        let modifiers = [
            KeyModifiers::CONTROL,
            KeyModifiers::ALT,
            KeyModifiers::SUPER,
            KeyModifiers::HYPER,
            KeyModifiers::META,
        ];
        for modifier in modifiers {
            editor.handle_key(KeyEvent::new(KeyCode::Left, modifier));
            assert_eq!(editor.color_picker().unwrap().col(), 7, "{modifier:?}");
            editor.handle_key(KeyEvent::new(KeyCode::Tab, modifier));
            assert!(
                !editor.color_picker().unwrap().is_hex_mode(),
                "{modifier:?}"
            );
            editor.handle_key(KeyEvent::new(KeyCode::Enter, modifier));
            assert!(editor.is_color_picker_open(), "{modifier:?}");
            assert_eq!(
                editor.handle_key(KeyEvent::new(KeyCode::Esc, modifier)),
                DeviceOutcome::Continue,
                "{modifier:?}"
            );
            assert!(editor.is_color_picker_open(), "{modifier:?}");
        }

        editor.handle_key(press(KeyCode::Tab));
        for modifier in modifiers {
            editor.handle_key(KeyEvent::new(KeyCode::Char('a'), modifier));
            assert_eq!(editor.color_picker().unwrap().hex_buffer(), "ffffff");
            editor.handle_key(KeyEvent::new(KeyCode::Backspace, modifier));
            assert_eq!(editor.color_picker().unwrap().hex_buffer(), "ffffff");
            editor.handle_key(KeyEvent::new(KeyCode::Tab, modifier));
            assert!(editor.color_picker().unwrap().is_hex_mode());
            editor.handle_key(KeyEvent::new(KeyCode::Enter, modifier));
            assert!(editor.is_color_picker_open());
        }
    }

    #[test]
    fn picker_mouse_hover_updates_selection_without_writing() {
        let mut editor = light_color_editor();
        open_picker(&mut editor);
        let area = Rect::new(0, 0, 40, 12);
        let layout = ColorPickerLayout::new(area);
        let column = layout.grid_x + 1 + 4;
        let row = layout.grid_y + 2;
        let mouse = MouseEvent {
            kind: MouseEventKind::Moved,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(
            editor.handle_picker_mouse(mouse, area),
            DeviceOutcome::Continue
        );
        assert!(editor.is_color_picker_open());
        assert_eq!(
            editor.color_picker().unwrap().highlighted_color(),
            Rgb::new(255, 128, 0)
        );
    }

    #[test]
    fn picker_hex_mode_ignores_mouse_hover_and_left_click() {
        let mut editor = light_color_editor();
        open_picker(&mut editor);
        editor.handle_key(press(KeyCode::Tab));
        for character in ['1', '2', '3'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        let area = Rect::new(0, 0, 40, 12);
        let layout = ColorPickerLayout::new(area);
        let column = layout.grid_x + 1;
        let row = layout.grid_y + 2;
        for kind in [
            MouseEventKind::Moved,
            MouseEventKind::Down(MouseButton::Left),
        ] {
            let mouse = MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            };
            assert_eq!(
                editor.handle_picker_mouse(mouse, area),
                DeviceOutcome::Continue,
                "{kind:?}"
            );
            assert!(editor.is_color_picker_open());
            let picker = editor.color_picker().unwrap();
            assert!(picker.is_hex_mode());
            assert_eq!(picker.hex_buffer(), "123");
            assert_eq!(picker.hex_preview(), None);
            assert_eq!((picker.row(), picker.col()), (0, 7));
        }
    }

    #[test]
    fn picker_mouse_left_click_applies_and_ignores_outside_and_other_buttons() {
        let mut editor = light_color_editor();
        open_picker(&mut editor);
        let area = Rect::new(0, 0, 40, 12);
        let layout = ColorPickerLayout::new(area);
        let column = layout.grid_x + 1;
        let row = layout.grid_y + 2;
        let click = |kind, column, row| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };

        for kind in [
            MouseEventKind::Moved,
            MouseEventKind::Down(MouseButton::Right),
            MouseEventKind::Down(MouseButton::Middle),
            MouseEventKind::Up(MouseButton::Left),
            MouseEventKind::ScrollUp,
            MouseEventKind::ScrollDown,
        ] {
            assert_eq!(
                editor.handle_picker_mouse(click(kind, column, row), area),
                DeviceOutcome::Continue,
                "{kind:?}"
            );
            assert!(editor.is_color_picker_open());
            assert_eq!(
                editor.color_picker().unwrap().highlighted_color(),
                Rgb::new(255, 0, 0)
            );
        }

        assert_eq!(
            editor.handle_picker_mouse(click(MouseEventKind::Down(MouseButton::Left), 0, 0), area),
            DeviceOutcome::Continue
        );
        assert!(editor.is_color_picker_open());

        assert_eq!(
            editor.handle_picker_mouse(
                click(MouseEventKind::Down(MouseButton::Left), column, row),
                area
            ),
            DeviceOutcome::SetLightColor(Rgb::new(255, 0, 0))
        );
        assert!(!editor.is_color_picker_open());

        let mut handled = light_color_editor();
        handled.light_color = Some(Rgb::new(255, 0, 0));
        open_picker(&mut handled);
        assert_eq!(
            handled.handle_picker_mouse(
                click(MouseEventKind::Down(MouseButton::Left), column, row),
                area
            ),
            DeviceOutcome::Continue
        );
        assert!(!handled.is_color_picker_open());
    }

    #[test]
    fn applying_the_light_color_outcome_turns_lights_on_in_the_modal() {
        let mut editor = light_color_editor();
        assert!(!editor.lights_on);
        open_picker(&mut editor);
        editor.handle_key(press(KeyCode::Tab));
        for character in ['f', 'f', '0', '0', 'a', 'a'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }

        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(
            outcome,
            DeviceOutcome::SetLightColor(Rgb::new(0xff, 0x00, 0xaa))
        );
        apply_outcome(&mut editor, outcome);

        assert_eq!(editor.light_color, Some(Rgb::new(0xff, 0x00, 0xaa)));
        assert!(editor.lights_on);
    }

    #[test]
    fn notification_sound_and_voice_prompts_toggle_with_enter_and_space() {
        let mut editor = DeviceEditor::new(
            "Device",
            vec![
                "notification sound".to_string(),
                "voice prompts".to_string(),
            ],
            None,
            None,
            false,
        );
        assert!(!editor.notification_sound);
        assert!(!editor.voice_prompts);

        select_row(&mut editor, DeviceRow::NotificationSound);
        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetNotificationSound(true));
        apply_outcome(&mut editor, outcome);
        assert!(editor.notification_sound);
        let outcome = editor.handle_key(press(KeyCode::Char(' ')));
        assert_eq!(outcome, DeviceOutcome::SetNotificationSound(false));
        apply_outcome(&mut editor, outcome);
        assert!(!editor.notification_sound);

        select_row(&mut editor, DeviceRow::VoicePrompts);
        let outcome = editor.handle_key(press(KeyCode::Char(' ')));
        assert_eq!(outcome, DeviceOutcome::SetVoicePrompts(true));
        apply_outcome(&mut editor, outcome);
        assert!(editor.voice_prompts);
        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetVoicePrompts(false));
        apply_outcome(&mut editor, outcome);
        assert!(!editor.voice_prompts);
    }

    #[test]
    fn from_state_copies_light_color_and_sound_settings() {
        let mut state = UiState::new(10, crate::cli::Mode::Normal);
        state.capabilities = vec![
            "light color".to_string(),
            "notification sound".to_string(),
            "voice prompts".to_string(),
        ];
        state.device_state = crate::app::DeviceState {
            light_color: Some(Rgb::new(0x12, 0x34, 0x56)),
            notification_sound: Some(true),
            voice_prompts: Some(false),
            ..crate::app::DeviceState::default()
        };

        let editor = DeviceEditor::from_state(&state);

        assert_eq!(editor.light_color, Some(Rgb::new(0x12, 0x34, 0x56)));
        assert!(editor.notification_sound);
        assert!(!editor.voice_prompts);

        state.device_state = crate::app::DeviceState::default();
        let defaults = DeviceEditor::from_state(&state);
        assert_eq!(defaults.light_color, None);
        assert!(!defaults.notification_sound);
        assert!(!defaults.voice_prompts);
    }
    #[test]
    fn power_and_bluetooth_rows_depend_on_exact_capabilities() {
        for (capability, expected) in [
            ("inactive time", DeviceRow::InactiveTime),
            ("bluetooth when powered on", DeviceRow::BtWhenPoweredOn),
            ("bluetooth call volume", DeviceRow::BtCallVolume),
            ("anc startup mode", DeviceRow::AncStartupMode),
            ("anc button modes", DeviceRow::AncButtonModes),
        ] {
            let editor =
                DeviceEditor::new("Device", vec![capability.to_string()], None, None, false);

            assert_eq!(editor.rows(), vec![expected], "{capability}");
        }

        for unsupported in [
            "inactive",
            "bluetooth",
            "bluetooth when power",
            "anc startup",
            "anc buttons",
        ] {
            let editor =
                DeviceEditor::new("Device", vec![unsupported.to_string()], None, None, false);

            assert!(editor.rows().is_empty(), "{unsupported}");
        }
    }

    #[test]
    fn inactive_time_edit_commits_skips_unchanged_and_rejects_out_of_range() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::InactiveTime);
        assert_eq!(editor.inactive_time_label(), "Never");

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(editor.is_editing_row(DeviceRow::InactiveTime));
        assert_eq!(editor.edit_buffer(), "0");

        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert_eq!(editor.edit_buffer(), "0");

        editor.handle_key(press(KeyCode::Char('1')));
        editor.handle_key(press(KeyCode::Char('5')));
        assert_eq!(editor.edit_buffer(), "15");
        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetInactiveTime(15));
        apply_outcome(&mut editor, outcome);
        assert!(!editor.is_editing_numeric());
        assert_eq!(editor.inactive_time, 15);
        assert_eq!(editor.inactive_time_label(), "15 min");

        editor.handle_key(press(KeyCode::Enter));
        assert_eq!(editor.edit_buffer(), "15");
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_numeric());

        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('9')));
        editor.handle_key(press(KeyCode::Char('1')));
        assert_eq!(editor.edit_buffer(), "9");
        assert_eq!(
            editor.message.as_deref(),
            Some("Inactive time must be between 0 and 90")
        );
        editor.handle_key(press(KeyCode::Backspace));
        editor.handle_key(press(KeyCode::Backspace));
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(editor.is_editing_row(DeviceRow::InactiveTime));
        assert_eq!(
            editor.message.as_deref(),
            Some("Inactive time must be between 0 and 90")
        );

        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_numeric());
        assert_eq!(editor.message, None);
        assert_eq!(editor.inactive_time, 15);

        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('9')));
        editor.handle_key(press(KeyCode::Char('0')));
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::SetInactiveTime(90)
        );
    }

    #[test]
    fn inactive_time_space_does_not_start_editing() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::InactiveTime);

        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_numeric());
    }

    #[test]
    fn bt_call_volume_edit_commits_skips_unchanged_and_rejects_out_of_range() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::BtCallVolume);
        assert_eq!(editor.bt_call_volume_label(), "50/100");

        editor.handle_key(press(KeyCode::Enter));
        assert!(editor.is_editing_row(DeviceRow::BtCallVolume));
        assert_eq!(editor.edit_buffer(), "50");

        editor.handle_key(press(KeyCode::Char('7')));
        editor.handle_key(press(KeyCode::Char('5')));
        assert_eq!(editor.edit_buffer(), "75");
        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetBtCallVolume(75));
        apply_outcome(&mut editor, outcome);
        assert_eq!(editor.bt_call_volume, 75);
        assert_eq!(editor.bt_call_volume_label(), "75/100");

        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('7')));
        editor.handle_key(press(KeyCode::Char('5')));
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_numeric());

        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('1')));
        editor.handle_key(press(KeyCode::Char('0')));
        editor.handle_key(press(KeyCode::Char('1')));
        assert_eq!(editor.edit_buffer(), "10");
        assert_eq!(
            editor.message.as_deref(),
            Some("BT call volume must be between 0 and 100")
        );
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_numeric());
        assert_eq!(editor.message, None);
        assert_eq!(editor.bt_call_volume, 75);

        editor.handle_key(press(KeyCode::Enter));
        for digit in ['1', '0', '0'] {
            editor.handle_key(press(KeyCode::Char(digit)));
        }
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::SetBtCallVolume(100)
        );
    }

    #[test]
    fn bt_call_volume_space_does_not_start_editing() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::BtCallVolume);

        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_numeric());
    }

    #[test]
    fn bt_when_powered_on_toggles_with_enter_and_space() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::BtWhenPoweredOn);
        assert!(!editor.bt_when_powered_on);

        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetBtWhenPoweredOn(true));
        apply_outcome(&mut editor, outcome);
        assert!(editor.bt_when_powered_on);

        let outcome = editor.handle_key(press(KeyCode::Char(' ')));
        assert_eq!(outcome, DeviceOutcome::SetBtWhenPoweredOn(false));
        apply_outcome(&mut editor, outcome);
        assert!(!editor.bt_when_powered_on);
    }

    #[test]
    fn anc_startup_mode_cycles_with_enter_and_space() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::AncStartupMode);
        assert_eq!(editor.anc_startup_mode, AncStartupMode::Off);

        for expected in [
            AncStartupMode::NoiseCancelling,
            AncStartupMode::Ambient,
            AncStartupMode::ModeAtPowerOff,
            AncStartupMode::Off,
        ] {
            let outcome = editor.handle_key(press(KeyCode::Enter));
            assert_eq!(outcome, DeviceOutcome::SetAncStartupMode(expected));
            apply_outcome(&mut editor, outcome);
            assert_eq!(editor.anc_startup_mode, expected);
        }

        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::SetAncStartupMode(AncStartupMode::NoiseCancelling)
        );
    }

    #[test]
    fn anc_button_modes_subview_navigates_toggles_saves_and_cancels() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::AncButtonModes);
        assert_eq!(editor.anc_button_modes_label(), "Not configured");

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert_eq!(editor.selected_row(), Some(DeviceRow::AncButtonModes));
        let subview = editor.button_modes_editor().expect("subview open");
        assert_eq!(subview.selected(), 0);
        assert_eq!(subview.modes(), AncButtonModes::default());

        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert!(editor.button_modes_editor().unwrap().is_checked(0));
        assert!(!editor.anc_button_modes.off);

        editor.handle_key(press(KeyCode::Down));
        assert_eq!(editor.button_modes_editor().unwrap().selected(), 1);
        editor.handle_key(press(KeyCode::Enter));
        assert!(editor.button_modes_editor().unwrap().is_checked(1));

        editor.handle_key(press(KeyCode::Tab));
        assert_eq!(editor.button_modes_editor().unwrap().selected(), 2);
        editor.handle_key(press(KeyCode::BackTab));
        assert_eq!(editor.button_modes_editor().unwrap().selected(), 1);
        editor.handle_key(press(KeyCode::Up));
        assert_eq!(editor.button_modes_editor().unwrap().selected(), 0);
        editor.handle_key(press(KeyCode::Up));
        assert_eq!(editor.button_modes_editor().unwrap().selected(), 2);
        editor.handle_key(press(KeyCode::Home));
        assert_eq!(editor.button_modes_editor().unwrap().selected(), 0);
        editor.handle_key(press(KeyCode::End));
        assert_eq!(editor.button_modes_editor().unwrap().selected(), 2);

        let outcome = editor.handle_key(press(KeyCode::F(2)));
        let expected = AncButtonModes {
            off: true,
            anc: true,
            ambient: false,
        };
        assert_eq!(outcome, DeviceOutcome::SetAncButtonModes(expected));
        assert_eq!(editor.view(), &DeviceView::List);
        assert_eq!(editor.selected_row(), Some(DeviceRow::AncButtonModes));
        apply_outcome(&mut editor, outcome);
        assert_eq!(editor.anc_button_modes, expected);
        assert_eq!(editor.anc_button_modes_label(), "Off, Noise cancelling");

        editor.handle_key(press(KeyCode::Char(' ')));
        assert!(editor.button_modes_editor().is_some());
        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Char(' ')));
        assert_ne!(editor.button_modes_editor().unwrap().modes(), expected);

        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert_eq!(editor.view(), &DeviceView::List);
        assert_eq!(editor.selected_row(), Some(DeviceRow::AncButtonModes));
        assert_eq!(editor.anc_button_modes, expected);
        assert_eq!(editor.message, None);
    }

    #[test]
    fn anc_button_modes_empty_selection_is_blocked_on_save() {
        let mut editor = all_controls_editor();
        select_row(&mut editor, DeviceRow::AncButtonModes);
        editor.handle_key(press(KeyCode::Enter));

        assert_eq!(
            editor.handle_key(press(KeyCode::F(2))),
            DeviceOutcome::Continue
        );
        assert!(editor.button_modes_editor().is_some());
        assert_eq!(editor.message.as_deref(), Some("Select at least one mode"));

        editor.handle_key(press(KeyCode::Char(' ')));
        assert_eq!(editor.message, None);
        editor.handle_key(press(KeyCode::Char(' ')));
        assert!(!editor.button_modes_editor().unwrap().is_checked(0));
        assert_eq!(
            editor.handle_key(press(KeyCode::F(2))),
            DeviceOutcome::Continue
        );
        assert!(editor.button_modes_editor().is_some());
        assert_eq!(editor.message.as_deref(), Some("Select at least one mode"));

        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Char(' ')));
        let outcome = editor.handle_key(press(KeyCode::F(2)));
        assert_eq!(
            outcome,
            DeviceOutcome::SetAncButtonModes(AncButtonModes {
                off: false,
                anc: false,
                ambient: true,
            })
        );
        assert_eq!(editor.view(), &DeviceView::List);
        assert_eq!(editor.selected_row(), Some(DeviceRow::AncButtonModes));
    }

    #[test]
    fn from_state_copies_power_bluetooth_values_and_defaults() {
        let mut state = UiState::new(10, crate::cli::Mode::Normal);
        state.device_state = crate::app::DeviceState {
            inactive_time: Some(25),
            bt_when_powered_on: Some(true),
            bt_call_volume: Some(66),
            anc_startup_mode: Some(AncStartupMode::Ambient),
            anc_button_modes: Some(AncButtonModes {
                off: true,
                anc: false,
                ambient: true,
            }),
            ..crate::app::DeviceState::default()
        };

        let editor = DeviceEditor::from_state(&state);
        assert_eq!(editor.inactive_time, 25);
        assert_eq!(editor.inactive_time_label(), "25 min");
        assert!(editor.bt_when_powered_on);
        assert_eq!(editor.bt_call_volume, 66);
        assert_eq!(editor.bt_call_volume_label(), "66/100");
        assert_eq!(editor.anc_startup_mode, AncStartupMode::Ambient);
        assert_eq!(editor.anc_button_modes_label(), "Off, Ambient");

        let defaults = DeviceEditor::from_state(&UiState::new(10, crate::cli::Mode::Normal));
        assert_eq!(defaults.inactive_time, 0);
        assert_eq!(defaults.inactive_time_label(), "Never");
        assert!(!defaults.bt_when_powered_on);
        assert_eq!(defaults.bt_call_volume, DEFAULT_BT_CALL_VOLUME);
        assert_eq!(defaults.bt_call_volume_label(), "50/100");
        assert_eq!(defaults.anc_startup_mode, AncStartupMode::Off);
        assert_eq!(defaults.anc_button_modes, AncButtonModes::default());
        assert_eq!(defaults.anc_button_modes_label(), "Not configured");
    }

    // --- equalizer rows and labels -----------------------------------------

    fn equalizer_info(bands: u8, step: f64) -> EqualizerInfo {
        EqualizerInfo::new(bands, 0.0, step, -12.0, 12.0).unwrap()
    }

    fn band(freq: u16, gain: f64, q: f64, kind: ParametricKind) -> ParametricBand {
        ParametricBand {
            freq,
            gain,
            q,
            kind,
        }
    }

    fn eq_editor(capabilities: &[&str]) -> DeviceEditor {
        let mut editor = DeviceEditor::new(
            "EQ Device",
            capabilities.iter().map(|cap| cap.to_string()).collect(),
            None,
            None,
            false,
        );
        editor.equalizer_presets = vec!["flat".to_string(), "bass boost".to_string()];
        editor.equalizer_presets_count = Some(2);
        editor.equalizer_info = Some(equalizer_info(3, 0.5));
        editor.equalizer_preset_curves = vec![vec![0.0, 0.0, 0.0], vec![6.0, 4.0, 2.0]];
        editor
    }

    fn full_eq_capabilities() -> [&'static str; 9] {
        [
            "lights",
            "headset volume",
            "volume limiter",
            "anc",
            "equalizer preset",
            "equalizer",
            "parametric equalizer",
            "microphone mute status",
            "microphone attachment status",
        ]
    }

    #[test]
    fn new_rows_depend_on_capabilities_and_follow_fixed_order() {
        for (capability, expected) in [
            ("volume limiter", DeviceRow::VolumeLimiter),
            ("equalizer", DeviceRow::Equalizer),
            ("parametric equalizer", DeviceRow::Equalizer),
        ] {
            let editor =
                DeviceEditor::new("Device", vec![capability.to_string()], None, None, false);
            assert_eq!(editor.rows(), vec![expected], "{capability}");
        }

        let editor = eq_editor(&full_eq_capabilities());
        assert_eq!(
            editor.rows(),
            vec![
                DeviceRow::Lights,
                DeviceRow::Volume,
                DeviceRow::VolumeLimiter,
                DeviceRow::Anc,
                DeviceRow::Equalizer,
                DeviceRow::Mic,
                DeviceRow::MicAttached,
            ]
        );
    }

    #[test]
    fn volume_limiter_toggles_and_defaults_to_off() {
        let mut editor = eq_editor(&["volume limiter"]);

        assert!(!editor.volume_limiter);
        assert_eq!(editor.selected_row(), Some(DeviceRow::VolumeLimiter));
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::SetVolumeLimiter(true)
        );
        editor.volume_limiter = true;
        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::SetVolumeLimiter(false)
        );
    }

    #[test]
    fn equalizer_row_labels_follow_the_active_mode() {
        let mut editor = eq_editor(&["equalizer preset", "equalizer", "parametric equalizer"]);
        assert_eq!(editor.equalizer_label(), "preset · flat (1/2)");
        assert_eq!(
            editor.equalizer_mode_detail(EqualizerMode::Preset),
            "flat (1/2)"
        );
        assert_eq!(
            editor.equalizer_mode_detail(EqualizerMode::Parametric),
            "not configured"
        );

        editor.equalizer_curve = Some(vec![0.0; 3]);
        editor.equalizer_mode = Some(EqualizerMode::Custom);
        assert_eq!(editor.equalizer_label(), "custom (3 bands)");
        assert_eq!(
            editor.equalizer_mode_detail(EqualizerMode::Custom),
            "3 bands"
        );

        editor.equalizer_mode = Some(EqualizerMode::Parametric);
        assert_eq!(editor.equalizer_label(), "parametric (not configured)");

        editor.equalizer_preset = 1;
        editor.equalizer_mode = None;
        assert_eq!(editor.equalizer_label(), "preset · bass boost (2/2)");
        editor.equalizer_presets.clear();
        editor.equalizer_presets_count = None;
        editor.equalizer_preset = 0;
        assert_eq!(editor.equalizer_label(), "preset · Preset 1 (1/1)");
        assert_eq!(
            editor.equalizer_mode_detail(EqualizerMode::Preset),
            "Preset 1 (1/1)"
        );

        editor.parametric_equalizer = Some(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]);
        assert_eq!(editor.equalizer_label(), "preset · Preset 1 (1/1)");
        editor.equalizer_mode = Some(EqualizerMode::Parametric);
        assert_eq!(editor.equalizer_label(), "parametric (1 bands)");
        assert_eq!(
            editor.equalizer_mode_detail(EqualizerMode::Parametric),
            "1 bands"
        );
    }

    #[test]
    fn active_equalizer_mode_is_limited_to_supported_capabilities() {
        let mut custom = eq_editor(&["equalizer"]);
        custom.equalizer_mode = None;
        assert_eq!(custom.active_equalizer_mode(), EqualizerMode::Custom);
        assert_eq!(custom.equalizer_label(), "custom (3 bands)");
        for cached in [
            EqualizerMode::Preset,
            EqualizerMode::Parametric,
            EqualizerMode::Custom,
        ] {
            custom.equalizer_mode = Some(cached);
            assert_eq!(
                custom.active_equalizer_mode(),
                EqualizerMode::Custom,
                "{cached:?}"
            );
            assert_eq!(custom.equalizer_label(), "custom (3 bands)", "{cached:?}");
        }
        custom.handle_key(press(KeyCode::Enter));
        assert_eq!(hub(&custom).modes(), &[EqualizerMode::Custom]);
        assert_eq!(hub(&custom).selected_mode(), Some(EqualizerMode::Custom));

        let bands = vec![
            band(100, 0.0, 1.0, ParametricKind::Peaking),
            band(1000, 0.0, 1.0, ParametricKind::Peaking),
            band(8000, 0.0, 1.0, ParametricKind::Peaking),
        ];
        let mut parametric = eq_editor(&["parametric equalizer"]);
        parametric.parametric_equalizer = Some(bands);
        parametric.equalizer_mode = None;
        assert_eq!(
            parametric.active_equalizer_mode(),
            EqualizerMode::Parametric
        );
        assert_eq!(parametric.equalizer_label(), "parametric (3 bands)");
        for cached in [
            EqualizerMode::Preset,
            EqualizerMode::Custom,
            EqualizerMode::Parametric,
        ] {
            parametric.equalizer_mode = Some(cached);
            assert_eq!(
                parametric.active_equalizer_mode(),
                EqualizerMode::Parametric,
                "{cached:?}"
            );
            assert_eq!(
                parametric.equalizer_label(),
                "parametric (3 bands)",
                "{cached:?}"
            );
        }
        parametric.handle_key(press(KeyCode::Enter));
        assert_eq!(hub(&parametric).modes(), &[EqualizerMode::Parametric]);
        assert_eq!(
            hub(&parametric).selected_mode(),
            Some(EqualizerMode::Parametric)
        );

        let mut preset = eq_editor(&["equalizer preset", "equalizer"]);
        preset.equalizer_presets = vec!["flat".to_string()];
        preset.equalizer_presets_count = Some(1);
        preset.equalizer_mode = Some(EqualizerMode::Parametric);
        assert_eq!(preset.active_equalizer_mode(), EqualizerMode::Preset);
        assert_eq!(preset.equalizer_label(), "preset · flat (1/1)");

        let mut no_modes = DeviceEditor::new("Device", Vec::new(), None, None, false);
        no_modes.equalizer_mode = Some(EqualizerMode::Custom);
        assert_eq!(no_modes.active_equalizer_mode(), EqualizerMode::Preset);
        assert_eq!(no_modes.equalizer_label(), "preset · Preset 1 (1/1)");
    }

    #[test]
    fn custom_editor_starts_from_preset_curve_and_normalizes_band_count() {
        let mut editor = eq_editor(&["equalizer"]);
        editor.equalizer_preset = 1;
        editor.selected = 0;
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));

        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![6.0, 4.0, 2.0]);
        assert_eq!(custom.info.bands, 3);

        // A longer cached curve is truncated to the device band count.
        editor.equalizer_curve = Some(vec![1.0, 2.0, 3.0, 4.0, 5.0]);
        editor.equalizer_mode = Some(EqualizerMode::Custom);
        editor.view = DeviceView::List;
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![1.0, 2.0, 3.0]);

        // A shorter cached curve is padded with the baseline.
        editor.equalizer_curve = Some(vec![1.0]);
        editor.view = DeviceView::List;
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![1.0, 0.0, 0.0]);
    }

    #[test]
    fn custom_editor_handles_missing_info_with_fallback() {
        let mut editor =
            DeviceEditor::new("Device", vec!["equalizer".to_string()], None, None, false);
        editor.equalizer_curve = Some(vec![0.0, 1.0, 2.0, 3.0]);
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));

        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.info, EqualizerInfo::fallback(4));
        assert_eq!(custom.bands, vec![0.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn custom_editor_navigation_wraps_and_adjusts_with_step_clamping() {
        let mut editor = eq_editor(&["equalizer"]);
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::EqualizerCurve(_) = editor.view() else {
            panic!("expected custom editor");
        };

        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.selected(), 0);

        editor.handle_key(press(KeyCode::Left));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.selected(), 2);
        editor.handle_key(press(KeyCode::Right));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.selected(), 0);

        editor.handle_key(press(KeyCode::Up));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.bands[0], 0.5);
        editor.handle_key(press(KeyCode::Down));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.bands[0], 0.0);

        for _ in 0..40 {
            editor.handle_key(press(KeyCode::Up));
        }
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.bands[0], 12.0);
        for _ in 0..60 {
            editor.handle_key(press(KeyCode::Down));
        }
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.bands[0], -12.0);
    }

    #[test]
    fn custom_editor_resets_selected_and_all_bands() {
        let mut editor = eq_editor(&["equalizer"]);
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));
        for _ in 0..4 {
            editor.handle_key(press(KeyCode::Up));
        }
        editor.handle_key(press(KeyCode::Right));
        for _ in 0..6 {
            editor.handle_key(press(KeyCode::Up));
        }

        editor.handle_key(press(KeyCode::Char('r')));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.bands, vec![2.0, 0.0, 0.0]);

        editor.handle_key(press(KeyCode::Char('R')));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.bands, vec![0.0, 0.0, 0.0]);
    }

    #[test]
    fn custom_editor_applies_and_cancels() {
        let mut editor = eq_editor(&["equalizer"]);
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Up));
        editor.handle_key(press(KeyCode::Up));

        let outcome = editor.handle_key(press(KeyCode::F(2)));
        assert_eq!(
            outcome,
            DeviceOutcome::SetEqualizerCurve(vec![1.0, 0.0, 0.0])
        );
        // F2 keeps the subview and edited draft open until the write succeeds.
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor to stay open after F2");
        };
        assert_eq!(custom.bands, vec![1.0, 0.0, 0.0]);

        // A write error stays visible with the draft intact and retry emits the
        // same normalized curve.
        editor.message = Some("headsetcontrol failed".to_string());
        assert!(matches!(editor.view(), DeviceView::EqualizerCurve(_)));
        let retry = editor.handle_key(press(KeyCode::F(2)));
        assert_eq!(retry, DeviceOutcome::SetEqualizerCurve(vec![1.0, 0.0, 0.0]));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor to stay open on retry");
        };
        assert_eq!(custom.bands, vec![1.0, 0.0, 0.0]);
        assert_eq!(editor.message, None);

        // The event loop closes the subview only after the write succeeds.
        editor.finish_write();
        assert_eq!(editor.view(), &DeviceView::List);
        assert_eq!(editor.selected_row(), Some(DeviceRow::Equalizer));
        apply_outcome(&mut editor, retry);
        assert_eq!(editor.equalizer_mode, Some(EqualizerMode::Custom));
        assert_eq!(editor.equalizer_curve, Some(vec![1.0, 0.0, 0.0]));

        // Reopening starts from the updated cached curve.
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![1.0, 0.0, 0.0]);

        // Esc warns once and discards on the second press.
        editor.handle_key(press(KeyCode::Up));
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerCurve(_)));
        assert_eq!(editor.message.as_deref(), Some(UNSAVED_CHANGES_WARNING));
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert_eq!(editor.view(), &DeviceView::List);
        assert_eq!(editor.equalizer_curve, Some(vec![1.0, 0.0, 0.0]));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Equalizer));
        assert_eq!(editor.message, None);
        assert_eq!(editor.handle_key(press(KeyCode::Esc)), DeviceOutcome::Close);
    }

    #[test]
    fn custom_editor_rejects_invalid_curve_without_writing() {
        let mut editor = eq_editor(&["equalizer"]);
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));
        if let DeviceView::EqualizerCurve(custom) = &mut editor.view {
            custom.bands[1] = f64::NAN;
        }

        assert_eq!(
            editor.handle_key(press(KeyCode::F(2))),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerCurve(_)));
        assert!(editor.message.as_deref().unwrap().contains("finite"));
    }

    // --- parametric editor -------------------------------------------------

    fn open_parametric(editor: &mut DeviceEditor) {
        let row_index = editor
            .rows()
            .iter()
            .position(|row| *row == DeviceRow::Equalizer)
            .expect("equalizer row");
        editor.selected = row_index;
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));
    }

    #[test]
    fn parametric_editor_starts_with_default_or_cached_draft() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(
            param.bands,
            vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]
        );
        assert_eq!(param.selected_band(), 0);
        assert_eq!(param.selected_field(), ParametricField::Freq);

        let cached = vec![band(100, 2.0, 0.5, ParametricKind::LowShelf)];
        editor.parametric_equalizer = Some(cached.clone());
        editor.view = DeviceView::List;
        open_parametric(&mut editor);
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands, cached);
        assert_eq!(
            editor.equalizer_mode_detail(EqualizerMode::Parametric),
            "1 bands"
        );
    }

    #[test]
    fn parametric_editor_navigates_bands_and_fields_with_wrap() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        editor.parametric_equalizer = Some(vec![
            band(1000, 0.0, 1.0, ParametricKind::Peaking),
            band(2000, 1.0, 2.0, ParametricKind::HighPass),
        ]);
        open_parametric(&mut editor);

        editor.handle_key(press(KeyCode::Right));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.selected_band(), 1);
        editor.handle_key(press(KeyCode::Right));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.selected_band(), 0);
        editor.handle_key(press(KeyCode::Left));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.selected_band(), 1);
        editor.handle_key(press(KeyCode::Home));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.selected_band(), 0);
        editor.handle_key(press(KeyCode::End));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.selected_band(), 1);

        for expected in [
            ParametricField::Gain,
            ParametricField::Q,
            ParametricField::Kind,
            ParametricField::Freq,
        ] {
            editor.handle_key(press(KeyCode::Tab));
            let DeviceView::Parametric(param) = editor.view() else {
                unreachable!();
            };
            assert_eq!(param.selected_field(), expected);
        }
        editor.handle_key(press(KeyCode::BackTab));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.selected_field(), ParametricField::Kind);
    }

    #[test]
    fn parametric_editor_adjusts_numeric_fields_with_steps_and_bounds() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);

        // Frequency uses a twelfth-octave step and clamps at 20..=20000.
        editor.handle_key(press(KeyCode::Up));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].freq, 1059);
        editor.handle_key(press(KeyCode::Down));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].freq, 1000);
        for _ in 0..40 {
            editor.handle_key(press(KeyCode::PageDown));
        }
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].freq, PARAMETRIC_FREQ_MIN);
        for _ in 0..40 {
            editor.handle_key(press(KeyCode::PageUp));
        }
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].freq, PARAMETRIC_FREQ_MAX);

        // Gain uses the device step (0.5), coarse steps by 5 steps, and is
        // clamped to min..=max.
        if let DeviceView::Parametric(param) = &mut editor.view {
            param.selected_field = 1;
            param.bands[0].gain = 11.5;
        }
        editor.handle_key(press(KeyCode::Up));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].gain, 12.0);
        editor.handle_key(press(KeyCode::Down));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].gain, 11.5);
        editor.handle_key(press(KeyCode::PageDown));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].gain, 9.0);
        for _ in 0..100 {
            editor.handle_key(press(KeyCode::PageDown));
        }
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].gain, -12.0);

        // Q steps multiplicatively and stays within 0.1..=20.
        if let DeviceView::Parametric(param) = &mut editor.view {
            param.selected_field = 2;
            param.bands[0].q = 1.0;
        }
        editor.handle_key(press(KeyCode::Up));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].q, 1.1);
        editor.handle_key(press(KeyCode::PageUp));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].q, 2.2);
        for _ in 0..40 {
            editor.handle_key(press(KeyCode::PageUp));
        }
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].q, PARAMETRIC_Q_MAX);
        for _ in 0..40 {
            editor.handle_key(press(KeyCode::PageDown));
        }
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].q, PARAMETRIC_Q_MIN);
    }

    #[test]
    fn parametric_editor_cycles_kind_with_enter_and_space() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);
        if let DeviceView::Parametric(param) = &mut editor.view {
            param.selected_field = 3;
        }
        let mut kind = ParametricKind::Peaking;
        for cycle in 0..6 {
            editor.handle_key(press(if cycle % 2 == 0 {
                KeyCode::Enter
            } else {
                KeyCode::Char(' ')
            }));
            kind = kind.next();
            let DeviceView::Parametric(param) = editor.view() else {
                unreachable!();
            };
            assert_eq!(param.bands[0].kind, kind);
        }
        assert_eq!(kind, ParametricKind::Peaking);
    }

    #[test]
    fn parametric_editor_precise_numeric_input_supports_decimals_and_negatives() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);
        if let DeviceView::Parametric(param) = &mut editor.view {
            param.selected_field = 0;
        }

        // Frequency typed with decimals is rounded and clamped.
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert!(param.is_editing());
        assert_eq!(param.edit_buffer(), Some("1000"));
        for character in ['4', '3', '2'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].freq, 432);
        assert!(!param.is_editing());

        // Gain accepts a negative decimal, then snaps to the device step.
        if let DeviceView::Parametric(param) = &mut editor.view {
            param.selected_field = 1;
        }
        editor.handle_key(press(KeyCode::Enter));
        for character in ['-', '3', '.', '2', '5'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].gain, -3.5);

        // Q typed above bounds is clamped.
        if let DeviceView::Parametric(param) = &mut editor.view {
            param.selected_field = 2;
        }
        editor.handle_key(press(KeyCode::Enter));
        for character in ['5', '0'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].q, PARAMETRIC_Q_MAX);

        // Invalid input shows a message and stays in input mode.
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('-')));
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert!(param.is_editing());
        assert!(editor.message.is_some());

        // Esc cancels only the input and stays in the subview.
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert!(!param.is_editing());
        assert_eq!(param.bands[0].q, PARAMETRIC_Q_MAX);
    }

    #[test]
    fn parametric_editor_adds_and_deletes_bands_but_keeps_the_last() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);

        editor.handle_key(press(KeyCode::Char('a')));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), 2);
        assert_eq!(param.selected_band(), 1);
        assert_eq!(
            param.bands[1],
            band(1000, 0.0, 1.0, ParametricKind::Peaking)
        );

        editor.handle_key(press(KeyCode::Char('A')));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), 3);

        editor.handle_key(press(KeyCode::Char('d')));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), 2);
        assert_eq!(param.selected_band(), 1);

        editor.handle_key(press(KeyCode::Delete));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), 1);
        assert_eq!(param.selected_band(), 0);

        editor.handle_key(press(KeyCode::Delete));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), 1);
        assert!(editor.message.as_deref().unwrap().contains("at least one"));

        for _ in 0..15 {
            editor.handle_key(press(KeyCode::Char('a')));
        }
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), MAX_PARAMETRIC_BANDS);
        editor.handle_key(press(KeyCode::Char('a')));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), MAX_PARAMETRIC_BANDS);
        assert!(editor.message.as_deref().unwrap().contains("16"));
    }

    #[test]
    fn parametric_editor_validates_on_apply_and_cancels_with_escape() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::Tab));

        editor.handle_key(press(KeyCode::Up));
        let outcome = editor.handle_key(press(KeyCode::F(2)));
        assert_eq!(
            outcome,
            DeviceOutcome::SetParametricEqualizer(vec![band(
                1000,
                0.5,
                1.0,
                ParametricKind::Peaking
            )])
        );
        // F2 keeps the subview and draft open until the write succeeds.
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor to stay open after F2");
        };
        assert_eq!(param.bands[0].gain, 0.5);

        // A write error stays visible with the draft intact and retry emits the
        // same bands.
        editor.message = Some("headsetcontrol failed".to_string());
        assert!(matches!(editor.view(), DeviceView::Parametric(_)));
        let retry = editor.handle_key(press(KeyCode::F(2)));
        assert_eq!(
            retry,
            DeviceOutcome::SetParametricEqualizer(vec![band(
                1000,
                0.5,
                1.0,
                ParametricKind::Peaking
            )])
        );
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor to stay open on retry");
        };
        assert_eq!(param.bands[0].gain, 0.5);
        assert_eq!(editor.message, None);

        // The event loop closes the subview only after the write succeeds.
        editor.finish_write();
        assert_eq!(editor.view(), &DeviceView::List);
        assert_eq!(editor.selected_row(), Some(DeviceRow::Equalizer));
        apply_outcome(&mut editor, retry);
        assert_eq!(editor.equalizer_mode, Some(EqualizerMode::Parametric));
        assert_eq!(
            editor.equalizer_mode_detail(EqualizerMode::Parametric),
            "1 bands"
        );

        // Reopening keeps the applied draft.
        open_parametric(&mut editor);
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].gain, 0.5);

        // Validation error stays in the subview with a message.
        if let DeviceView::Parametric(param) = &mut editor.view {
            param.selected_field = 0;
            param.bands[0].freq = 0;
        }
        assert_eq!(
            editor.handle_key(press(KeyCode::F(2))),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::Parametric(_)));
        assert!(editor.message.as_deref().unwrap().contains("frequency"));

        // Esc warns once and discards on the second press.
        if let DeviceView::Parametric(param) = &mut editor.view {
            param.bands[0].freq = 500;
        }
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::Parametric(_)));
        assert_eq!(editor.message.as_deref(), Some(UNSAVED_CHANGES_WARNING));
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert_eq!(editor.view(), &DeviceView::List);
        assert_eq!(editor.message, None);
        open_parametric(&mut editor);
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].gain, 0.5);
    }

    fn open_custom(editor: &mut DeviceEditor) {
        let row_index = editor
            .rows()
            .iter()
            .position(|row| *row == DeviceRow::Equalizer)
            .expect("equalizer row");
        editor.selected = row_index;
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));
    }

    #[test]
    fn equalizer_editors_track_dirty_state_and_ignore_selection_changes() {
        let mut custom = eq_editor(&["equalizer"]);
        open_custom(&mut custom);
        let DeviceView::EqualizerCurve(editor) = custom.view() else {
            panic!("expected custom editor");
        };
        assert!(!editor.is_dirty());

        // Selection and navigation do not mark the draft as modified.
        custom.handle_key(press(KeyCode::Left));
        custom.handle_key(press(KeyCode::Right));
        let DeviceView::EqualizerCurve(editor) = custom.view() else {
            panic!("expected custom editor");
        };
        assert!(!editor.is_dirty());

        custom.handle_key(press(KeyCode::Up));
        let DeviceView::EqualizerCurve(editor) = custom.view() else {
            panic!("expected custom editor");
        };
        assert!(editor.is_dirty());
        custom.handle_key(press(KeyCode::Down));
        let DeviceView::EqualizerCurve(editor) = custom.view() else {
            panic!("expected custom editor");
        };
        assert!(!editor.is_dirty());
        custom.handle_key(press(KeyCode::Char('R')));
        let DeviceView::EqualizerCurve(editor) = custom.view() else {
            panic!("expected custom editor");
        };
        assert!(!editor.is_dirty(), "resetting unchanged bands stays clean");

        let mut param = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut param);
        let DeviceView::Parametric(editor) = param.view() else {
            panic!("expected parametric editor");
        };
        assert!(!editor.is_dirty());
        param.handle_key(press(KeyCode::Right));
        param.handle_key(press(KeyCode::Left));
        param.handle_key(press(KeyCode::Tab));
        param.handle_key(press(KeyCode::BackTab));
        let DeviceView::Parametric(editor) = param.view() else {
            panic!("expected parametric editor");
        };
        assert!(!editor.is_dirty());

        // Moving to Gain and adjusting marks the draft dirty, and the reverse
        // adjustment returns it to clean.
        param.handle_key(press(KeyCode::Tab));
        param.handle_key(press(KeyCode::Up));
        let DeviceView::Parametric(editor) = param.view() else {
            panic!("expected parametric editor");
        };
        assert!(editor.is_dirty());
        param.handle_key(press(KeyCode::Down));
        let DeviceView::Parametric(editor) = param.view() else {
            panic!("expected parametric editor");
        };
        assert!(!editor.is_dirty());

        // Opening and cancelling numeric input without a change keeps it clean.
        param.handle_key(press(KeyCode::Enter));
        param.handle_key(press(KeyCode::Esc));
        let DeviceView::Parametric(editor) = param.view() else {
            panic!("expected parametric editor");
        };
        assert!(!editor.is_dirty());
    }

    #[test]
    fn equalizer_editors_warn_once_before_discarding_unsaved_changes() {
        for parametric in [false, true] {
            let mut editor = eq_editor(&[if parametric {
                "parametric equalizer"
            } else {
                "equalizer"
            }]);
            if parametric {
                open_parametric(&mut editor);
            } else {
                open_custom(&mut editor);
            }

            // Clean drafts close immediately without a warning.
            assert_eq!(
                editor.handle_key(press(KeyCode::Esc)),
                DeviceOutcome::Continue
            );
            assert_eq!(editor.view(), &DeviceView::List);
            assert_eq!(editor.message, None);

            if parametric {
                open_parametric(&mut editor);
                editor.handle_key(press(KeyCode::Tab));
                editor.handle_key(press(KeyCode::Up));
            } else {
                open_custom(&mut editor);
                editor.handle_key(press(KeyCode::Up));
            }
            assert!(matches!(
                editor.view(),
                DeviceView::Parametric(_) | DeviceView::EqualizerCurve(_)
            ));

            // First Esc warns and keeps the draft open.
            assert_eq!(
                editor.handle_key(press(KeyCode::Esc)),
                DeviceOutcome::Continue
            );
            assert!(matches!(
                editor.view(),
                DeviceView::Parametric(_) | DeviceView::EqualizerCurve(_)
            ));
            assert_eq!(editor.message.as_deref(), Some(UNSAVED_CHANGES_WARNING));

            // Another key disarms the warning and clears only the warning text.
            editor.handle_key(press(KeyCode::Up));
            assert_eq!(editor.message, None);
            assert!(matches!(
                editor.view(),
                DeviceView::Parametric(_) | DeviceView::EqualizerCurve(_)
            ));

            // A single Esc warns again instead of discarding.
            assert_eq!(
                editor.handle_key(press(KeyCode::Esc)),
                DeviceOutcome::Continue
            );
            assert!(matches!(
                editor.view(),
                DeviceView::Parametric(_) | DeviceView::EqualizerCurve(_)
            ));
            assert_eq!(editor.message.as_deref(), Some(UNSAVED_CHANGES_WARNING));

            // The second Esc while armed discards and returns to the list.
            assert_eq!(
                editor.handle_key(press(KeyCode::Esc)),
                DeviceOutcome::Continue
            );
            assert_eq!(editor.view(), &DeviceView::List);
            assert_eq!(editor.message, None);
        }
    }

    #[test]
    fn parametric_numeric_input_escape_cancels_without_discard_warning() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Up));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert!(param.is_editing());

        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert!(!param.is_editing());
        assert!(param.is_dirty());
        assert_eq!(editor.message, None);

        // Now that input is closed, Esc warns before discarding the draft.
        editor.handle_key(press(KeyCode::Esc));
        assert_eq!(editor.message.as_deref(), Some(UNSAVED_CHANGES_WARNING));
        assert!(matches!(editor.view(), DeviceView::Parametric(_)));
        editor.handle_key(press(KeyCode::Esc));
        assert_eq!(editor.view(), &DeviceView::List);
    }

    #[test]
    fn failed_f2_keeps_eq_draft_dirty_and_error_visible() {
        let mut custom = eq_editor(&["equalizer"]);
        open_custom(&mut custom);
        custom.handle_key(press(KeyCode::Up));
        if let DeviceView::EqualizerCurve(editor) = custom.view_mut() {
            editor.bands[1] = f64::NAN;
        }
        assert_eq!(
            custom.handle_key(press(KeyCode::F(2))),
            DeviceOutcome::Continue
        );
        let DeviceView::EqualizerCurve(editor) = custom.view() else {
            panic!("expected custom editor to stay open");
        };
        assert!(editor.is_dirty());
        assert!(custom.message.as_deref().unwrap().contains("finite"));

        let mut param = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut param);
        param.handle_key(press(KeyCode::Tab));
        param.handle_key(press(KeyCode::Up));
        if let DeviceView::Parametric(editor) = param.view_mut() {
            editor.bands[0].freq = 0;
        }
        assert_eq!(
            param.handle_key(press(KeyCode::F(2))),
            DeviceOutcome::Continue
        );
        let DeviceView::Parametric(editor) = param.view() else {
            panic!("expected parametric editor to stay open");
        };
        assert!(editor.is_dirty());
        assert!(param.message.as_deref().unwrap().contains("frequency"));
    }

    #[test]
    fn custom_editor_undo_restores_gains_resets_and_dirty_state() {
        let mut editor = eq_editor(&["equalizer"]);
        open_custom(&mut editor);
        editor.handle_key(press(KeyCode::Up));
        editor.handle_key(press(KeyCode::Up));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![1.0, 0.0, 0.0]);
        assert!(custom.is_dirty());

        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![0.5, 0.0, 0.0]);
        assert!(custom.is_dirty());

        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![0.0, 0.0, 0.0]);
        assert!(!custom.is_dirty());
        let undo_len = custom.history.len();
        // Repeated undo with an empty history is a no-op.
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![0.0, 0.0, 0.0]);
        assert_eq!(custom.history.len(), undo_len);
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert_eq!(editor.view(), &DeviceView::List);

        // Single-band and all-band resets are undoable and restore clean state.
        let mut reset = eq_editor(&["equalizer"]);
        reset.equalizer_curve = Some(vec![1.0, 2.0, 3.0]);
        open_custom(&mut reset);
        reset.handle_key(press(KeyCode::Char('r')));
        let DeviceView::EqualizerCurve(custom) = reset.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![0.0, 2.0, 3.0]);
        assert!(custom.is_dirty());
        reset.handle_key(press(KeyCode::Char('u')));
        let DeviceView::EqualizerCurve(custom) = reset.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![1.0, 2.0, 3.0]);
        assert!(!custom.is_dirty());

        reset.handle_key(press(KeyCode::Char('R')));
        let DeviceView::EqualizerCurve(custom) = reset.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![0.0, 0.0, 0.0]);
        assert!(custom.is_dirty());
        reset.handle_key(press(KeyCode::Char('u')));
        let DeviceView::EqualizerCurve(custom) = reset.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands, vec![1.0, 2.0, 3.0]);
        assert!(!custom.is_dirty());
    }

    #[test]
    fn custom_editor_undo_history_is_bounded_and_ignores_no_ops() {
        let mut fresh = eq_editor(&["equalizer"]);
        open_custom(&mut fresh);
        // Reset and repeated adjust at the same baseline/bounds are no-ops.
        fresh.handle_key(press(KeyCode::Char('r')));
        fresh.handle_key(press(KeyCode::Char('R')));
        let DeviceView::EqualizerCurve(custom) = fresh.view() else {
            panic!("expected custom editor");
        };
        assert!(!custom.is_dirty());
        assert!(custom.history.is_empty());

        // Reach the upper bound, then verify an extra step is not recorded.
        for _ in 0..24 {
            fresh.handle_key(press(KeyCode::Up));
        }
        let DeviceView::EqualizerCurve(custom) = fresh.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands[0], 12.0);
        assert_eq!(custom.history.len(), UNDO_HISTORY_LIMIT);
        fresh.handle_key(press(KeyCode::Up));
        let DeviceView::EqualizerCurve(custom) = fresh.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands[0], 12.0);
        assert_eq!(custom.history.len(), UNDO_HISTORY_LIMIT);
        fresh.handle_key(press(KeyCode::Char('u')));
        let DeviceView::EqualizerCurve(custom) = fresh.view() else {
            panic!("expected custom editor");
        };
        assert_eq!(custom.bands[0], 11.5);
    }

    #[test]
    fn parametric_editor_undo_covers_edits_kind_input_add_and_delete() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);

        // Gain adjustment undo.
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Up));
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].gain, 0.0);
        assert!(!param.is_dirty());

        // Confirmed numeric input undo.
        editor.handle_key(press(KeyCode::Enter));
        for character in ['1', '.', '5'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].gain, 1.5);
        assert!(param.is_dirty());
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].gain, 0.0);
        assert!(!param.is_dirty());

        // Filter type cycle undo (Enter and Space).
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].kind, ParametricKind::HighPass);
        assert!(param.is_dirty());
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].kind, ParametricKind::Peaking);
        assert!(!param.is_dirty());
        editor.handle_key(press(KeyCode::Char(' ')));
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].kind, ParametricKind::Peaking);

        // Add then undo clamps the selection back to the restored band list.
        editor.handle_key(press(KeyCode::Char('a')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands.len(), 2);
        assert_eq!(param.selected_band(), 1);
        assert!(param.is_dirty());
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands.len(), 1);
        assert_eq!(param.selected_band(), 0);
        assert!(!param.is_dirty());

        // Delete then undo restores the removed band, then undo removes it again.
        editor.handle_key(press(KeyCode::Char('a')));
        editor.handle_key(press(KeyCode::Char('d')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands.len(), 1);
        assert!(!param.is_dirty());
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands.len(), 2);
        assert!(param.is_dirty());
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands.len(), 1);
        assert!(!param.is_dirty());
    }

    #[test]
    fn parametric_editor_snaps_gain_to_step_relative_to_baseline() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        editor.equalizer_info = Some(EqualizerInfo::new(3, 1.0, 0.5, -12.0, 12.0).unwrap());
        editor.parametric_equalizer = Some(vec![band(1000, 1.3, 1.0, ParametricKind::Peaking)]);
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::Tab));

        // Adjustment snaps relative to the 1.0 dB baseline: 1.3 + 0.5 = 1.8
        // rounds to the 2.0 step.
        editor.handle_key(press(KeyCode::Up));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].gain, 2.0);

        // Confirmed numeric input snaps to the same baseline-relative grid:
        // 1.3 rounds to 1.5.
        editor.handle_key(press(KeyCode::Enter));
        for character in ['1', '.', '3'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].gain, 1.5);

        // Missing metadata falls back to a 0.5 dB step around 0.0 dB.
        let mut fallback = eq_editor(&["parametric equalizer"]);
        fallback.equalizer_info = None;
        fallback.parametric_equalizer = Some(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]);
        open_parametric(&mut fallback);
        fallback.handle_key(press(KeyCode::Tab));
        fallback.handle_key(press(KeyCode::Up));
        let DeviceView::Parametric(param) = fallback.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].gain, 0.5);
        fallback.handle_key(press(KeyCode::Enter));
        for character in ['0', '.', '3'] {
            fallback.handle_key(press(KeyCode::Char(character)));
        }
        fallback.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = fallback.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].gain, 0.5);
    }

    #[test]
    fn parametric_editor_history_is_bounded_and_ignores_no_ops() {
        let mut no_op = eq_editor(&["parametric equalizer"]);
        no_op.parametric_equalizer = Some(vec![band(20, 0.0, 1.0, ParametricKind::Peaking)]);
        open_parametric(&mut no_op);
        // Frequency is already at the lower bound, and deleting the last band
        // fails; neither may create an undo snapshot.
        no_op.handle_key(press(KeyCode::Down));
        no_op.handle_key(press(KeyCode::Enter));
        no_op.handle_key(press(KeyCode::Enter));
        no_op.handle_key(press(KeyCode::Char('d')));
        let DeviceView::Parametric(param) = no_op.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].freq, 20);
        assert!(!param.is_dirty());
        assert!(param.history.is_empty());
        assert!(no_op.message.as_deref().unwrap().contains("at least one"));

        // A failed add at the band limit does not record history either.
        let mut full = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut full);
        for _ in 0..MAX_PARAMETRIC_BANDS - 1 {
            full.handle_key(press(KeyCode::Char('a')));
        }
        let DeviceView::Parametric(param) = full.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands.len(), MAX_PARAMETRIC_BANDS);
        assert_eq!(param.history.len(), MAX_PARAMETRIC_BANDS - 1);
        full.handle_key(press(KeyCode::Char('a')));
        let DeviceView::Parametric(param) = full.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands.len(), MAX_PARAMETRIC_BANDS);
        assert_eq!(param.history.len(), MAX_PARAMETRIC_BANDS - 1);
        assert!(full.message.as_deref().unwrap().contains("16"));
        full.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = full.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands.len(), MAX_PARAMETRIC_BANDS - 1);

        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::Tab));
        for _ in 0..17 {
            editor.handle_key(press(KeyCode::Up));
        }
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.history.len(), UNDO_HISTORY_LIMIT);
        assert_eq!(param.bands[0].gain, 8.5);
        for _ in 0..UNDO_HISTORY_LIMIT {
            editor.handle_key(press(KeyCode::Char('u')));
        }
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].gain, 0.5);
        assert!(param.is_dirty());
    }

    #[test]
    fn undo_clears_discard_warning_and_restores_clean_close() {
        let mut editor = eq_editor(&["equalizer"]);
        open_custom(&mut editor);
        editor.handle_key(press(KeyCode::Up));
        editor.handle_key(press(KeyCode::Esc));
        assert_eq!(editor.message.as_deref(), Some(UNSAVED_CHANGES_WARNING));
        editor.handle_key(press(KeyCode::Char('u')));
        assert_eq!(editor.message, None);
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        assert!(!custom.is_dirty());
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert_eq!(editor.view(), &DeviceView::List);
    }

    #[test]
    fn decimal_input_rejects_invalid_characters_without_mutation() {
        let mut input = DecimalInput::new("1000");
        assert!(input.push('x').is_err());
        assert_eq!(input.buffer(), "1000");
        // The fresh flag is preserved so the next valid digit replaces it.
        assert_eq!(input.push('2'), Ok(()));
        assert_eq!(input.buffer(), "2");
        assert_eq!(input.push('.'), Ok(()));
        assert_eq!(input.buffer(), "2.");
        let duplicate = input.push('.').unwrap_err();
        assert!(duplicate.contains("one decimal point"), "{duplicate}");
        assert_eq!(input.buffer(), "2.");
        let mid_minus = input.push('-').unwrap_err();
        assert!(mid_minus.contains("start"), "{mid_minus}");
        assert_eq!(input.buffer(), "2.");
        assert_eq!(input.push('3'), Ok(()));
        assert_eq!(input.buffer(), "2.3");

        let mut negative = DecimalInput::new("5");
        assert_eq!(negative.push('-'), Ok(()));
        assert_eq!(negative.buffer(), "-");
        assert!(negative.push('-').is_err());
        assert_eq!(negative.buffer(), "-");
        assert_eq!(negative.push('1'), Ok(()));
        assert_eq!(negative.buffer(), "-1");
        assert_eq!(negative.parse("Gain"), Ok(-1.0));

        for raw in ["", "-", "."] {
            let invalid = DecimalInput::new(raw);
            assert_eq!(
                invalid.parse("Freq"),
                Err("Invalid Freq value".to_string()),
                "{raw:?}"
            );
        }
        let huge = DecimalInput::new("9".repeat(400));
        assert_eq!(huge.parse("Q"), Err("Invalid Q value".to_string()));
    }

    #[test]
    fn parametric_numeric_input_rejects_invalid_typing_and_keeps_editing() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);

        // Frequency input prefilled with 1000; invalid letters leave it intact.
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('x')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert!(param.is_editing());
        assert_eq!(param.edit_buffer(), Some("1000"));
        assert!(!param.is_dirty());
        assert!(
            editor
                .message
                .as_deref()
                .unwrap()
                .contains("Invalid character 'x'")
        );

        // A valid digit clears the warning and replaces the fresh prefill.
        editor.handle_key(press(KeyCode::Char('2')));
        assert_eq!(editor.message, None);
        editor.handle_key(press(KeyCode::Char('.')));
        editor.handle_key(press(KeyCode::Char('.')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.edit_buffer(), Some("2."));
        assert!(editor.message.as_deref().unwrap().contains("decimal"));
        editor.handle_key(press(KeyCode::Char('-')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.edit_buffer(), Some("2."));
        assert!(editor.message.as_deref().unwrap().contains("start"));
        editor.handle_key(press(KeyCode::Char('3')));
        assert_eq!(editor.message, None);

        // Clearing the buffer and confirming shows a field-specific error and
        // stays in edit mode without changing the band.
        for _ in 0..3 {
            editor.handle_key(press(KeyCode::Backspace));
        }
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.edit_buffer(), Some(""));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert!(param.is_editing());
        assert!(!param.is_dirty());
        assert_eq!(editor.message.as_deref(), Some("Invalid Frequency value"));
        editor.handle_key(press(KeyCode::Esc));
        assert_eq!(editor.message, None);

        // Gain and Q report their own labels for incomplete/invalid values.
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('-')));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert!(param.is_editing());
        assert_eq!(editor.message.as_deref(), Some("Invalid Gain value"));
        editor.handle_key(press(KeyCode::Esc));

        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('.')));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert!(param.is_editing());
        assert_eq!(editor.message.as_deref(), Some("Invalid Q value"));
        editor.handle_key(press(KeyCode::Esc));
        assert_eq!(editor.message, None);

        // Out-of-range confirmed values clamp to the field bounds.
        editor.handle_key(press(KeyCode::BackTab));
        editor.handle_key(press(KeyCode::BackTab));
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('5')));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].freq, PARAMETRIC_FREQ_MIN);
        assert!(param.is_dirty());
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].freq, 1000);
        assert!(!param.is_dirty());

        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('0')));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].q, PARAMETRIC_Q_MIN);
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        assert_eq!(param.bands[0].q, 1.0);
        assert!(!param.is_dirty());
    }

    #[test]
    fn from_state_copies_equalizer_fields() {
        let mut state = UiState::new(10, crate::cli::Mode::Normal);
        state.equalizer_info = Some(equalizer_info(5, 0.5));
        state.equalizer_preset_curves = vec![vec![0.0; 5]];
        state.device_state.volume_limiter = Some(true);
        state.device_state.equalizer_curve = Some(vec![1.0, 2.0, 3.0, 4.0, 5.0]);
        state.device_state.parametric_equalizer =
            Some(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]);
        state.device_state.equalizer_mode = Some(EqualizerMode::Custom);

        let editor = DeviceEditor::from_state(&state);

        assert!(editor.volume_limiter);
        assert_eq!(editor.equalizer_info, Some(equalizer_info(5, 0.5)));
        assert_eq!(editor.equalizer_preset_curves, vec![vec![0.0; 5]]);
        assert_eq!(editor.equalizer_curve, Some(vec![1.0, 2.0, 3.0, 4.0, 5.0]));
        assert_eq!(
            editor.parametric_equalizer,
            Some(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)])
        );
        assert_eq!(editor.equalizer_mode, Some(EqualizerMode::Custom));
    }

    fn custom_state(editor: &DeviceEditor) -> (Vec<f64>, usize) {
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor");
        };
        (custom.bands.clone(), custom.selected())
    }

    #[test]
    fn custom_editor_keyboard_table_covers_navigation_coarse_and_noops() {
        let mut editor = eq_editor(&["equalizer"]);
        editor.equalizer_curve = Some(vec![0.0, 1.0, -1.0]);
        open_custom(&mut editor);
        assert_eq!(custom_state(&editor), (vec![0.0, 1.0, -1.0], 0));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(!custom.is_dirty());
        }

        for code in [
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Char(' '),
            KeyCode::Char('a'),
            KeyCode::Char('d'),
            KeyCode::Delete,
            KeyCode::Char('s'),
        ] {
            assert_eq!(editor.handle_key(press(code)), DeviceOutcome::Continue);
            assert_eq!(custom_state(&editor), (vec![0.0, 1.0, -1.0], 0), "{code:?}");
        }
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(!custom.is_dirty());
        }

        for (key, expected) in [
            (KeyCode::Left, 2),
            (KeyCode::Right, 0),
            (KeyCode::End, 2),
            (KeyCode::Home, 0),
            (KeyCode::Right, 1),
            (KeyCode::Right, 2),
        ] {
            editor.handle_key(press(key));
            assert_eq!(custom_state(&editor).1, expected, "{key:?}");
        }
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(!custom.is_dirty(), "navigation must not dirty the draft");
        }

        // Standard and coarse steps snap to the device step and clamp.
        editor.handle_key(press(KeyCode::Home));
        editor.handle_key(press(KeyCode::Up));
        assert_eq!(custom_state(&editor).0[0], 0.5);
        editor.handle_key(press(KeyCode::Down));
        assert_eq!(custom_state(&editor).0[0], 0.0);
        editor.handle_key(press(KeyCode::PageUp));
        assert_eq!(custom_state(&editor).0[0], 2.5);
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(custom_state(&editor).0[0], 0.0);
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(!custom.is_dirty());
        }

        editor.handle_key(press(KeyCode::Right));
        for _ in 0..12 {
            editor.handle_key(press(KeyCode::PageUp));
        }
        assert_eq!(custom_state(&editor).0[1], 12.0);
        for _ in 0..24 {
            editor.handle_key(press(KeyCode::PageDown));
        }
        assert_eq!(custom_state(&editor).0[1], -12.0);
    }

    #[test]
    fn custom_editor_numeric_input_displays_confirms_snaps_and_cancels() {
        let mut editor = eq_editor(&["equalizer"]);
        editor.equalizer_info = Some(EqualizerInfo::new(3, 1.0, 0.5, -12.0, 12.0).unwrap());
        editor.equalizer_curve = Some(vec![1.0, 2.3, 0.0]);
        open_custom(&mut editor);
        editor.handle_key(press(KeyCode::Right));

        editor.handle_key(press(KeyCode::Enter));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(custom.is_editing());
            assert_eq!(custom.edit_buffer(), Some("2.3"));
            assert!(!custom.is_dirty());
        }

        // Invalid characters are rejected with a message and leave the buffer.
        editor.handle_key(press(KeyCode::Char('x')));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(custom.is_editing());
            assert_eq!(custom.edit_buffer(), Some("2.3"));
            assert!(
                editor
                    .message
                    .as_deref()
                    .unwrap()
                    .contains("Invalid character 'x'")
            );
        }

        // Navigation and mutation keys are ignored while gain input is active.
        for code in [
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::F(2),
        ] {
            assert_eq!(editor.handle_key(press(code)), DeviceOutcome::Continue);
            assert_eq!(custom_state(&editor).1, 1, "{code:?}");
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(custom.is_editing(), "{code:?}");
            assert_eq!(custom.edit_buffer(), Some("2.3"), "{code:?}");
            assert_eq!(custom_state(&editor).0, vec![1.0, 2.3, 0.0]);
        }

        // Esc cancels only the input without dirtying or warning.
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(!custom.is_editing());
            assert!(!custom.is_dirty());
            assert_eq!(custom.edit_buffer(), None);
        }
        assert_eq!(editor.message, None);

        // Confirming the non-grid prefill snaps relative to the baseline and
        // step, and undo restores the original value.
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Enter));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(!custom.is_editing());
            assert_eq!(custom.bands[1], 2.5);
            assert!(custom.is_dirty());
            assert_eq!(custom.history.len(), 1);
        }
        editor.handle_key(press(KeyCode::Char('u')));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert_eq!(custom.bands[1], 2.3);
            assert!(!custom.is_dirty());
            assert!(custom.history.is_empty());
        }

        // Out-of-range confirmed input clamps to the maximum and is undoable.
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('2')));
        editor.handle_key(press(KeyCode::Char('0')));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert_eq!(custom.edit_buffer(), Some("20"));
        }
        editor.handle_key(press(KeyCode::Enter));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(!custom.is_editing());
            assert_eq!(custom.bands[1], 12.0);
            assert!(custom.is_dirty());
            assert_eq!(custom.history.len(), 1);
        }
        editor.handle_key(press(KeyCode::Char('u')));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert_eq!(custom.bands[1], 2.3);
            assert!(!custom.is_dirty());
            assert!(custom.history.is_empty());
        }

        // A fresh input replaces the prefill, supports a leading '-', and
        // Backspace edits typed characters.
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('-')));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert_eq!(custom.edit_buffer(), Some("-"));
        }
        editor.handle_key(press(KeyCode::Char('4')));
        editor.handle_key(press(KeyCode::Char('5')));
        editor.handle_key(press(KeyCode::Backspace));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert_eq!(custom.edit_buffer(), Some("-4"));
        }
        editor.handle_key(press(KeyCode::Enter));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(!custom.is_editing());
            assert_eq!(custom.bands[1], -4.0);
            assert!(custom.is_dirty());
            assert_eq!(custom.history.len(), 1);
        }
        editor.handle_key(press(KeyCode::Char('u')));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert_eq!(custom.bands[1], 2.3);
            assert!(!custom.is_dirty());
            assert!(custom.history.is_empty());
        }

        // Confirming an unchanged value closes input without recording history.
        editor.handle_key(press(KeyCode::Home));
        editor.handle_key(press(KeyCode::Enter));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert_eq!(custom.edit_buffer(), Some("1"));
        }
        editor.handle_key(press(KeyCode::Enter));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(!custom.is_editing());
            assert!(!custom.is_dirty());
            assert!(custom.history.is_empty());
        }

        // Invalid confirm keeps editing with a message; Backspace is supported.
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Backspace));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert_eq!(custom.edit_buffer(), Some(""));
        }
        editor.handle_key(press(KeyCode::Enter));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(custom.is_editing());
            assert_eq!(editor.message.as_deref(), Some("Invalid Gain value"));
        }
        editor.handle_key(press(KeyCode::Esc));
        assert_eq!(editor.message, None);

        // Esc while editing a dirty draft cancels input first, then warns.
        editor.handle_key(press(KeyCode::Right));
        editor.handle_key(press(KeyCode::Up));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(custom.is_dirty());
        }
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('5')));
        editor.handle_key(press(KeyCode::Esc));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert!(!custom.is_editing());
            assert!(custom.is_dirty());
        }
        assert_eq!(editor.message, None);
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            DeviceOutcome::Continue
        );
        assert_eq!(editor.message.as_deref(), Some(UNSAVED_CHANGES_WARNING));

        // Confirmed input records undo and restores the previous gain.
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('5')));
        editor.handle_key(press(KeyCode::Enter));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert_eq!(custom.bands[1], 5.0);
        }
        editor.handle_key(press(KeyCode::Char('u')));
        {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            assert_eq!(custom.bands[1], 3.0);
        }
    }

    fn parametric_freq(editor: &DeviceEditor) -> u16 {
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor");
        };
        param.bands[0].freq
    }

    #[test]
    fn parametric_editor_frequency_logarithmic_and_coarse_steps_clamp() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);

        editor.handle_key(press(KeyCode::Up));
        assert_eq!(parametric_freq(&editor), 1059);
        editor.handle_key(press(KeyCode::Up));
        assert_eq!(parametric_freq(&editor), 1122);
        editor.handle_key(press(KeyCode::Down));
        assert_eq!(parametric_freq(&editor), 1059);
        editor.handle_key(press(KeyCode::Down));
        assert_eq!(parametric_freq(&editor), 1000);

        // Old +/- keys are no-ops under the unified key table.
        for _ in 0..4 {
            editor.handle_key(press(KeyCode::Char('u')));
        }
        for character in ['+', '-'] {
            editor.handle_key(press(KeyCode::Char(character)));
        }
        assert_eq!(parametric_freq(&editor), 1000);
        {
            let DeviceView::Parametric(param) = editor.view() else {
                unreachable!();
            };
            assert!(!param.is_dirty());
            assert!(param.history.is_empty());
        }

        // Coarse frequency steps double/halve, round, and clamp.
        editor.handle_key(press(KeyCode::PageUp));
        assert_eq!(parametric_freq(&editor), 2000);
        editor.handle_key(press(KeyCode::PageUp));
        assert_eq!(parametric_freq(&editor), 4000);
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(parametric_freq(&editor), 2000);
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(parametric_freq(&editor), 1000);
        if let DeviceView::Parametric(param) = &mut editor.view {
            param.bands[0].freq = 1059;
        }
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(parametric_freq(&editor), 530);
        editor.handle_key(press(KeyCode::PageUp));
        assert_eq!(parametric_freq(&editor), 1060);

        // Bounds clamp without recording history for no-op adjustments.
        let mut low = eq_editor(&["parametric equalizer"]);
        low.parametric_equalizer = Some(vec![band(20, 0.0, 1.0, ParametricKind::Peaking)]);
        open_parametric(&mut low);
        low.handle_key(press(KeyCode::Down));
        low.handle_key(press(KeyCode::PageDown));
        let DeviceView::Parametric(param) = low.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].freq, 20);
        assert!(!param.is_dirty());
        assert!(param.history.is_empty());
        low.handle_key(press(KeyCode::Up));
        assert_eq!(parametric_freq(&low), 21);

        let mut high = eq_editor(&["parametric equalizer"]);
        high.parametric_equalizer = Some(vec![band(20_000, 0.0, 1.0, ParametricKind::Peaking)]);
        open_parametric(&mut high);
        high.handle_key(press(KeyCode::Up));
        high.handle_key(press(KeyCode::PageUp));
        let DeviceView::Parametric(param) = high.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].freq, PARAMETRIC_FREQ_MAX);
        assert!(!param.is_dirty());
        assert!(param.history.is_empty());
        high.handle_key(press(KeyCode::Down));
        assert_eq!(parametric_freq(&high), 18_877);

        let mut coarse = eq_editor(&["parametric equalizer"]);
        coarse.parametric_equalizer = Some(vec![band(15_000, 0.0, 1.0, ParametricKind::Peaking)]);
        open_parametric(&mut coarse);
        coarse.handle_key(press(KeyCode::PageUp));
        assert_eq!(parametric_freq(&coarse), PARAMETRIC_FREQ_MAX);
        coarse.handle_key(press(KeyCode::PageDown));
        assert_eq!(parametric_freq(&coarse), 10_000);

        let mut coarse_low = eq_editor(&["parametric equalizer"]);
        coarse_low.parametric_equalizer = Some(vec![band(30, 0.0, 1.0, ParametricKind::Peaking)]);
        open_parametric(&mut coarse_low);
        coarse_low.handle_key(press(KeyCode::PageDown));
        assert_eq!(parametric_freq(&coarse_low), PARAMETRIC_FREQ_MIN);
        let history_len = {
            let DeviceView::Parametric(param) = coarse_low.view() else {
                unreachable!();
            };
            param.history.len()
        };
        coarse_low.handle_key(press(KeyCode::PageDown));
        assert_eq!(parametric_freq(&coarse_low), PARAMETRIC_FREQ_MIN);
        let DeviceView::Parametric(param) = coarse_low.view() else {
            unreachable!();
        };
        assert_eq!(param.history.len(), history_len);
    }

    #[test]
    fn parametric_editor_q_steps_normalize_drift_and_clamp() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Tab));
        let q = |editor: &DeviceEditor| {
            let DeviceView::Parametric(param) = editor.view() else {
                panic!("expected parametric editor");
            };
            param.bands[0].q
        };

        for expected in [1.1, 1.21, 1.33, 1.21, 1.1, 1.0] {
            editor.handle_key(press(if expected > q(&editor) {
                KeyCode::Up
            } else {
                KeyCode::Down
            }));
            assert_eq!(q(&editor), expected);
        }
        editor.handle_key(press(KeyCode::PageUp));
        assert_eq!(q(&editor), 2.0);
        editor.handle_key(press(KeyCode::PageUp));
        assert_eq!(q(&editor), 4.0);
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(q(&editor), 2.0);
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(q(&editor), 1.0);

        // Bounds are no-ops without creating history.
        let mut low = eq_editor(&["parametric equalizer"]);
        low.parametric_equalizer = Some(vec![band(
            1000,
            0.0,
            PARAMETRIC_Q_MIN,
            ParametricKind::Peaking,
        )]);
        open_parametric(&mut low);
        low.handle_key(press(KeyCode::Tab));
        low.handle_key(press(KeyCode::Tab));
        low.handle_key(press(KeyCode::Down));
        low.handle_key(press(KeyCode::PageDown));
        let DeviceView::Parametric(param) = low.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].q, PARAMETRIC_Q_MIN);
        assert!(!param.is_dirty());
        assert!(param.history.is_empty());

        let mut high = eq_editor(&["parametric equalizer"]);
        high.parametric_equalizer = Some(vec![band(
            1000,
            0.0,
            PARAMETRIC_Q_MAX,
            ParametricKind::Peaking,
        )]);
        open_parametric(&mut high);
        high.handle_key(press(KeyCode::Tab));
        high.handle_key(press(KeyCode::Tab));
        high.handle_key(press(KeyCode::Up));
        high.handle_key(press(KeyCode::PageUp));
        let DeviceView::Parametric(param) = high.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].q, PARAMETRIC_Q_MAX);
        assert!(!param.is_dirty());
        assert!(param.history.is_empty());
        high.handle_key(press(KeyCode::Down));
        let DeviceView::Parametric(param) = high.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].q, 18.18);

        // Coarse division rounds to two decimals before clamping to the floor.
        let mut rounded = eq_editor(&["parametric equalizer"]);
        rounded.parametric_equalizer = Some(vec![band(1000, 0.0, 0.15, ParametricKind::Peaking)]);
        open_parametric(&mut rounded);
        rounded.handle_key(press(KeyCode::Tab));
        rounded.handle_key(press(KeyCode::Tab));
        rounded.handle_key(press(KeyCode::PageDown));
        let DeviceView::Parametric(param) = rounded.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].q, PARAMETRIC_Q_MIN);
    }

    #[test]
    fn parametric_editor_type_cycles_with_arrows_and_coarse_is_noop() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Tab));
        let kind = |editor: &DeviceEditor| {
            let DeviceView::Parametric(param) = editor.view() else {
                panic!("expected parametric editor");
            };
            param.bands[0].kind
        };

        for expected in [
            ParametricKind::HighPass,
            ParametricKind::HighShelf,
            ParametricKind::Notch,
            ParametricKind::LowShelf,
            ParametricKind::LowPass,
            ParametricKind::Peaking,
        ] {
            editor.handle_key(press(KeyCode::Up));
            assert_eq!(kind(&editor), expected);
        }
        for expected in [
            ParametricKind::LowPass,
            ParametricKind::LowShelf,
            ParametricKind::Notch,
            ParametricKind::HighShelf,
            ParametricKind::HighPass,
            ParametricKind::Peaking,
        ] {
            editor.handle_key(press(KeyCode::Down));
            assert_eq!(kind(&editor), expected);
        }

        let mut coarse = eq_editor(&["parametric equalizer"]);
        open_parametric(&mut coarse);
        coarse.handle_key(press(KeyCode::Tab));
        coarse.handle_key(press(KeyCode::Tab));
        coarse.handle_key(press(KeyCode::Tab));
        coarse.handle_key(press(KeyCode::PageUp));
        coarse.handle_key(press(KeyCode::PageDown));
        coarse.handle_key(press(KeyCode::Char('r')));
        coarse.handle_key(press(KeyCode::Char('R')));
        let DeviceView::Parametric(param) = coarse.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[0].kind, ParametricKind::Peaking);
        assert!(!param.is_dirty());
        assert!(param.history.is_empty());
    }

    #[test]
    fn parametric_editor_add_derives_frequency_and_inserts_after_selected() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        editor.equalizer_info = Some(EqualizerInfo::new(3, 1.0, 0.5, -12.0, 12.0).unwrap());
        editor.parametric_equalizer = Some(vec![
            band(100, 0.0, 1.0, ParametricKind::Peaking),
            band(1000, 0.0, 1.0, ParametricKind::Peaking),
            band(4000, 0.0, 1.0, ParametricKind::Peaking),
        ]);
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::Right));
        editor.handle_key(press(KeyCode::Char('a')));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), 4);
        assert_eq!(param.selected_band(), 2);
        assert_eq!(
            param.bands,
            vec![
                band(100, 0.0, 1.0, ParametricKind::Peaking),
                band(1000, 0.0, 1.0, ParametricKind::Peaking),
                band(316, 1.0, 1.0, ParametricKind::Peaking),
                band(4000, 0.0, 1.0, ParametricKind::Peaking),
            ]
        );
        assert!(param.is_dirty());
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), 3);
        assert_eq!(param.selected_band(), 1);
        assert_eq!(param.bands[1].freq, 1000);
        assert!(!param.is_dirty());
    }

    #[test]
    fn parametric_editor_add_frequency_handles_single_duplicate_and_bounds() {
        // A single band has no neighbor and falls back to 1000 Hz.
        let mut single = eq_editor(&["parametric equalizer"]);
        single.parametric_equalizer = Some(vec![band(5000, 0.0, 1.0, ParametricKind::Peaking)]);
        open_parametric(&mut single);
        single.handle_key(press(KeyCode::Char('a')));
        let DeviceView::Parametric(param) = single.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), 2);
        assert_eq!(param.selected_band(), 1);
        assert_eq!(param.bands[1].freq, 1000);

        // Duplicate frequencies move one Hz away from the selected band.
        let mut duplicate = eq_editor(&["parametric equalizer"]);
        duplicate.parametric_equalizer = Some(vec![
            band(1000, 0.0, 1.0, ParametricKind::Peaking),
            band(1000, 1.0, 1.0, ParametricKind::Peaking),
            band(2000, 2.0, 1.0, ParametricKind::Peaking),
        ]);
        open_parametric(&mut duplicate);
        duplicate.handle_key(press(KeyCode::Char('a')));
        let DeviceView::Parametric(param) = duplicate.view() else {
            unreachable!();
        };
        assert_eq!(param.bands.len(), 4);
        assert_eq!(param.selected_band(), 1);
        assert_eq!(param.bands[1].freq, 1001);
        assert_eq!(param.bands[2].gain, 1.0);

        let mut high = eq_editor(&["parametric equalizer"]);
        high.parametric_equalizer = Some(vec![
            band(PARAMETRIC_FREQ_MAX, 0.0, 1.0, ParametricKind::Peaking),
            band(PARAMETRIC_FREQ_MAX, 0.0, 1.0, ParametricKind::Peaking),
        ]);
        open_parametric(&mut high);
        high.handle_key(press(KeyCode::Char('a')));
        let DeviceView::Parametric(param) = high.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[1].freq, PARAMETRIC_FREQ_MAX - 1);

        let mut low = eq_editor(&["parametric equalizer"]);
        low.parametric_equalizer = Some(vec![
            band(PARAMETRIC_FREQ_MIN, 0.0, 1.0, ParametricKind::Peaking),
            band(PARAMETRIC_FREQ_MIN, 0.0, 1.0, ParametricKind::Peaking),
        ]);
        open_parametric(&mut low);
        low.handle_key(press(KeyCode::Char('a')));
        let DeviceView::Parametric(param) = low.view() else {
            unreachable!();
        };
        assert_eq!(param.bands[1].freq, PARAMETRIC_FREQ_MIN + 1);
    }

    #[test]
    fn parametric_editor_sort_is_stable_preserves_selection_and_undo() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        editor.parametric_equalizer = Some(vec![
            band(3000, 1.0, 1.0, ParametricKind::Peaking),
            band(1000, 2.0, 1.0, ParametricKind::Peaking),
            band(1000, 3.0, 1.0, ParametricKind::Peaking),
            band(2000, 4.0, 1.0, ParametricKind::Peaking),
        ]);
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::Right));
        editor.handle_key(press(KeyCode::Right));
        editor.handle_key(press(KeyCode::Char('s')));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        let gains: Vec<f64> = param.bands.iter().map(|band| band.gain).collect();
        assert_eq!(gains, vec![2.0, 3.0, 4.0, 1.0]);
        assert_eq!(param.selected_band(), 1);
        assert_eq!(param.bands[param.selected_band()].gain, 3.0);
        assert!(param.is_dirty());
        assert_eq!(param.history.len(), 1);

        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        let gains: Vec<f64> = param.bands.iter().map(|band| band.gain).collect();
        assert_eq!(gains, vec![1.0, 2.0, 3.0, 4.0]);
        assert_eq!(param.selected_band(), 2);
        assert_eq!(param.bands[param.selected_band()].gain, 3.0);
        assert!(!param.is_dirty());

        // Sorting an already sorted list is a no-op without history.
        let mut sorted = eq_editor(&["parametric equalizer"]);
        sorted.parametric_equalizer = Some(vec![
            band(100, 0.0, 1.0, ParametricKind::Peaking),
            band(1000, 1.0, 1.0, ParametricKind::Peaking),
            band(1000, 2.0, 1.0, ParametricKind::Peaking),
        ]);
        open_parametric(&mut sorted);
        placed_right_twice(&mut sorted);
        let before = {
            let DeviceView::Parametric(param) = sorted.view() else {
                unreachable!();
            };
            (param.bands.clone(), param.selected_band())
        };
        sorted.handle_key(press(KeyCode::Char('s')));
        let DeviceView::Parametric(param) = sorted.view() else {
            unreachable!();
        };
        assert_eq!((param.bands.clone(), param.selected_band()), before);
        assert!(!param.is_dirty());
        assert!(param.history.is_empty());
    }

    fn placed_right_twice(editor: &mut DeviceEditor) {
        editor.handle_key(press(KeyCode::Right));
        editor.handle_key(press(KeyCode::Right));
    }

    #[test]
    fn parametric_editor_delete_keeps_selection_and_undo_restores_it() {
        let mut editor = eq_editor(&["parametric equalizer"]);
        editor.parametric_equalizer = Some(vec![
            band(100, 0.0, 1.0, ParametricKind::Peaking),
            band(200, 0.0, 1.0, ParametricKind::Peaking),
            band(300, 0.0, 1.0, ParametricKind::Peaking),
        ]);
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::Right));
        editor.handle_key(press(KeyCode::Delete));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(
            param.bands.iter().map(|band| band.freq).collect::<Vec<_>>(),
            vec![100, 300]
        );
        assert_eq!(param.selected_band(), 1);
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(
            param.bands.iter().map(|band| band.freq).collect::<Vec<_>>(),
            vec![100, 200, 300]
        );
        assert_eq!(param.selected_band(), 1);
        assert!(!param.is_dirty());
    }

    // --- equalizer profiles ------------------------------------------------

    fn type_profile_name(editor: &mut DeviceEditor, name: &str) {
        for character in name.chars() {
            editor.handle_key(press(KeyCode::Char(character)));
        }
    }

    fn open_custom_with_profiles(
        dir: &std::path::Path,
        profiles: EqProfiles,
    ) -> (DeviceEditor, std::path::PathBuf) {
        let path = dir.join("profiles.toml");
        let mut editor = eq_editor(&["equalizer"]);
        let warnings = editor.configure_profiles("1038:12ad", &path);
        assert!(warnings.is_empty(), "{warnings:?}");
        editor.set_profiles("1038:12ad", profiles);
        open_custom(&mut editor);
        (editor, path)
    }

    #[test]
    fn custom_editor_f5_saves_profile_to_the_configured_file() {
        let dir = tempfile::tempdir().unwrap();
        let (mut editor, path) = open_custom_with_profiles(dir.path(), EqProfiles::default());
        editor.handle_key(press(KeyCode::Up));

        assert_eq!(
            editor.handle_key(press(KeyCode::F(5))),
            DeviceOutcome::Continue
        );
        assert!(matches!(
            editor.view(),
            DeviceView::EqualizerCurve(custom) if custom.profile_prompt().is_some()
        ));
        type_profile_name(&mut editor, "  Bass  ");
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            DeviceOutcome::Continue
        );

        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_prompt().is_none());
        assert_eq!(editor.profile_count(), 1);
        assert!(
            editor.message.as_deref().unwrap().contains("Saved profile"),
            "{:?}",
            editor.message
        );
        let eq_profiles::LoadedProfiles {
            profiles: stored,
            warnings,
            writable,
        } = eq_profiles::load(&path);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(writable);
        assert_eq!(
            stored.get("1038:12ad", "Bass"),
            Some(&EqProfile::Custom(vec![0.5, 0.0, 0.0]))
        );
    }

    #[test]
    fn parametric_editor_f5_saves_profile_to_the_configured_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        let mut editor = eq_editor(&["parametric equalizer"]);
        editor.parametric_equalizer = Some(vec![
            band(250, -2.0, 1.0, ParametricKind::LowShelf),
            band(4000, 3.0, 2.0, ParametricKind::Peaking),
        ]);
        assert!(editor.configure_profiles("1038:12ad", &path).is_empty());
        open_parametric(&mut editor);

        editor.handle_key(press(KeyCode::F(5)));
        type_profile_name(&mut editor, "Vocal");
        editor.handle_key(press(KeyCode::Enter));

        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert!(param.profile_prompt().is_none());
        assert_eq!(editor.profile_count(), 1);
        let eq_profiles::LoadedProfiles {
            profiles: stored,
            warnings,
            writable,
        } = eq_profiles::load(&path);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(writable);
        assert_eq!(
            stored.get("1038:12ad", "Vocal"),
            Some(&EqProfile::Parametric(vec![
                band(250, -2.0, 1.0, ParametricKind::LowShelf),
                band(4000, 3.0, 2.0, ParametricKind::Peaking),
            ]))
        );
    }

    #[test]
    fn f5_existing_name_requires_confirmation_before_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let mut profiles = EqProfiles::default();
        profiles.insert(
            "1038:12ad",
            "Bass".to_string(),
            EqProfile::Custom(vec![4.0, 4.0, 4.0]),
        );
        let (mut editor, path) = open_custom_with_profiles(dir.path(), profiles);
        editor.handle_key(press(KeyCode::Up));

        editor.handle_key(press(KeyCode::F(5)));
        type_profile_name(&mut editor, "Bass");
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        let prompt = custom.profile_prompt().expect("confirmation prompt");
        assert!(
            prompt.text().contains("Overwrite profile \"Bass\"?"),
            "{prompt:?}"
        );
        assert!(matches!(
            prompt,
            ProfilePrompt::ConfirmOverwrite { name } if name == "Bass"
        ));

        // Cancelling leaves the saved profile and file untouched.
        editor.handle_key(press(KeyCode::Char('n')));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_prompt().is_none());
        assert_eq!(editor.profile_count(), 1);
        assert!(!path.exists());
        assert_eq!(
            editor.profile_context.profiles.get("1038:12ad", "Bass"),
            Some(&EqProfile::Custom(vec![4.0, 4.0, 4.0]))
        );

        // Confirming with y overwrites with the current draft.
        editor.handle_key(press(KeyCode::F(5)));
        type_profile_name(&mut editor, "Bass");
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('y')));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_prompt().is_none());
        assert_eq!(
            editor.profile_context.profiles.get("1038:12ad", "Bass"),
            Some(&EqProfile::Custom(vec![0.5, 0.0, 0.0]))
        );
        let eq_profiles::LoadedProfiles {
            profiles: stored,
            warnings,
            writable,
        } = eq_profiles::load(&path);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(writable);
        assert_eq!(
            stored.get("1038:12ad", "Bass"),
            Some(&EqProfile::Custom(vec![0.5, 0.0, 0.0]))
        );
    }

    #[test]
    fn f5_name_prompt_rejects_empty_whitespace_control_and_long_names() {
        let dir = tempfile::tempdir().unwrap();
        let (mut editor, path) = open_custom_with_profiles(dir.path(), EqProfiles::default());

        editor.handle_key(press(KeyCode::F(5)));
        editor.handle_key(press(KeyCode::Enter));
        assert!(
            editor
                .message
                .as_deref()
                .unwrap()
                .contains("cannot be empty"),
            "{:?}",
            editor.message
        );
        editor.handle_key(press(KeyCode::Char(' ')));
        editor.handle_key(press(KeyCode::Enter));
        assert!(
            editor
                .message
                .as_deref()
                .unwrap()
                .contains("cannot be empty"),
            "{:?}",
            editor.message
        );

        editor.handle_key(press(KeyCode::Esc));
        editor.handle_key(press(KeyCode::F(5)));
        editor.handle_key(press(KeyCode::Char('\n')));
        assert!(
            editor.message.as_deref().unwrap().contains("control"),
            "{:?}",
            editor.message
        );
        editor.handle_key(press(KeyCode::Backspace));
        editor.handle_key(press(KeyCode::Backspace));

        let too_long = "x".repeat(MAX_PROFILE_NAME_CHARS);
        type_profile_name(&mut editor, &too_long);
        editor.handle_key(press(KeyCode::Char('y')));
        assert!(
            editor.message.as_deref().unwrap().contains("at most 32"),
            "{:?}",
            editor.message
        );
        assert!(!path.exists());
        editor.handle_key(press(KeyCode::Enter));
        assert_eq!(editor.profile_count(), 1);
    }

    #[test]
    fn f5_validation_failure_names_profile_and_reason_without_saving() {
        let dir = tempfile::tempdir().unwrap();
        let (mut editor, path) = open_custom_with_profiles(dir.path(), EqProfiles::default());
        if let DeviceView::EqualizerCurve(custom) = editor.view_mut() {
            custom.bands.pop();
        }

        editor.handle_key(press(KeyCode::F(5)));
        type_profile_name(&mut editor, "Bad");
        editor.handle_key(press(KeyCode::Enter));

        let message = editor.message.as_deref().unwrap();
        assert!(message.contains("Profile \"Bad\""), "{message}");
        assert!(message.contains("needs 3 bands"), "{message}");
        assert_eq!(editor.profile_count(), 0);
        assert!(!path.exists());
        assert!(matches!(editor.view(), DeviceView::EqualizerCurve(_)));

        let mut param = eq_editor(&["parametric equalizer"]);
        param.parametric_equalizer = Some(vec![band(1000, 20.0, 1.0, ParametricKind::Peaking)]);
        let param_path = dir.path().join("parametric-profiles.toml");
        param.configure_profiles("1038:12ad", &param_path);
        open_parametric(&mut param);
        param.handle_key(press(KeyCode::F(5)));
        type_profile_name(&mut param, "Loud");
        param.handle_key(press(KeyCode::Enter));
        let message = param.message.as_deref().unwrap();
        assert!(message.contains("Profile \"Loud\""), "{message}");
        assert!(message.contains("gain"), "{message}");
        assert_eq!(param.profile_count(), 0);
        assert!(!param_path.exists());
    }

    #[test]
    fn f5_save_error_is_reported_without_crashing_or_updating_memory() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("profiles.toml");
        eq_profiles::save_to_path(&blocked, &EqProfiles::default()).unwrap();
        let mut editor = eq_editor(&["equalizer"]);
        let warnings = editor.configure_profiles("1038:12ad", &blocked);
        assert!(warnings.is_empty(), "{warnings:?}");
        open_custom(&mut editor);
        std::fs::remove_file(&blocked).unwrap();
        std::fs::create_dir(&blocked).unwrap();

        editor.handle_key(press(KeyCode::F(5)));
        type_profile_name(&mut editor, "Bass");
        editor.handle_key(press(KeyCode::Enter));

        let message = editor.message.as_deref().unwrap();
        assert!(
            message.contains("Could not save profile \"Bass\""),
            "{message}"
        );
        assert!(!message.contains("left untouched"), "{message}");
        assert_eq!(editor.profile_count(), 0);
        assert!(blocked.is_dir());
        assert!(matches!(editor.view(), DeviceView::EqualizerCurve(_)));
        let entries: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["profiles.toml".to_string()]);
    }

    #[test]
    fn invalid_profiles_file_is_never_overwritten_or_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        let unparseable = "this is = [not toml";
        std::fs::write(&path, unparseable).unwrap();
        let mut editor = eq_editor(&["equalizer"]);
        let warnings = editor.configure_profiles("1038:12ad", &path);
        assert!(!warnings.is_empty(), "{warnings:?}");
        open_custom(&mut editor);

        editor.handle_key(press(KeyCode::F(5)));
        type_profile_name(&mut editor, "Bass");
        editor.handle_key(press(KeyCode::Enter));

        let message = editor.message.as_deref().unwrap();
        assert!(
            message.contains("Could not save profile \"Bass\""),
            "{message}"
        );
        assert!(message.contains("invalid or unreadable"), "{message}");
        assert!(message.contains("left untouched"), "{message}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), unparseable);
        assert_eq!(editor.profile_count(), 0);

        let partial = r#"
[devices."1038:12ad".profiles.Bass]
kind = "custom"
bands = [1.0, 2.0, 3.0]

[devices."1038:12ad".profiles.Broken]
kind = "custom"
bands = []
"#;
        std::fs::write(&path, partial).unwrap();
        let mut editor = eq_editor(&["equalizer"]);
        let warnings = editor.configure_profiles("1038:12ad", &path);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        open_custom(&mut editor);
        assert_eq!(editor.profile_count(), 1);
        editor.handle_key(press(KeyCode::F(6)));
        editor.handle_key(press(KeyCode::Char('d')));
        editor.handle_key(press(KeyCode::Char('y')));

        let message = editor.message.as_deref().unwrap();
        assert!(
            message.contains("Could not delete profile \"Bass\""),
            "{message}"
        );
        assert!(message.contains("invalid or unreadable"), "{message}");
        assert!(message.contains("left untouched"), "{message}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), partial);
        assert_eq!(editor.profile_count(), 1);
    }

    #[test]
    fn empty_existing_profiles_file_is_clean_and_writable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        std::fs::write(&path, "  \n").unwrap();
        let mut editor = eq_editor(&["equalizer"]);
        let warnings = editor.configure_profiles("1038:12ad", &path);
        assert!(warnings.is_empty(), "{warnings:?}");
        open_custom(&mut editor);

        editor.handle_key(press(KeyCode::F(5)));
        type_profile_name(&mut editor, "Bass");
        editor.handle_key(press(KeyCode::Enter));

        assert!(
            editor
                .message
                .as_deref()
                .unwrap()
                .contains("Saved profile \"Bass\""),
            "{:?}",
            editor.message
        );
        let loaded = eq_profiles::load(&path);
        assert!(loaded.writable);
        assert_eq!(loaded.profiles.count_for("1038:12ad"), 1);
    }

    #[test]
    fn f5_and_f6_are_ignored_while_numeric_input_is_active() {
        let dir = tempfile::tempdir().unwrap();
        let (mut editor, _) = open_custom_with_profiles(dir.path(), EqProfiles::default());
        editor.handle_key(press(KeyCode::Enter));
        assert!(matches!(
            editor.view(),
            DeviceView::EqualizerCurve(custom) if custom.is_editing()
        ));

        editor.handle_key(press(KeyCode::F(5)));
        editor.handle_key(press(KeyCode::F(6)));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.is_editing());
        assert!(custom.profile_prompt().is_none());
        assert!(custom.profile_overlay().is_none());

        let mut param = eq_editor(&["parametric equalizer"]);
        param.parametric_equalizer = Some(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]);
        param.configure_profiles("1038:12ad", &dir.path().join("param-profiles.toml"));
        open_parametric(&mut param);
        param.handle_key(press(KeyCode::Tab));
        param.handle_key(press(KeyCode::Enter));
        assert!(matches!(
            param.view(),
            DeviceView::Parametric(editor) if editor.is_editing()
        ));
        param.handle_key(press(KeyCode::F(5)));
        param.handle_key(press(KeyCode::F(6)));
        let DeviceView::Parametric(editor) = param.view() else {
            unreachable!();
        };
        assert!(editor.is_editing());
        assert!(editor.profile_prompt().is_none());
        assert!(editor.profile_overlay().is_none());
    }

    fn saved_profiles(entries: &[(&str, EqProfile)]) -> EqProfiles {
        let mut profiles = EqProfiles::default();
        for (name, profile) in entries {
            profiles.insert("1038:12ad", (*name).to_string(), profile.clone());
        }
        profiles
    }

    #[test]
    fn f6_overlay_loads_custom_profile_dirty_and_undo_reverts_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut profiles = saved_profiles(&[("Bass", EqProfile::Custom(vec![4.0, -2.0, 1.0]))]);
        profiles.insert(
            "f00b:a00c",
            "Other".to_string(),
            EqProfile::Custom(vec![9.0, 9.0, 9.0]),
        );
        let (mut editor, _) = open_custom_with_profiles(dir.path(), profiles);
        editor.handle_key(press(KeyCode::Up));

        editor.handle_key(press(KeyCode::F(6)));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_overlay().is_some());
        assert_eq!(
            editor
                .device_profiles()
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>(),
            vec!["Bass"]
        );
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_overlay().is_none());
        assert_eq!(custom.bands, vec![4.0, -2.0, 1.0]);
        assert!(custom.is_dirty());
        assert_eq!(editor.message.as_deref(), Some("Loaded profile \"Bass\""));

        // Undo steps back through the load and the earlier edit.
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.bands, vec![0.5, 0.0, 0.0]);
        assert!(custom.is_dirty());
        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.bands, vec![0.0, 0.0, 0.0]);
        assert!(!custom.is_dirty());
    }

    #[test]
    fn f6_overlay_loads_parametric_profile_dirty_and_undo_reverts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        let mut profiles = EqProfiles::default();
        profiles.insert(
            "1038:12ad",
            "Vocal".to_string(),
            EqProfile::Parametric(vec![
                band(250, -2.0, 1.0, ParametricKind::LowShelf),
                band(4000, 3.0, 2.0, ParametricKind::Peaking),
            ]),
        );
        eq_profiles::save_to_path(&path, &profiles).unwrap();
        let mut editor = eq_editor(&["parametric equalizer"]);
        editor.parametric_equalizer = Some(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]);
        assert!(editor.configure_profiles("1038:12ad", &path).is_empty());
        open_parametric(&mut editor);

        editor.handle_key(press(KeyCode::F(6)));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert!(param.profile_overlay().is_none());
        assert_eq!(
            param.bands,
            vec![
                band(250, -2.0, 1.0, ParametricKind::LowShelf),
                band(4000, 3.0, 2.0, ParametricKind::Peaking),
            ]
        );
        assert!(param.is_dirty());
        assert_eq!(editor.message.as_deref(), Some("Loaded profile \"Vocal\""));

        editor.handle_key(press(KeyCode::Char('u')));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(
            param.bands,
            vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]
        );
        assert!(!param.is_dirty());
    }

    #[test]
    fn f6_overlay_rejects_incompatible_profiles_with_profile_and_reason() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = saved_profiles(&[
            ("Bass", EqProfile::Custom(vec![1.0, 2.0, 3.0])),
            ("Short", EqProfile::Custom(vec![1.0, 2.0])),
            (
                "Vocal",
                EqProfile::Parametric(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]),
            ),
        ]);
        let (mut editor, _) = open_custom_with_profiles(dir.path(), profiles);
        editor.handle_key(press(KeyCode::F(6)));
        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Enter));

        let message = editor.message.as_deref().unwrap();
        assert!(message.contains("Profile \"Short\""), "{message}");
        assert!(message.contains("needs 3 bands"), "{message}");
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_overlay().is_some());
        assert_eq!(custom.bands, vec![0.0, 0.0, 0.0]);
        assert!(!custom.is_dirty());

        // Navigation clears the stale load error.
        editor.handle_key(press(KeyCode::Up));
        assert_eq!(editor.message, None);
        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Enter));
        let message = editor.message.as_deref().unwrap();
        assert!(message.contains("Profile \"Vocal\""), "{message}");
        assert!(message.contains("parametric"), "{message}");
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_overlay().is_some());
        assert_eq!(custom.bands, vec![0.0, 0.0, 0.0]);

        // Opening and cancelling delete confirmation also clears the message.
        editor.handle_key(press(KeyCode::Char('d')));
        assert_eq!(editor.message, None);
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(
            custom.profile_overlay().unwrap().delete_confirm(),
            Some("Vocal")
        );
        editor.handle_key(press(KeyCode::Char('n')));
        assert_eq!(editor.message, None);
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.profile_overlay().unwrap().delete_confirm(), None);

        editor.handle_key(press(KeyCode::Esc));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_overlay().is_none());
        assert_eq!(editor.message, None);
    }

    #[test]
    fn profile_prompt_and_overlay_ignore_shortcut_modifiers_in_both_editors() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = saved_profiles(&[
            ("Bass", EqProfile::Custom(vec![0.0, 0.0, 0.0])),
            (
                "Vocal",
                EqProfile::Parametric(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]),
            ),
        ]);
        let (mut custom, _) = open_custom_with_profiles(dir.path(), profiles.clone());
        custom.handle_key(press(KeyCode::F(5)));
        custom.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT));
        let DeviceView::EqualizerCurve(editor) = custom.view() else {
            unreachable!();
        };
        assert_eq!(editor.profile_prompt().unwrap().text(), "Profile name: [_]");
        type_profile_name(&mut custom, "Bass");
        custom.handle_key(press(KeyCode::Enter));
        custom.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
        let DeviceView::EqualizerCurve(editor) = custom.view() else {
            unreachable!();
        };
        assert!(matches!(
            editor.profile_prompt(),
            Some(ProfilePrompt::ConfirmOverwrite { name }) if name == "Bass"
        ));
        custom.handle_key(press(KeyCode::Char('n')));
        custom.handle_key(press(KeyCode::F(6)));
        custom.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL));
        let DeviceView::EqualizerCurve(editor) = custom.view() else {
            unreachable!();
        };
        assert!(editor.profile_overlay().is_some());
        assert_eq!(editor.profile_overlay().unwrap().delete_confirm(), None);
        custom.handle_key(press(KeyCode::Char('d')));
        custom.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
        let DeviceView::EqualizerCurve(editor) = custom.view() else {
            unreachable!();
        };
        assert_eq!(
            editor.profile_overlay().unwrap().delete_confirm(),
            Some("Bass")
        );
        assert_eq!(custom.profile_count(), 2);
        custom.handle_key(press(KeyCode::Char('n')));

        let mut par = eq_editor(&["parametric equalizer"]);
        par.parametric_equalizer = Some(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]);
        par.configure_profiles("1038:12ad", &dir.path().join("param-profiles.toml"));
        par.set_profiles("1038:12ad", profiles);
        open_parametric(&mut par);
        par.handle_key(press(KeyCode::F(5)));
        par.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT));
        let DeviceView::Parametric(editor) = par.view() else {
            unreachable!();
        };
        assert_eq!(editor.profile_prompt().unwrap().text(), "Profile name: [_]");
        type_profile_name(&mut par, "Vocal");
        par.handle_key(press(KeyCode::Enter));
        par.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
        let DeviceView::Parametric(editor) = par.view() else {
            unreachable!();
        };
        assert!(matches!(
            editor.profile_prompt(),
            Some(ProfilePrompt::ConfirmOverwrite { name }) if name == "Vocal"
        ));
        par.handle_key(press(KeyCode::Char('n')));
        par.handle_key(press(KeyCode::F(6)));
        par.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL));
        let DeviceView::Parametric(editor) = par.view() else {
            unreachable!();
        };
        assert!(editor.profile_overlay().is_some());
        assert_eq!(editor.profile_overlay().unwrap().delete_confirm(), None);
        par.handle_key(press(KeyCode::Char('d')));
        par.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
        let DeviceView::Parametric(editor) = par.view() else {
            unreachable!();
        };
        assert_eq!(
            editor.profile_overlay().unwrap().delete_confirm(),
            Some("Bass")
        );
        assert_eq!(par.profile_count(), 2);
        par.handle_key(press(KeyCode::Char('n')));
    }

    #[test]
    fn f6_overlay_navigation_wraps_across_device_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = saved_profiles(&[
            ("Alpha", EqProfile::Custom(vec![0.0, 0.0, 0.0])),
            ("Beta", EqProfile::Custom(vec![0.0, 0.0, 0.0])),
            ("Gamma", EqProfile::Custom(vec![0.0, 0.0, 0.0])),
        ]);
        let (mut editor, _) = open_custom_with_profiles(dir.path(), profiles);
        editor.handle_key(press(KeyCode::F(6)));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.profile_overlay().unwrap().selected(), 0);
        editor.handle_key(press(KeyCode::Up));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.profile_overlay().unwrap().selected(), 2);
        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Down));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.profile_overlay().unwrap().selected(), 1);
    }

    #[test]
    fn f6_overlay_delete_requires_confirmation_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        let profiles = saved_profiles(&[
            ("Bass", EqProfile::Custom(vec![1.0, 2.0, 3.0])),
            ("Vocal", EqProfile::Custom(vec![3.0, 2.0, 1.0])),
        ]);
        eq_profiles::save_to_path(&path, &profiles).unwrap();
        let mut editor = eq_editor(&["equalizer"]);
        assert!(editor.configure_profiles("1038:12ad", &path).is_empty());
        open_custom(&mut editor);
        editor.handle_key(press(KeyCode::F(6)));
        editor.handle_key(press(KeyCode::Char('d')));

        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(
            custom.profile_overlay().unwrap().delete_confirm(),
            Some("Bass")
        );
        assert_eq!(eq_profiles::load(&path).profiles.count_for("1038:12ad"), 2);

        editor.handle_key(press(KeyCode::Char('n')));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.profile_overlay().unwrap().delete_confirm(), None);
        assert_eq!(eq_profiles::load(&path).profiles.count_for("1038:12ad"), 2);

        editor.handle_key(press(KeyCode::Char('d')));
        editor.handle_key(press(KeyCode::Char('y')));
        assert_eq!(editor.message.as_deref(), Some("Deleted profile \"Bass\""));
        assert_eq!(editor.profile_count(), 1);
        let eq_profiles::LoadedProfiles {
            profiles: stored,
            warnings,
            writable,
        } = eq_profiles::load(&path);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(writable);
        assert!(stored.get("1038:12ad", "Bass").is_none());
        assert!(stored.get("1038:12ad", "Vocal").is_some());
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_overlay().is_some());
        assert_eq!(custom.profile_overlay().unwrap().selected(), 0);
        editor.handle_key(press(KeyCode::Up));
        assert_eq!(editor.message, None);

        editor.handle_key(press(KeyCode::Char('d')));
        editor.handle_key(press(KeyCode::Enter));
        assert_eq!(editor.profile_count(), 0);
        assert_eq!(eq_profiles::load(&path).profiles.count_for("1038:12ad"), 0);
    }

    #[test]
    fn f6_overlay_delete_write_error_keeps_profile_and_reports() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        let profiles = saved_profiles(&[("Bass", EqProfile::Custom(vec![1.0, 2.0, 3.0]))]);
        eq_profiles::save_to_path(&path, &profiles).unwrap();
        let mut editor = eq_editor(&["equalizer"]);
        assert!(editor.configure_profiles("1038:12ad", &path).is_empty());
        open_custom(&mut editor);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();

        editor.handle_key(press(KeyCode::F(6)));
        editor.handle_key(press(KeyCode::Char('d')));
        editor.handle_key(press(KeyCode::Char('y')));

        let message = editor.message.as_deref().unwrap();
        assert!(
            message.contains("Could not delete profile \"Bass\""),
            "{message}"
        );
        assert_eq!(editor.profile_count(), 1);
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_overlay().is_some());
        assert!(path.is_dir());
    }

    #[test]
    fn parametric_f5_existing_name_requires_confirmation_before_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        let old = band(250, -2.0, 1.0, ParametricKind::LowShelf);
        let old_profile = EqProfile::Parametric(vec![old.clone()]);
        let mut profiles = EqProfiles::default();
        profiles.insert("1038:12ad", "Vocal".to_string(), old_profile.clone());
        eq_profiles::save_to_path(&path, &profiles).unwrap();
        let mut editor = eq_editor(&["parametric equalizer"]);
        editor.parametric_equalizer = Some(vec![
            old.clone(),
            band(4000, 3.0, 2.0, ParametricKind::Peaking),
        ]);
        assert!(editor.configure_profiles("1038:12ad", &path).is_empty());
        open_parametric(&mut editor);

        editor.handle_key(press(KeyCode::F(5)));
        type_profile_name(&mut editor, "Vocal");
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert!(matches!(
            param.profile_prompt(),
            Some(ProfilePrompt::ConfirmOverwrite { name }) if name == "Vocal"
        ));
        editor.handle_key(press(KeyCode::Char('n')));
        assert_eq!(
            eq_profiles::load(&path).profiles.get("1038:12ad", "Vocal"),
            Some(&old_profile)
        );

        editor.handle_key(press(KeyCode::F(5)));
        type_profile_name(&mut editor, "Vocal");
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Char('y')));
        assert_eq!(editor.message.as_deref(), Some("Saved profile \"Vocal\""));
        let expected =
            EqProfile::Parametric(vec![old, band(4000, 3.0, 2.0, ParametricKind::Peaking)]);
        assert_eq!(
            eq_profiles::load(&path).profiles.get("1038:12ad", "Vocal"),
            Some(&expected)
        );
    }

    #[test]
    fn parametric_f6_overlay_rejects_incompatible_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        let mut profiles = EqProfiles::default();
        profiles.insert(
            "1038:12ad",
            "CustomOne".to_string(),
            EqProfile::Custom(vec![0.0, 0.0, 0.0]),
        );
        profiles.insert(
            "1038:12ad",
            "Loud".to_string(),
            EqProfile::Parametric(vec![band(1000, 20.0, 1.0, ParametricKind::Peaking)]),
        );
        profiles.insert(
            "1038:12ad",
            "Vocal".to_string(),
            EqProfile::Parametric(vec![band(250, -2.0, 1.0, ParametricKind::LowShelf)]),
        );
        eq_profiles::save_to_path(&path, &profiles).unwrap();
        let mut editor = eq_editor(&["parametric equalizer"]);
        editor.parametric_equalizer = Some(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]);
        assert!(editor.configure_profiles("1038:12ad", &path).is_empty());
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::F(6)));

        editor.handle_key(press(KeyCode::Enter));
        let message = editor.message.as_deref().unwrap();
        assert!(message.contains("Profile \"CustomOne\""), "{message}");
        assert!(message.contains("saved as custom"), "{message}");
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert!(param.profile_overlay().is_some());
        assert_eq!(
            param.bands,
            vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]
        );

        editor.handle_key(press(KeyCode::Down));
        assert_eq!(editor.message, None);
        editor.handle_key(press(KeyCode::Enter));
        let message = editor.message.as_deref().unwrap();
        assert!(message.contains("Profile \"Loud\""), "{message}");
        assert!(message.contains("gain"), "{message}");

        editor.handle_key(press(KeyCode::Down));
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert!(param.profile_overlay().is_none());
        assert_eq!(
            param.bands,
            vec![band(250, -2.0, 1.0, ParametricKind::LowShelf)]
        );
        assert!(param.is_dirty());
    }

    #[test]
    fn parametric_f6_overlay_delete_requires_confirmation_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        let mut profiles = EqProfiles::default();
        profiles.insert(
            "1038:12ad",
            "A".to_string(),
            EqProfile::Parametric(vec![band(100, 0.0, 1.0, ParametricKind::Peaking)]),
        );
        profiles.insert(
            "1038:12ad",
            "B".to_string(),
            EqProfile::Parametric(vec![band(200, 0.0, 1.0, ParametricKind::Peaking)]),
        );
        eq_profiles::save_to_path(&path, &profiles).unwrap();
        let mut editor = eq_editor(&["parametric equalizer"]);
        editor.parametric_equalizer = Some(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]);
        assert!(editor.configure_profiles("1038:12ad", &path).is_empty());
        open_parametric(&mut editor);
        editor.handle_key(press(KeyCode::F(6)));
        editor.handle_key(press(KeyCode::Char('d')));

        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert_eq!(param.profile_overlay().unwrap().delete_confirm(), Some("A"));
        assert_eq!(eq_profiles::load(&path).profiles.count_for("1038:12ad"), 2);

        editor.handle_key(press(KeyCode::Esc));
        let DeviceView::Parametric(param) = editor.view() else {
            unreachable!();
        };
        assert!(param.profile_overlay().is_some());
        assert_eq!(param.profile_overlay().unwrap().delete_confirm(), None);

        editor.handle_key(press(KeyCode::Char('d')));
        editor.handle_key(press(KeyCode::Char('y')));
        assert_eq!(editor.message.as_deref(), Some("Deleted profile \"A\""));
        assert_eq!(editor.profile_count(), 1);
        let loaded = eq_profiles::load(&path);
        assert!(loaded.writable);
        assert!(loaded.profiles.get("1038:12ad", "A").is_none());
        assert!(loaded.profiles.get("1038:12ad", "B").is_some());

        editor.handle_key(press(KeyCode::Delete));
        editor.handle_key(press(KeyCode::Enter));
        assert_eq!(editor.profile_count(), 0);
        assert_eq!(eq_profiles::load(&path).profiles.count_for("1038:12ad"), 0);
    }

    #[test]
    fn f6_overlay_handles_navigation_keys_with_many_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let mut profiles = EqProfiles::default();
        for index in 1..=12 {
            profiles.insert(
                "1038:12ad",
                format!("P{index:02}"),
                EqProfile::Custom(vec![0.0, 0.0, 0.0]),
            );
        }
        let (mut editor, _) = open_custom_with_profiles(dir.path(), profiles);
        editor.handle_key(press(KeyCode::F(6)));

        let selected = |editor: &DeviceEditor| {
            let DeviceView::EqualizerCurve(custom) = editor.view() else {
                unreachable!();
            };
            custom.profile_overlay().unwrap().selected()
        };
        assert_eq!(selected(&editor), 0);
        editor.handle_key(press(KeyCode::Tab));
        assert_eq!(selected(&editor), 1);
        editor.handle_key(press(KeyCode::BackTab));
        assert_eq!(selected(&editor), 0);
        editor.handle_key(press(KeyCode::Up));
        assert_eq!(selected(&editor), 11);
        editor.handle_key(press(KeyCode::Down));
        assert_eq!(selected(&editor), 0);
        editor.handle_key(press(KeyCode::End));
        assert_eq!(selected(&editor), 11);
        editor.handle_key(press(KeyCode::Home));
        assert_eq!(selected(&editor), 0);
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(selected(&editor), 5);
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(selected(&editor), 10);
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(selected(&editor), 11);
        editor.handle_key(press(KeyCode::PageUp));
        assert_eq!(selected(&editor), 6);

        // Delete opens the selected profile's confirmation; Esc cancels it.
        editor.handle_key(press(KeyCode::Delete));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(
            custom.profile_overlay().unwrap().delete_confirm(),
            Some("P07")
        );
        editor.handle_key(press(KeyCode::Esc));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_overlay().is_some());
        assert_eq!(custom.profile_overlay().unwrap().delete_confirm(), None);
    }

    #[test]
    fn f6_overlay_selection_clamps_after_deleting_the_last_profile() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.toml");
        let profiles = saved_profiles(&[
            ("Alpha", EqProfile::Custom(vec![0.0, 0.0, 0.0])),
            ("Beta", EqProfile::Custom(vec![0.0, 0.0, 0.0])),
            ("Gamma", EqProfile::Custom(vec![0.0, 0.0, 0.0])),
        ]);
        eq_profiles::save_to_path(&path, &profiles).unwrap();
        let mut editor = eq_editor(&["equalizer"]);
        assert!(editor.configure_profiles("1038:12ad", &path).is_empty());
        open_custom(&mut editor);
        editor.handle_key(press(KeyCode::F(6)));
        editor.handle_key(press(KeyCode::End));
        editor.handle_key(press(KeyCode::Char('d')));
        editor.handle_key(press(KeyCode::Char('y')));
        assert_eq!(editor.profile_count(), 2);
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert_eq!(custom.profile_overlay().unwrap().selected(), 1);
        assert!(custom.profile_overlay().unwrap().delete_confirm().is_none());
        editor.handle_key(press(KeyCode::Enter));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            unreachable!();
        };
        assert!(custom.profile_overlay().is_none());
        assert_eq!(editor.message.as_deref(), Some("Loaded profile \"Beta\""));
        assert_eq!(custom.bands, vec![0.0, 0.0, 0.0]);
    }
}
