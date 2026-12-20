//! In-TUI device controls modal.
//!
//! The modal shows only the controls and readings the connected device
//! supports. Lights, volume, ANC, equalizer presets and microphone controls
//! are writable; microphone status is read-only. Chatmix is read-only and not
//! shown here.

use crate::app::{
    DEFAULT_MIC_MUTE_LED_BRIGHTNESS, DEFAULT_MIC_VOLUME, DEFAULT_VOLUME, MIC_MUTE_LED_MAX,
    MIC_VOLUME_MAX, UiState,
};
use crate::headset::{AncMode, NoiseFilter, SIDETONE_MAX};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};

/// One available row in the device controls modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceRow {
    Lights,
    Volume,
    Anc,
    EqualizerPreset,
    MicVolume,
    NoiseFilter,
    RotateToMute,
    MicMuteLedBrightness,
    Mic,
    MicAttached,
}

impl DeviceRow {
    fn numeric_label(self) -> Option<&'static str> {
        match self {
            DeviceRow::Volume => Some("Volume"),
            DeviceRow::MicVolume => Some("Mic volume"),
            _ => None,
        }
    }

    fn numeric_max(self) -> Option<u8> {
        match self {
            DeviceRow::Volume => Some(SIDETONE_MAX),
            DeviceRow::MicVolume => Some(MIC_VOLUME_MAX),
            _ => None,
        }
    }
}

/// What the event loop should do after the device modal handled a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceOutcome {
    Continue,
    Close,
    /// The user asked to write this lights state to the device.
    SetLights(bool),
    /// The user asked to write this volume level to the device.
    SetVolume(u8),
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

