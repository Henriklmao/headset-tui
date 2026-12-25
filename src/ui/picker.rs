use super::Theme;
use super::footer::FooterHint;
use super::modal::{ModalFrame, ScrollWindow, wrap_message};
use crate::app::UiState;
use crate::device_picker::DevicePicker;
use crate::headset::DeviceSummary;
use ratatui::Frame;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
#[rustfmt::skip]
macro_rules! match_map { ($value:expr; $($pat:pat $(if $guard:expr)? => $val:expr),+ $(,)?) => { match $value { $($pat $(if $guard)? => $val),+ } }; }
#[rustfmt::skip]
macro_rules! hints { ($($kind:ident $text:expr),* $(,)?) => { vec![$(FooterHint::$kind($text)),*] }; }
fn entry_text(picker: &DevicePicker, entry: &DeviceSummary, state: &UiState) -> String {
    let product = match_map! { entry.product.is_empty(); true => "Unknown device", false => entry.product.as_str() };
    let vendor = match_map! { entry.vendor.is_empty(); true => String::new(), false => format!(" — {}", entry.vendor) };
    let id = match_map! { entry.device_id; Some(id) => format!(" [{id}]"), None => " [no USB ID]".to_string() };
    let battery = match_map! { entry.battery_level; Some(level) if level >= 0 => format!(" {level}%{}", entry.battery_state.map(|s| format!(" {}", s.label())).unwrap_or_default()), _ => String::new() };
    let mock = match_map! { state.mode.is_test() && (entry.vendor == "HeadsetControl" || entry.product == "Test Device"); true => " [mock]", false => "" };
    let marker = match_map! { picker.active.is_some() && entry.device_id == picker.active; true => "*", false => " " };
    format!("{marker} {product}{vendor}{id}{battery}{mock}")
}
pub(super) fn draw_device_picker(
    f: &mut Frame,
    area: ratatui::layout::Rect,
    state: &UiState,
    picker: &DevicePicker,
    theme: &Theme,
) {
    let message = picker.message.as_ref().or(state.last_error.as_ref());
    let estimated_inner_width = usize::from(area.width.saturating_sub(4).min(78).saturating_sub(2));
    let message_rows = message.map_or(0, |m| wrap_message(m, estimated_inner_width).len());
    let desired_height = (picker.entries.len().max(1) as u16)
        .saturating_add(message_rows as u16)
        .saturating_add(5);
    let desired_height = desired_height.min(area.height);
    let inner = ModalFrame::new(area, 78, desired_height, " Select headset ", theme).render(f);
    let width = usize::from(inner.width);
    let wrapped = match_map! { message; Some(m) => wrap_message(m, width), None => Vec::new() };
    let list_height = usize::from(inner.height).saturating_sub(wrapped.len());
    let selected = picker.selected.min(picker.entries.len().saturating_sub(1));
    let scroll = ScrollWindow::new(picker.entries.len(), selected, list_height);
    let mut lines = Vec::new();
    lines.extend(scroll.up_indicator(theme.muted()));
    if picker.entries.is_empty() {
        lines.push(Line::from("No supported headset found"));
    }
    for index in scroll.start..scroll.end {
        let entry = &picker.entries[index];
        let line_style =
            match_map! { index == selected; true => theme.selected(), false => Style::default() };
        let text = entry_text(picker, entry, state);
        let padded = format!("{text:<width$}", width = inner.width as usize);
        lines.push(Line::from(Span::styled(padded, line_style)));
    }
    lines.extend(scroll.down_indicator(theme.muted()));
    for message in wrapped {
        lines.push(Line::from(Span::styled(message, theme.error())));
    }
    f.render_widget(Paragraph::new(lines), inner);
}
pub(super) fn footer_hints() -> Vec<FooterHint> {
    hints![optional "↑/↓/Tab select", optional "PgUp/PgDn page", essential "Enter select", essential "Esc close"]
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
        assert!(rendered.contains("▲ 2"), "{rendered}");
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
            for expected in [
                "↑/↓/Tab select",
                "PgUp/PgDn page",
                "Enter select",
                "Esc close",
            ] {
                assert!(
                    compact_text(&rendered).contains(&compact_text(expected)),
                    "{context} missing {expected:?}"
                );
            }
            assert!(
                !rendered
                    .lines()
                    .any(|line| line.trim_start().starts_with('•')),
                "{context}"
            );
            assert_wrapped_text(&rendered, LONG_ERROR);
        }
    }
}
