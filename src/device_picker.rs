//! Headset picker modal for switching between connected devices.
//!
//! The picker owns the keyboard while open and only reports a device selection
//! to the event loop; configuration and headset handle updates happen there.

use crate::headset::{DeviceId, DeviceSummary};
use crate::input::PAGE_STEP;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};

/// State of the headset picker modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevicePicker {
    pub entries: Vec<DeviceSummary>,
    pub selected: usize,
    pub active: Option<DeviceId>,
    pub message: Option<String>,
}

/// What the event loop should do after the picker handled a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerOutcome {
    Continue,
    Cancel,
    Select(DeviceId),
}

impl DevicePicker {
    pub fn new(entries: Vec<DeviceSummary>, active: Option<DeviceId>) -> Self {
        Self {
            entries,
            selected: 0,
            active,
            message: None,
        }
    }

    /// The currently highlighted entry, if the list is not empty.
    pub fn selected_entry(&self) -> Option<&DeviceSummary> {
        self.entries.get(self.selected)
    }

    fn next(&mut self) {
        if self.entries.is_empty() {
            self.selected = 0;
            return;
        }

        let current = self.selected.min(self.entries.len() - 1);
        self.selected = (current + 1) % self.entries.len();
    }

    fn previous(&mut self) {
        if self.entries.is_empty() {
            self.selected = 0;
            return;
        }

        let current = self.selected.min(self.entries.len() - 1);
        self.selected = (current + self.entries.len() - 1) % self.entries.len();
    }

    fn page_down(&mut self) {
        if self.entries.is_empty() {
            self.selected = 0;
            return;
        }

        let current = self.selected.min(self.entries.len() - 1);
        self.selected = (current + PAGE_STEP).min(self.entries.len() - 1);
    }

    fn page_up(&mut self) {
        if self.entries.is_empty() {
            self.selected = 0;
            return;
        }

        let current = self.selected.min(self.entries.len() - 1);
        self.selected = current.saturating_sub(PAGE_STEP);
    }

