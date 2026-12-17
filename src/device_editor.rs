//! In-TUI device controls modal.
//!
//! The modal shows only the controls and readings the connected device
//! supports. Lights are writable; microphone status and chatmix are read-only.

use crate::app::UiState;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};

/// One available row in the device controls modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceRow {
    Lights,
    Mic,
    MicAttached,
    Chatmix,
}

/// What the event loop should do after the device modal handled a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceOutcome {
    Continue,
    Close,
    /// The user asked to write this lights state to the device.
    SetLights(bool),
}

/// State of the device controls modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceEditor {
    pub device_name: String,
    pub capabilities: Vec<String>,
    pub mic_muted: Option<bool>,
    pub mic_attached: Option<bool>,
    pub chatmix: Option<u8>,
    pub lights_on: bool,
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
        chatmix: Option<u8>,
        lights_on: bool,
    ) -> Self {
        Self {
            device_name: device_name.into(),
            capabilities,
            mic_muted,
            mic_attached,
            chatmix,
            lights_on,
            selected: 0,
            message: None,
        }
    }

    /// Build a modal from the current UI state.
    pub fn from_state(state: &UiState) -> Self {
        Self::new(
            state.device_name.clone(),
            state.capabilities.clone(),
            state.mic_muted,
            state.mic_attached,
            state.chatmix,
            state.lights_on,
        )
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

        if self.mic_muted.is_some() || self.has_capability("microphone mute status") {
            rows.push(DeviceRow::Mic);
        }

        if self.mic_attached.is_some() || self.has_capability("microphone attachment status") {
            rows.push(DeviceRow::MicAttached);
        }

        if self.chatmix.is_some() {
            rows.push(DeviceRow::Chatmix);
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

        let total = self.rows().len();

        match key.code {
            KeyCode::Up | KeyCode::BackTab => {
                self.previous(total);
                DeviceOutcome::Continue
            }
            KeyCode::Down | KeyCode::Tab => {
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
            KeyCode::Enter | KeyCode::Char(' ') => self.activate(),
            _ => DeviceOutcome::Continue,
        }
    }

    fn activate(&mut self) -> DeviceOutcome {
        match self.selected_row() {
            Some(DeviceRow::Lights) => DeviceOutcome::SetLights(!self.lights_on),
            Some(DeviceRow::Mic | DeviceRow::MicAttached | DeviceRow::Chatmix) | None => {
                DeviceOutcome::Continue
            }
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
        DeviceEditor::new("Test Device", Vec::new(), None, None, None, false)
    }

    fn full_editor() -> DeviceEditor {
        DeviceEditor::new(
            "Test Device",
            vec![
                "lights".to_string(),
                "microphone mute status".to_string(),
                "microphone attachment status".to_string(),
                "chatmix".to_string(),
            ],
            Some(false),
            Some(true),
            Some(64),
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
        let editor = DeviceEditor::new(
            "Device",
            vec!["lights".to_string()],
            None,
            None,
            None,
            false,
        );

        assert_eq!(editor.rows(), vec![DeviceRow::Lights]);
    }

    #[test]
    fn mic_rows_depend_on_readings_or_capabilities() {
        let with_reads =
            DeviceEditor::new("Device", Vec::new(), Some(true), Some(false), None, false);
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
            None,
            false,
        );
        assert_eq!(
            with_caps.rows(),
            vec![DeviceRow::Mic, DeviceRow::MicAttached]
        );
    }

    #[test]
    fn chatmix_row_depends_on_the_read() {
        let editor = DeviceEditor::new(
            "Device",
            vec!["chatmix".to_string()],
            None,
            None,
            None,
            false,
        );
        assert!(editor.rows().is_empty());

        let editor = DeviceEditor::new("Device", Vec::new(), None, None, Some(64), false);
        assert_eq!(editor.rows(), vec![DeviceRow::Chatmix]);
    }

    #[test]
    fn full_device_lists_all_rows_in_order() {
        assert_eq!(
            full_editor().rows(),
            vec![
                DeviceRow::Lights,
                DeviceRow::Mic,
                DeviceRow::MicAttached,
                DeviceRow::Chatmix,
            ]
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
        assert_eq!(editor.selected_row(), Some(DeviceRow::Chatmix));

        editor.handle_key(press(KeyCode::Home));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Lights));

        editor.handle_key(press(KeyCode::End));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Chatmix));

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
        editor.handle_key(press(KeyCode::Down));
        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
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
        vec![
            DeviceRow::Lights,
            DeviceRow::Mic,
            DeviceRow::MicAttached,
            DeviceRow::Chatmix,
        ]
    }
}
