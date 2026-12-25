use crate::headset::{DeviceId, DeviceSummary};
use crate::input::PAGE_STEP;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
#[derive(Debug, Clone, PartialEq, Eq)]
#[rustfmt::skip]
pub struct DevicePicker { pub entries: Vec<DeviceSummary>, pub selected: usize, pub active: Option<DeviceId>, pub message: Option<String> }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[rustfmt::skip]
pub enum PickerOutcome { Continue, Cancel, Select(DeviceId) }
impl DevicePicker {
    pub fn new(entries: Vec<DeviceSummary>, active: Option<DeviceId>) -> Self {
        let selected = active
            .and_then(|active| {
                entries
                    .iter()
                    .position(|entry| entry.device_id == Some(active))
            })
            .unwrap_or(0);
        Self {
            entries,
            selected,
            active,
            message: None,
        }
    }
    pub fn selected_entry(&self) -> Option<&DeviceSummary> {
        self.entries.get(self.selected)
    }
    fn move_selection(&mut self, step: isize, wrap: bool) {
        let len = self.entries.len();
        let last = len.saturating_sub(1);
        let current = self.selected.min(last) as isize;
        let target = current + step;
        self.selected = if wrap {
            target.rem_euclid(last as isize + 1) as usize
        } else {
            target.clamp(0, last as isize) as usize
        };
    }
    pub fn handle_key(&mut self, key: KeyEvent) -> PickerOutcome {
        if key.kind == KeyEventKind::Release {
            return PickerOutcome::Continue;
        }
        match key.code {
            KeyCode::Up | KeyCode::BackTab => self.move_selection(-1, true),
            KeyCode::Down | KeyCode::Tab => self.move_selection(1, true),
            KeyCode::PageUp => self.move_selection(-(PAGE_STEP as isize), false),
            KeyCode::PageDown => self.move_selection(PAGE_STEP as isize, false),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = self.entries.len().saturating_sub(1),
            KeyCode::Enter => return self.select_entry(),
            KeyCode::Esc => return PickerOutcome::Cancel,
            _ => {}
        }
        PickerOutcome::Continue
    }
    fn select_entry(&mut self) -> PickerOutcome {
        let Some(entry) = self.selected_entry() else {
            return PickerOutcome::Continue;
        };
        let Some(device_id) = entry.device_id else {
            self.message = Some("Device has no USB ID".to_string());
            return PickerOutcome::Continue;
        };
        self.message = None;
        PickerOutcome::Select(device_id)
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
    fn new_selects_the_active_entry_when_it_is_not_first() {
        let active = DeviceId::new(0x1038, 0x12ad);
        let picker = DevicePicker::new(
            vec![
                summary(Some(DeviceId::new(0xf00b, 0xa00c)), "Test Device"),
                summary(Some(active), "Arctis"),
            ],
            Some(active),
        );

        assert_eq!(picker.selected, 1);
        assert_eq!(
            picker.selected_entry().map(|entry| entry.product.as_str()),
            Some("Arctis")
        );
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
