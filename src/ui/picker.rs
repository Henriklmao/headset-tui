use crate::app::UiState;
use crate::device_picker::DevicePicker;
use ratatui::{
    Frame,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::modal::{ModalFrame, ScrollWindow, push_wrapped, wrap_message};

/// Draw the headset picker modal centered over the main screen.
pub(super) fn draw_device_picker(f: &mut Frame, state: &UiState, picker: &DevicePicker) {
    let area = f.area();
    let content_rows = picker.entries.len().max(1);
    let message = picker.message.as_ref().or(state.last_error.as_ref());
    let estimated_inner_width = usize::from(area.width.saturating_sub(4).min(78).saturating_sub(2));
    let hint = "↑/↓/Tab select • PgUp/PgDn page • Enter select";
    let message_rows = message
        .map(|message| wrap_message(message, estimated_inner_width).len())
        .unwrap_or(0);
    let footer_rows = wrap_message(hint, estimated_inner_width).len()
        + wrap_message("Esc close", estimated_inner_width).len();
    let desired_height = (content_rows as u16)
        .saturating_add(message_rows as u16)
        .saturating_add(footer_rows as u16)
        .saturating_add(5)
        .min(area.height.saturating_sub(2));
    let modal = ModalFrame::new(area, 78, desired_height, " Select headset ");
    let inner = modal.render(f);
    let inner_width = usize::from(inner.width);

    let message_lines = message
        .map(|message| wrap_message(message, inner_width))
        .unwrap_or_default();
    let hint_style = Style::default().fg(Color::DarkGray);
    let reserved = message_lines.len()
        + wrap_message(hint, inner_width).len()
        + wrap_message("Esc close", inner_width).len();
    let list_height = usize::from(inner.height).saturating_sub(reserved);
    let total = picker.entries.len();
    let selected = if total == 0 {
        0
    } else {
        picker.selected.min(total - 1)
    };
    let scroll = ScrollWindow::new(total, selected, list_height);

    let mut lines = Vec::new();
    let indicator_style = Style::default().fg(Color::DarkGray);

    if let Some(indicator) = scroll.up_indicator(indicator_style) {
        lines.push(indicator);
    }

    if picker.entries.is_empty() {
        lines.push(Line::from("No supported headset found"));
    } else {
        for (index, entry) in picker
            .entries
            .iter()
            .enumerate()
            .skip(scroll.start)
            .take(scroll.end - scroll.start)
        {
            let is_selected = index == selected;
            let line_style = if is_selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };

            let is_active = picker.active.is_some() && entry.device_id == picker.active;
            let mut text = format!(
                "{} {}",
                if is_active { "*" } else { " " },
                if entry.product.is_empty() {
                    "Unknown device"
                } else {
                    entry.product.as_str()
                }
            );
            if !entry.vendor.is_empty() {
                text.push_str(&format!(" — {}", entry.vendor));
            }
            match entry.device_id {
                Some(device_id) => text.push_str(&format!(" [{device_id}]")),
                None => text.push_str(" [no USB ID]"),
            }
            if let Some(level) = entry.battery_level
                && level >= 0
            {
                text.push_str(&format!(" {level}%"));
                if let Some(battery_state) = entry.battery_state {
                    text.push(' ');
                    text.push_str(battery_state.label());
                }
            }
            if state.mode.is_test()
                && (entry.vendor == "HeadsetControl" || entry.product == "Test Device")
            {
                text.push_str(" [mock]");
            }

            let padded = format!("{text:<width$}", width = inner.width as usize);
            lines.push(Line::from(Span::styled(padded, line_style)));
        }
    }

    if let Some(indicator) = scroll.down_indicator(indicator_style) {
        lines.push(indicator);
    }

    for message in &message_lines {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(Color::Red),
        )));
    }

    push_wrapped(&mut lines, hint, inner_width, hint_style);
    push_wrapped(&mut lines, "Esc close", inner_width, hint_style);

    f.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Mode;
    use crate::headset::{BatteryState, DeviceId, DeviceSummary};
    use crate::ui::tests::{
        HEIGHT, LONG_ERROR, WIDTH, assert_wrapped_text, compact_text, render_with_picker, state,
        summary,
    };
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    #[test]
    fn picker_renders_active_marker_details_and_battery() {
        let mut state = state();
        state.battery = Some(42);
        let picker = DevicePicker::new(
            vec![
                summary(
                    Some(DeviceId::new(0xf00b, 0xa00c)),
                    "Test Device",
                    "HeadsetControl",
                    Some(42),
                    Some(BatteryState::Medium),
                ),
                summary(
                    Some(DeviceId::new(0x1038, 0x12ad)),
                    "Arctis",
                    "SteelSeries",
                    Some(80),
                    Some(BatteryState::Good),
                ),
            ],
            Some(DeviceId::new(0xf00b, 0xa00c)),
        );

        let rendered = render_with_picker(&state, &picker, WIDTH, HEIGHT);

        for expected in [
            "Select headset",
            "* Test Device",
            "HeadsetControl",
            "[f00b:a00c]",
            "42% Medium",
            "Arctis",
            "SteelSeries",
            "[1038:12ad]",
            "80% Good",
            "Enter select",
            "Esc close",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("[mock]"));
    }

    #[test]
    fn picker_marks_the_mock_device_in_test_mode() {
        let mut state = state();
        state.mode = Mode::Test;
        let picker = DevicePicker::new(
            vec![
                summary(
                    Some(DeviceId::new(0xf00b, 0xa00c)),
                    "Test Device",
                    "HeadsetControl",
                    Some(42),
                    Some(BatteryState::Medium),
                ),
                summary(
                    Some(DeviceId::new(0x1b1c, 0x0a4f)),
                    "CORSAIR HS70",
                    "Corsair",
                    None,
                    None,
                ),
            ],
            Some(DeviceId::new(0xf00b, 0xa00c)),
        );

        let rendered = render_with_picker(&state, &picker, WIDTH, HEIGHT);

        assert!(rendered.contains("Test Device"));
        let mock_line = rendered
            .lines()
            .find(|line| line.contains("f00b:a00c"))
            .unwrap_or_default();
        assert!(mock_line.contains("Test Device"), "{rendered}");
        assert!(mock_line.contains("[mock]"), "{rendered}");
        let corsair_line = rendered
            .lines()
            .find(|line| line.contains("CORSAIR HS70"))
            .unwrap_or_default();
        assert!(!corsair_line.contains("[mock]"), "{rendered}");
    }

    #[test]
    fn picker_handles_missing_id_and_battery() {
        let state = state();
        let picker =
            DevicePicker::new(vec![summary(None, "Mystery Headset", "", None, None)], None);

        let rendered = render_with_picker(&state, &picker, WIDTH, HEIGHT);

        assert!(rendered.contains("Mystery Headset"));
        assert!(rendered.contains("[no USB ID]"));
        let row = rendered
            .lines()
            .find(|line| line.contains("Mystery Headset"))
            .unwrap_or_default();
        assert!(!row.contains('%'), "{rendered}");
        assert!(!rendered.contains("* Mystery"));
    }

    #[test]
    fn picker_shows_empty_list_and_message() {
        let mut state = state();
        state.mode = Mode::Normal;
        let mut picker = DevicePicker::new(Vec::new(), None);
        let rendered = render_with_picker(&state, &picker, WIDTH, HEIGHT);
        assert!(rendered.contains("No supported headset found"));
        assert!(rendered.contains("Esc close"));

        picker.message = Some("headsetcontrol failed".to_string());
        let rendered = render_with_picker(&state, &picker, WIDTH, HEIGHT);
        assert!(rendered.contains("headsetcontrol failed"));
        assert!(rendered.contains("No supported headset found"));
    }

    #[test]
    fn picker_renders_and_scrolls_in_a_small_terminal() {
        let state = state();
        let entries: Vec<DeviceSummary> = (1..=15)
            .map(|index| {
                summary(
                    Some(DeviceId::new(0x1000 + index as u16, 0x2000)),
                    &format!("Device {index:02}"),
                    "Vendor",
                    Some(50),
                    Some(BatteryState::Medium),
                )
            })
            .collect();
        let mut picker = DevicePicker::new(entries, Some(DeviceId::new(0x1001, 0x2000)));
        picker.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));

        let rendered = render_with_picker(&state, &picker, 40, 16);

        assert!(rendered.contains("Select headset"));
        assert!(rendered.contains("Device 15"));
        assert!(rendered.contains("▲ "));
        assert!(rendered.contains("Esc close"));
        assert!(!rendered.contains("Device 01"));
        assert_eq!(rendered.lines().count(), 16);
    }

    #[test]
    fn picker_page_keys_move_selection_and_update_compact_indicators() {
        let state = state();
        let entries: Vec<DeviceSummary> = (1..=15)
            .map(|index| {
                summary(
                    Some(DeviceId::new(0x1000 + index as u16, 0x2000)),
                    &format!("Device {index:02}"),
                    "Vendor",
                    Some(50),
                    Some(BatteryState::Medium),
                )
            })
            .collect();
        let mut picker = DevicePicker::new(entries, None);

        let rendered = render_with_picker(&state, &picker, 40, 16);
        assert!(rendered.contains("▼ "), "{rendered}");
        assert!(!rendered.contains("▲ "), "{rendered}");
        assert!(!rendered.contains("more down"), "{rendered}");

        picker.handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
        picker.handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
        assert_eq!(picker.selected, 10);
        let rendered = render_with_picker(&state, &picker, 40, 16);
        assert!(rendered.contains("▲ 4"), "{rendered}");
        assert!(rendered.contains("▼ 4"), "{rendered}");
        assert!(!rendered.contains("more up"), "{rendered}");

        picker.handle_key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
        picker.handle_key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
        assert_eq!(picker.selected, 0);
        let rendered = render_with_picker(&state, &picker, 40, 16);
        assert!(rendered.contains("▼ "), "{rendered}");
        assert!(!rendered.contains("▲ "), "{rendered}");
    }

    #[test]
    fn picker_wraps_long_messages() {
        let state = state();
        let mut picker =
            DevicePicker::new(vec![summary(None, "Mystery Headset", "", None, None)], None);
        picker.message = Some(LONG_ERROR.to_string());

        let rendered = render_with_picker(&state, &picker, WIDTH, HEIGHT);

        assert_wrapped_text(&rendered, LONG_ERROR);
        assert!(rendered.contains("Esc close"), "{rendered}");
    }

    #[test]
    fn picker_keeps_entry_and_footer_visible_with_long_error_at_narrow_heights() {
        for (width, height) in [(40, 24), (50, 24)] {
            let state = state();
            let mut picker =
                DevicePicker::new(vec![summary(None, "Mystery Headset", "", None, None)], None);
            picker.message = Some(LONG_ERROR.to_string());

            let rendered = render_with_picker(&state, &picker, width, height);
            let context = format!("{width}x{height}:\n{rendered}");

            assert!(rendered.contains("Mystery Headset"), "{context}");
            assert!(rendered.contains("Esc close"), "{context}");
            assert!(
                compact_text(&rendered).contains(&compact_text(
                    "↑/↓/Tab select • PgUp/PgDn page • Enter select"
                )),
                "{context}"
            );
            assert_wrapped_text(&rendered, LONG_ERROR);
        }
    }
}