    /// Apply one key press to the picker.
    pub fn handle_key(&mut self, key: KeyEvent) -> PickerOutcome {
        if key.kind == KeyEventKind::Release {
            return PickerOutcome::Continue;
        }

        match key.code {
            KeyCode::Up | KeyCode::BackTab => {
                self.previous();
                PickerOutcome::Continue
            }
            KeyCode::Down | KeyCode::Tab => {
                self.next();
                PickerOutcome::Continue
            }
            KeyCode::PageUp => {
                self.page_up();
                PickerOutcome::Continue
            }
            KeyCode::PageDown => {
                self.page_down();
                PickerOutcome::Continue
            }
            KeyCode::Home => {
                self.selected = 0;
                PickerOutcome::Continue
            }
            KeyCode::End => {
                self.selected = self.entries.len().saturating_sub(1);
                PickerOutcome::Continue
            }
            KeyCode::Enter => match self.selected_entry() {
                Some(entry) => match entry.device_id {
                    Some(device_id) => {
                        self.message = None;
                        PickerOutcome::Select(device_id)
                    }
                    None => {
                        self.message = Some("Device has no USB ID".to_string());
                        PickerOutcome::Continue
                    }
                },
                None => PickerOutcome::Continue,
            },
            KeyCode::Esc => PickerOutcome::Cancel,
            _ => PickerOutcome::Continue,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::headset::BatteryState;
    use crossterm::event::{KeyEventState, KeyModifiers};

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn release(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
            state: KeyEventState::NONE,
        }
    }

    fn summary(device_id: Option<DeviceId>, product: &str) -> DeviceSummary {
        DeviceSummary {
            device_id,
            product: product.to_string(),
            vendor: "Vendor".to_string(),
            status: "success".to_string(),
            battery_level: Some(42),
            battery_state: Some(BatteryState::Medium),
        }
    }

    fn picker() -> DevicePicker {
        DevicePicker::new(
            vec![
                summary(Some(DeviceId::new(0xf00b, 0xa00c)), "Test Device"),
                summary(Some(DeviceId::new(0x1038, 0x12ad)), "Arctis"),
                summary(None, "Mystery Headset"),
            ],
            Some(DeviceId::new(0xf00b, 0xa00c)),
        )
    }

    #[test]
    fn new_starts_at_the_first_entry_and_keeps_the_active_id() {
        let picker = picker();

        assert_eq!(picker.selected, 0);
        assert_eq!(picker.active, Some(DeviceId::new(0xf00b, 0xa00c)));
        assert_eq!(
            picker.selected_entry().map(|entry| entry.product.as_str()),
            Some("Test Device")
        );
        assert_eq!(picker.message, None);
    }

    #[test]
    fn navigation_wraps_and_supports_tab_home_end() {
        let mut picker = picker();

        assert_eq!(
            picker.handle_key(press(KeyCode::Down)),
            PickerOutcome::Continue
        );
        assert_eq!(picker.selected, 1);

        picker.handle_key(press(KeyCode::Tab));
        assert_eq!(picker.selected, 2);

        picker.handle_key(press(KeyCode::Down));
        assert_eq!(picker.selected, 0);

        picker.handle_key(press(KeyCode::Up));
        assert_eq!(picker.selected, 2);

        picker.handle_key(press(KeyCode::BackTab));
        assert_eq!(picker.selected, 1);

        picker.handle_key(press(KeyCode::End));
        assert_eq!(picker.selected, 2);

        picker.handle_key(press(KeyCode::Home));
        assert_eq!(picker.selected, 0);
    }

    #[test]
    fn page_keys_move_by_a_fixed_step_and_clamp_without_wrapping() {
        let entries = (1..=12)
            .map(|index| {
                summary(
                    Some(DeviceId::new(index, 0x2000)),
                    &format!("Device {index}"),
                )
            })
            .collect();
        let mut picker = DevicePicker::new(entries, None);

        picker.handle_key(press(KeyCode::PageDown));
        assert_eq!(picker.selected, PAGE_STEP);
        picker.handle_key(press(KeyCode::PageDown));
        assert_eq!(picker.selected, PAGE_STEP * 2);
        for _ in 0..10 {
            picker.handle_key(press(KeyCode::PageDown));
        }
        assert_eq!(picker.selected, 11);

        picker.handle_key(press(KeyCode::PageUp));
        assert_eq!(picker.selected, 6);
        for _ in 0..10 {
            picker.handle_key(press(KeyCode::PageUp));
        }
        assert_eq!(picker.selected, 0);
    }

    #[test]
    fn navigation_on_an_empty_list_is_safe() {
        let mut picker = DevicePicker::new(Vec::new(), None);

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
            assert_eq!(picker.handle_key(press(code)), PickerOutcome::Continue);
            assert_eq!(picker.selected, 0);
        }
        assert_eq!(picker.selected_entry(), None);
        assert_eq!(
            picker.handle_key(press(KeyCode::Enter)),
            PickerOutcome::Continue
        );
        assert_eq!(picker.message, None);
    }

    #[test]
    fn enter_selects_the_highlighted_device() {
        let mut picker = picker();
        picker.handle_key(press(KeyCode::Down));

        assert_eq!(
            picker.handle_key(press(KeyCode::Enter)),
            PickerOutcome::Select(DeviceId::new(0x1038, 0x12ad))
        );
    }

    #[test]
    fn enter_without_a_usb_id_sets_a_message_and_continues() {
        let mut picker = picker();
        picker.handle_key(press(KeyCode::End));

        assert_eq!(
            picker.handle_key(press(KeyCode::Enter)),
            PickerOutcome::Continue
        );
        assert_eq!(picker.message.as_deref(), Some("Device has no USB ID"));
    }

    #[test]
    fn escape_cancels_the_picker() {
        let mut picker = picker();

        assert_eq!(
            picker.handle_key(press(KeyCode::Esc)),
            PickerOutcome::Cancel
        );
    }

    #[test]
    fn release_events_are_ignored() {
        for code in [
            KeyCode::Down,
            KeyCode::Up,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::Enter,
            KeyCode::Esc,
        ] {
            let mut picker = picker();
            let before = picker.clone();

            let outcome = picker.handle_key(release(code));

            assert_eq!(outcome, PickerOutcome::Continue, "{code:?}");
            assert_eq!(picker, before, "{code:?}");
        }
    }

    #[test]
    fn unrelated_keys_do_nothing() {
        let mut picker = picker();
        let before = picker.clone();

        for code in [KeyCode::Char('x'), KeyCode::Left, KeyCode::Right] {
            assert_eq!(picker.handle_key(press(code)), PickerOutcome::Continue);
            assert_eq!(picker, before);
        }
    }
}