/// State of the device controls modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceEditor {
    pub device_name: String,
    pub capabilities: Vec<String>,
    pub mic_muted: Option<bool>,
    pub mic_attached: Option<bool>,
    pub lights_on: bool,
    /// Volume displayed in the modal (status read wins over the local cache).
    pub volume: u8,
    /// Volume read reported by the device, when available.
    pub volume_reported: Option<u8>,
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
    numeric_edit: Option<NumericEdit>,
    selected: usize,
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
            volume: DEFAULT_VOLUME,
            volume_reported: None,
            anc_mode: AncMode::default(),
            equalizer_presets: Vec::new(),
            equalizer_presets_count: None,
            equalizer_preset: 0,
            mic_volume: DEFAULT_MIC_VOLUME,
            noise_filter: NoiseFilter::default(),
            rotate_to_mute: false,
            mic_mute_led_brightness: DEFAULT_MIC_MUTE_LED_BRIGHTNESS,
            numeric_edit: None,
            selected: 0,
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
        editor.anc_mode = state.current_anc();
        editor.equalizer_presets = state.equalizer_presets.clone();
        editor.equalizer_presets_count = state.equalizer_presets_count;
        editor.equalizer_preset = state.device_state.equalizer_preset.unwrap_or(0);
        editor.mic_volume = state.current_mic_volume();
        editor.noise_filter = state.current_noise_filter();
        editor.rotate_to_mute = state.current_rotate_to_mute();
        editor.mic_mute_led_brightness = state.current_mic_mute_led_brightness();
        editor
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

        if self.has_capability("headset volume") || self.volume_reported.is_some() {
            rows.push(DeviceRow::Volume);
        }

        if self.has_capability("anc") {
            rows.push(DeviceRow::Anc);
        }

        if self.has_capability("equalizer preset") {
            rows.push(DeviceRow::EqualizerPreset);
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

    /// Row whose numeric value is currently being typed, if any.
    pub fn numeric_edit_row(&self) -> Option<DeviceRow> {
        self.numeric_edit.as_ref().map(|edit| edit.row)
    }

    fn edit_buffer(&self, row: DeviceRow) -> &str {
        self.numeric_edit
            .as_ref()
            .filter(|edit| edit.row == row)
            .map(|edit| edit.buffer.as_str())
            .unwrap_or("")
    }

    /// Whether the volume value is currently being typed.
    pub fn is_editing_volume(&self) -> bool {
        self.numeric_edit_row() == Some(DeviceRow::Volume)
    }

    /// Current volume edit buffer.
    pub fn volume_buffer(&self) -> &str {
        self.edit_buffer(DeviceRow::Volume)
    }

    /// Whether the microphone volume value is currently being typed.
    pub fn is_editing_mic_volume(&self) -> bool {
        self.numeric_edit_row() == Some(DeviceRow::MicVolume)
    }

    /// Current microphone volume edit buffer.
    pub fn mic_volume_buffer(&self) -> &str {
        self.edit_buffer(DeviceRow::MicVolume)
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

    /// Apply one key press to the device modal.
    pub fn handle_key(&mut self, key: KeyEvent) -> DeviceOutcome {
        if key.kind == KeyEventKind::Release {
            return DeviceOutcome::Continue;
        }

        if self.numeric_edit.is_some() {
            return self.handle_numeric_edit(key);
        }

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

    fn activate(&mut self) -> DeviceOutcome {
        match self.selected_row() {
            Some(DeviceRow::Lights) => DeviceOutcome::SetLights(!self.lights_on),
            Some(DeviceRow::Volume) => {
                self.begin_numeric_edit(DeviceRow::Volume);
                DeviceOutcome::Continue
            }
            Some(DeviceRow::Anc) => self.next_anc(),
            Some(DeviceRow::EqualizerPreset) => self.next_equalizer_preset(),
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
            Some(DeviceRow::Mic | DeviceRow::MicAttached) | None => DeviceOutcome::Continue,
        }
    }

    fn activate_space(&mut self) -> DeviceOutcome {
        match self.selected_row() {
            Some(
                DeviceRow::Lights
                | DeviceRow::Anc
                | DeviceRow::EqualizerPreset
                | DeviceRow::NoiseFilter
                | DeviceRow::RotateToMute
                | DeviceRow::MicMuteLedBrightness,
            ) => self.activate(),
            Some(
                DeviceRow::Volume | DeviceRow::MicVolume | DeviceRow::Mic | DeviceRow::MicAttached,
            )
            | None => DeviceOutcome::Continue,
        }
    }

    fn next_anc(&mut self) -> DeviceOutcome {
        let next = self.anc_mode.next();
        self.message = None;
        DeviceOutcome::SetAnc(next)
    }

    fn next_equalizer_preset(&mut self) -> DeviceOutcome {
        let count = self.equalizer_preset_count();
        let current = self.equalizer_preset_index();
        let next = (current + 1) % count;

        if next == current {
            DeviceOutcome::Continue
        } else {
            self.message = None;
            DeviceOutcome::SetEqualizerPreset(next as u8)
        }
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

    fn numeric_value(&self, row: DeviceRow) -> Option<u8> {
        match row {
            DeviceRow::Volume => Some(self.volume),
            DeviceRow::MicVolume => Some(self.mic_volume),
            _ => None,
        }
    }

    fn numeric_outcome(row: DeviceRow, value: u8) -> DeviceOutcome {
        match row {
            DeviceRow::Volume => DeviceOutcome::SetVolume(value),
            DeviceRow::MicVolume => DeviceOutcome::SetMicVolume(value),
            _ => DeviceOutcome::Continue,
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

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
            DeviceOutcome::SetAnc(mode) => editor.anc_mode = mode,
            DeviceOutcome::SetEqualizerPreset(index) => editor.equalizer_preset = index,
            DeviceOutcome::SetMicVolume(level) => editor.mic_volume = level,
            DeviceOutcome::SetNoiseFilter(filter) => editor.noise_filter = filter,
            DeviceOutcome::SetRotateToMute(on) => editor.rotate_to_mute = on,
            DeviceOutcome::SetMicMuteLedBrightness(brightness) => {
                editor.mic_mute_led_brightness = brightness;
            }
            DeviceOutcome::Continue | DeviceOutcome::Close => {}
        }
    }

    fn all_controls_editor() -> DeviceEditor {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![
                "lights".to_string(),
                "headset volume".to_string(),
                "anc".to_string(),
                "equalizer preset".to_string(),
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
            ("equalizer preset", DeviceRow::EqualizerPreset),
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
                DeviceRow::Volume,
                DeviceRow::Anc,
                DeviceRow::EqualizerPreset,
                DeviceRow::Mic,
                DeviceRow::MicAttached,
            ]
        );
    }

    #[test]
    fn enter_starts_volume_digit_edit_and_commits_a_new_level() {
        let mut editor = all_controls_editor();
        editor.handle_key(press(KeyCode::Down));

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
        editor.handle_key(press(KeyCode::Down));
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
        editor.handle_key(press(KeyCode::Down));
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
        editor.handle_key(press(KeyCode::Down));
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
        editor.handle_key(press(KeyCode::Down));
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
        editor.handle_key(press(KeyCode::Down));

        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::Continue
        );
        assert!(!editor.is_editing_volume());
    }

    #[test]
    fn arrows_on_volume_row_navigate_instead_of_changing_volume() {
        let mut editor = all_controls_editor();
        editor.handle_key(press(KeyCode::Down));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Volume));
        let before = editor.volume;

        for (key, expected_row) in [
            (KeyCode::Down, Some(DeviceRow::Anc)),
            (KeyCode::Up, Some(DeviceRow::Volume)),
            (KeyCode::Up, Some(DeviceRow::Lights)),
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
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Tab));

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
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Tab));

        assert_eq!(
            editor.handle_key(press(KeyCode::Char(' '))),
            DeviceOutcome::SetAnc(AncMode::NoiseCancelling)
        );
    }

    #[test]
    fn enter_cycles_equalizer_presets_and_wraps_around() {
        let mut editor = all_controls_editor();
        editor.equalizer_preset = 3;
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Tab));
        editor.handle_key(press(KeyCode::Tab));

        assert_eq!(editor.selected_row(), Some(DeviceRow::EqualizerPreset));
        assert_eq!(editor.equalizer_preset_label(), "v-shape (4/4)");

        let outcome = editor.handle_key(press(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetEqualizerPreset(0));
        apply_outcome(&mut editor, outcome);
        assert_eq!(editor.equalizer_preset_label(), "flat (1/4)");

        let outcome = editor.handle_key(press(KeyCode::Enter));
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

        assert_eq!(editor.rows(), vec![DeviceRow::EqualizerPreset]);
        assert_eq!(editor.equalizer_preset_label(), "Preset 1 (1/4)");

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
                "anc".to_string(),
                "equalizer preset".to_string(),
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
                DeviceRow::Anc,
                DeviceRow::EqualizerPreset,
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
}
