use crate::app::{BT_CALL_VOLUME_MAX, INACTIVE_TIME_MAX, UiState};
use crate::device_editor::{ButtonModesEditor, DeviceEditor, DeviceRow, DeviceView};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::modal::{ModalFrame, ScrollWindow, push_wrapped, wrap_message};

/// One rendered entry in the device list. Section headings are not selectable;
/// row indices always refer to `DeviceEditor::rows()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeviceListEntry {
    Heading(&'static str),
    Row { index: usize, row: DeviceRow },
}

fn section_heading(row: DeviceRow) -> &'static str {
    match row {
        DeviceRow::Lights
        | DeviceRow::LightColor
        | DeviceRow::NotificationSound
        | DeviceRow::VoicePrompts => "Lights & sound",
        DeviceRow::Volume
        | DeviceRow::VolumeLimiter
        | DeviceRow::Anc
        | DeviceRow::EqualizerPreset
        | DeviceRow::EqualizerCurve
        | DeviceRow::ParametricEqualizer => "Audio",
        DeviceRow::MicVolume
        | DeviceRow::NoiseFilter
        | DeviceRow::RotateToMute
        | DeviceRow::MicMuteLedBrightness => "Microphone",
        DeviceRow::InactiveTime
        | DeviceRow::BtWhenPoweredOn
        | DeviceRow::BtCallVolume
        | DeviceRow::AncStartupMode
        | DeviceRow::AncButtonModes => "Power & Bluetooth",
        DeviceRow::Mic | DeviceRow::MicAttached => "Status",
    }
}

fn device_list_entries(rows: &[DeviceRow]) -> Vec<DeviceListEntry> {
    let mut entries = Vec::with_capacity(rows.len() + 5);
    let mut current_section = None;
    for (index, row) in rows.iter().copied().enumerate() {
        let heading = section_heading(row);
        if current_section != Some(heading) {
            entries.push(DeviceListEntry::Heading(heading));
            current_section = Some(heading);
        }
        entries.push(DeviceListEntry::Row { index, row });
    }
    entries
}

fn hidden_control_rows(entries: &[DeviceListEntry], start: usize, end: usize) -> (usize, usize) {
    let start = start.min(entries.len());
    let end = end.min(entries.len());
    let count_rows = |slice: &[DeviceListEntry]| {
        slice
            .iter()
            .filter(|entry| matches!(entry, DeviceListEntry::Row { .. }))
            .count()
    };
    (count_rows(&entries[..start]), count_rows(&entries[end..]))
}

fn fit_row_text(text: String, suffix: &str, width: usize) -> String {
    if suffix.is_empty() {
        return text;
    }
    let available = width.saturating_sub(suffix.chars().count());
    let base: String = text.chars().take(available).collect();
    format!("{base}{suffix}")
}

fn opens_subview(row: DeviceRow) -> bool {
    matches!(
        row,
        DeviceRow::AncButtonModes | DeviceRow::EqualizerCurve | DeviceRow::ParametricEqualizer
    )
}

fn is_read_only(row: DeviceRow) -> bool {
    matches!(row, DeviceRow::Mic | DeviceRow::MicAttached)
}

fn row_action_hint(row: DeviceRow) -> &'static str {
    match row {
        DeviceRow::Volume => "Enter: edit volume 0-128",
        DeviceRow::LightColor => "Enter: edit light color #RRGGBB",
        DeviceRow::Lights
        | DeviceRow::NotificationSound
        | DeviceRow::VoicePrompts
        | DeviceRow::VolumeLimiter
        | DeviceRow::RotateToMute
        | DeviceRow::BtWhenPoweredOn => "Enter/Space: toggle",
        DeviceRow::Anc
        | DeviceRow::EqualizerPreset
        | DeviceRow::NoiseFilter
        | DeviceRow::MicMuteLedBrightness
        | DeviceRow::AncStartupMode => "Enter/Space: cycle",
        DeviceRow::AncButtonModes | DeviceRow::EqualizerCurve | DeviceRow::ParametricEqualizer => {
            "Enter: open"
        }
        DeviceRow::Mic | DeviceRow::MicAttached => "Read-only",
        DeviceRow::MicVolume => "Enter: edit mic volume 0-128",
        DeviceRow::InactiveTime => "Enter: edit inactive time 0-90",
        DeviceRow::BtCallVolume => "Enter: edit BT call volume 0-100",
    }
}

const LIST_GLOBAL_HINT: &str = "↑/↓/Tab select • PgUp/PgDn page • Esc close";

/// Draw the device controls modal centered over the main screen.
pub(super) fn draw_device_modal(f: &mut Frame, state: &UiState, editor: &DeviceEditor) {
    let area = f.area();
    let rows = editor.rows();
    let list_entries = device_list_entries(&rows);
    let message = editor.message.as_ref().or(state.last_error.as_ref());
    let estimated_inner_width = usize::from(area.width.saturating_sub(4).min(78).saturating_sub(2));
    let desired_height = match editor.view() {
        DeviceView::List => {
            let (help_line, footer_line) = device_list_hints(editor);
            let message_rows = message
                .map(|message| wrap_message(message, estimated_inner_width).len())
                .unwrap_or(0);
            let hint_rows = wrap_message(help_line, estimated_inner_width).len()
                + wrap_message(footer_line, estimated_inner_width).len();
            let content_rows = if rows.is_empty() {
                1
            } else {
                list_entries.len()
            };
            (content_rows as u16)
                .saturating_add(message_rows as u16)
                .saturating_add(hint_rows as u16)
                .saturating_add(5)
        }
        DeviceView::AncButtonModes(_) => {
            let message_rows = message
                .map(|message| wrap_message(message, estimated_inner_width).len())
                .unwrap_or(0);
            let hint_rows =
                wrap_message("↑/↓/Tab select • Enter/Space toggle", estimated_inner_width).len()
                    + wrap_message("F2 save • Esc cancel", estimated_inner_width).len();
            let content_rows = 1 + ButtonModesEditor::LABELS.len() + message_rows + hint_rows;
            (content_rows as u16).saturating_add(5)
        }
        DeviceView::EqualizerCurve(_) | DeviceView::Parametric(_) => 17,
    };
    let desired_height = desired_height.min(area.height.saturating_sub(2));
    let device_name = if editor.device_name.is_empty() {
        "Unknown Device"
    } else {
        editor.device_name.as_str()
    };
    let title = format!(" Device controls — {device_name} ");
    let modal = ModalFrame::new(area, 78, desired_height, title);
    let inner = modal.render(f);
    let inner_width = usize::from(inner.width);
    let message_lines = message
        .map(|message| wrap_message(message, inner_width))
        .unwrap_or_default();

    if let DeviceView::AncButtonModes(subview) = editor.view() {
        let mut lines = Vec::new();
        lines.push(Line::from(Span::styled(
            "ANC button modes",
            Style::default().add_modifier(Modifier::BOLD),
        )));
        for (index, label) in ButtonModesEditor::LABELS.iter().enumerate() {
            let line_style = if index == subview.selected() {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            let checkbox = if subview.is_checked(index) { "x" } else { " " };
            let text = format!("[{checkbox}] {label}");
            let padded = format!("{text:<width$}", width = inner_width);
            lines.push(Line::from(Span::styled(padded, line_style)));
        }
        for message in &message_lines {
            lines.push(Line::from(Span::styled(
                message.clone(),
                Style::default().fg(Color::Red),
            )));
        }
        let hint_style = Style::default().fg(Color::DarkGray);
        push_wrapped(
            &mut lines,
            "↑/↓/Tab select • Enter/Space toggle",
            inner_width,
            hint_style,
        );
        push_wrapped(&mut lines, "F2 save • Esc cancel", inner_width, hint_style);
        f.render_widget(Paragraph::new(lines), inner);
        return;
    }

    let lines = match editor.view() {
        DeviceView::List => device_list_lines(inner, editor, &rows, &list_entries, &message_lines),
        DeviceView::EqualizerCurve(custom) => {
            super::equalizer::custom_equalizer_lines(inner, editor, custom, &message_lines)
        }
        DeviceView::Parametric(param) => {
            super::equalizer::parametric_equalizer_lines(inner, editor, param, &message_lines)
        }
        DeviceView::AncButtonModes(_) => unreachable!("handled above"),
    };

    f.render_widget(Paragraph::new(lines), inner);
}

fn device_list_hints(editor: &DeviceEditor) -> (&'static str, &'static str) {
    match editor.numeric_edit_row() {
        Some(DeviceRow::Volume) => (
            "Volume edit • digits 0-128",
            "Enter confirm • Esc cancel edit",
        ),
        Some(DeviceRow::MicVolume) => (
            "Mic volume edit • digits 0-128",
            "Enter confirm • Esc cancel edit",
        ),
        Some(DeviceRow::InactiveTime) => (
            "Inactive time edit • digits 0-90",
            "Enter confirm • Esc cancel edit",
        ),
        Some(DeviceRow::BtCallVolume) => (
            "BT call volume edit • digits 0-100",
            "Enter confirm • Esc cancel edit",
        ),
        _ if editor.is_editing_light_color() => (
            "Light color edit • hex digits RRGGBB",
            "Enter confirm • Esc cancel edit",
        ),
        _ => {
            let context = editor
                .selected_row()
                .map(row_action_hint)
                .unwrap_or("No controls available");
            (context, LIST_GLOBAL_HINT)
        }
    }
}

fn device_list_lines(
    inner: Rect,
    editor: &DeviceEditor,
    rows: &[DeviceRow],
    entries: &[DeviceListEntry],
    message_lines: &[String],
) -> Vec<Line<'static>> {
    let inner_width = usize::from(inner.width);
    let (help_line, footer_line) = device_list_hints(editor);
    let hint_rows =
        wrap_message(help_line, inner_width).len() + wrap_message(footer_line, inner_width).len();
    let list_height = usize::from(inner.height).saturating_sub(message_lines.len() + hint_rows);
    let total = rows.len();
    let selected = if total == 0 {
        0
    } else {
        editor.selected().min(total - 1)
    };
    let selected_entry = if total == 0 {
        0
    } else {
        entries
            .iter()
            .position(|entry| {
                matches!(
                    entry,
                    DeviceListEntry::Row { index, .. } if *index == selected
                )
            })
            .unwrap_or(0)
    };
    let scroll = ScrollWindow::new(entries.len(), selected_entry, list_height);
    let (hidden_above, hidden_below) = hidden_control_rows(entries, scroll.start, scroll.end);

    let mut lines = Vec::new();
    let indicator_style = Style::default().fg(Color::DarkGray);
    let heading_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);

    if let Some(indicator) = scroll.up_indicator_for(hidden_above, indicator_style) {
        lines.push(indicator);
    }

    if rows.is_empty() {
        lines.push(Line::from("No device controls available"));
    } else {
        for entry in entries
            .iter()
            .skip(scroll.start)
            .take(scroll.end - scroll.start)
        {
            let (index, row) = match entry {
                DeviceListEntry::Heading(heading) => {
                    lines.push(Line::from(Span::styled(*heading, heading_style)));
                    continue;
                }
                DeviceListEntry::Row { index, row } => (*index, *row),
            };
            let is_selected = index == selected;
            let line_style = if is_selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else if is_read_only(row) {
                Style::default()
                    .fg(Color::DarkGray)
                    .add_modifier(Modifier::DIM)
            } else {
                Style::default()
            };

            let text = match row {
                DeviceRow::Lights => {
                    format!("Lights: {}", if editor.lights_on { "On" } else { "Off" })
                }
                DeviceRow::LightColor => {
                    if editor.is_editing_light_color() {
                        format!("Light color: #[{}_]", editor.light_color_buffer())
                    } else {
                        format!("Light color: #{}", editor.current_light_color())
                    }
                }
                DeviceRow::NotificationSound => format!(
                    "Notification sound: {}",
                    if editor.notification_sound {
                        "On"
                    } else {
                        "Off"
                    }
                ),
                DeviceRow::VoicePrompts => format!(
                    "Voice prompts: {}",
                    if editor.voice_prompts { "On" } else { "Off" }
                ),
                DeviceRow::Volume => {
                    if editor.is_editing_volume() {
                        format!("Volume: [{}_]/128", editor.volume_buffer())
                    } else {
                        format!("Volume: {}/128", editor.volume)
                    }
                }
                DeviceRow::VolumeLimiter => format!(
                    "Volume limiter: {}",
                    if editor.volume_limiter { "On" } else { "Off" }
                ),
                DeviceRow::Anc => format!("ANC: {}", editor.anc_mode.label()),
                DeviceRow::EqualizerPreset => {
                    format!("EQ preset: {}", editor.equalizer_preset_label())
                }
                DeviceRow::EqualizerCurve => {
                    format!("Equalizer: {}", editor.equalizer_curve_label())
                }
                DeviceRow::ParametricEqualizer => {
                    format!("Parametric EQ: {}", editor.parametric_equalizer_label())
                }
                DeviceRow::MicVolume => {
                    if editor.is_editing_mic_volume() {
                        format!("Mic volume: [{}_]/128", editor.mic_volume_buffer())
                    } else {
                        format!("Mic volume: {}/128", editor.mic_volume)
                    }
                }
                DeviceRow::NoiseFilter => {
                    format!("Mic noise filter: {}", editor.noise_filter.label())
                }
                DeviceRow::RotateToMute => {
                    format!(
                        "Rotate to mute: {}",
                        if editor.rotate_to_mute { "On" } else { "Off" }
                    )
                }
                DeviceRow::MicMuteLedBrightness => {
                    format!("Mic mute LED: {}/3", editor.mic_mute_led_brightness)
                }
                DeviceRow::InactiveTime => {
                    if editor.is_editing_row(DeviceRow::InactiveTime) {
                        format!(
                            "Inactive time: [{}_]/{} min",
                            editor.edit_buffer(),
                            INACTIVE_TIME_MAX
                        )
                    } else {
                        format!("Inactive time: {}", editor.inactive_time_label())
                    }
                }
                DeviceRow::BtWhenPoweredOn => format!(
                    "BT when powered on: {}",
                    if editor.bt_when_powered_on {
                        "On"
                    } else {
                        "Off"
                    }
                ),
                DeviceRow::BtCallVolume => {
                    if editor.is_editing_row(DeviceRow::BtCallVolume) {
                        format!(
                            "BT call volume: [{}_]/{}",
                            editor.edit_buffer(),
                            BT_CALL_VOLUME_MAX
                        )
                    } else {
                        format!("BT call volume: {}", editor.bt_call_volume_label())
                    }
                }
                DeviceRow::AncStartupMode => {
                    format!("ANC startup mode: {}", editor.anc_startup_mode.label())
                }
                DeviceRow::AncButtonModes => {
                    format!("ANC button modes: {}", editor.anc_button_modes_label())
                }
                DeviceRow::Mic => format!(
                    "Mic: {}",
                    match editor.mic_muted {
                        Some(true) => "muted",
                        Some(false) => "unmuted",
                        None => "unknown",
                    }
                ),
                DeviceRow::MicAttached => format!(
                    "Mic attached: {}",
                    match editor.mic_attached {
                        Some(true) => "yes",
                        Some(false) => "no",
                        None => "unknown",
                    }
                ),
            };
            let suffix = if opens_subview(row) {
                " ›"
            } else if is_read_only(row) {
                " (read-only)"
            } else {
                ""
            };
            let text = fit_row_text(text, suffix, inner_width);
            let padded = format!("{text:<width$}", width = inner_width);
            lines.push(Line::from(Span::styled(padded, line_style)));
        }
    }

    if let Some(indicator) = scroll.down_indicator_for(hidden_below, indicator_style) {
        lines.push(indicator);
    }

    for message in message_lines {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(Color::Red),
        )));
    }

    let hint_style = Style::default().fg(Color::DarkGray);
    push_wrapped(&mut lines, help_line, inner_width, hint_style);
    push_wrapped(&mut lines, footer_line, inner_width, hint_style);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{
        HEIGHT, LONG_ERROR, WIDE_WIDTH, WIDTH, assert_wrapped_text, buffer_to_string, compact_text,
        eq_band, eq_info, key, render_with_device, render_with_device_buffer, state,
    };
    use crossterm::event::KeyCode;
    use ratatui::style::{Color, Modifier};

    fn all_capabilities_editor() -> DeviceEditor {
        DeviceEditor::new(
            "Test Device",
            [
                "lights",
                "light color",
                "notification sound",
                "voice prompts",
                "headset volume",
                "volume limiter",
                "anc",
                "equalizer preset",
                "equalizer",
                "parametric equalizer",
                "microphone volume",
                "microphone noise filter",
                "rotate to mute",
                "microphone mute led brightness",
                "inactive time",
                "bluetooth when powered on",
                "bluetooth call volume",
                "anc startup mode",
                "anc button modes",
                "microphone mute status",
                "microphone attachment status",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            Some(false),
            Some(true),
            false,
        )
    }

    fn select_device_row(editor: &mut DeviceEditor, row: DeviceRow) {
        let index = editor
            .rows()
            .iter()
            .position(|candidate| *candidate == row)
            .expect("row exists");
        editor.handle_key(key(KeyCode::Home));
        for _ in 0..index {
            editor.handle_key(key(KeyCode::Down));
        }
        assert_eq!(editor.selected_row(), Some(row));
    }

    #[test]
    fn device_modal_shows_the_device_name_and_capable_rows() {
        let editor = DeviceEditor::new(
            "Test Device",
            vec!["lights".to_string()],
            Some(true),
            Some(false),
            false,
        );
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        for expected in [
            "Device controls",
            "Test Device",
            "Lights: Off",
            "Mic: muted",
            "Mic attached: no",
            "Esc close",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("Chatmix:"));
    }

    #[test]
    fn device_modal_hides_unsupported_rows_and_shows_empty_message() {
        let editor = DeviceEditor::new("Bare Device", Vec::new(), None, None, false);
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        assert!(rendered.contains("No device controls available"));
        assert!(rendered.contains("Bare Device"));
        assert!(!rendered.contains("Lights:"));
        assert!(!rendered.contains("Mic:"));
        assert!(!rendered.contains("Chatmix:"));
    }

    #[test]
    fn device_modal_only_shows_lights_for_the_corsair_style_device() {
        let editor = DeviceEditor::new(
            "CORSAIR HS70",
            vec!["lights".to_string()],
            None,
            None,
            false,
        );

        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Lights: Off"));
        assert!(!rendered.contains("Mic:"));
        assert!(!rendered.contains("Chatmix:"));
    }

    #[test]
    fn device_modal_shows_on_and_unmuted_states() {
        let editor = DeviceEditor::new("Test Device", Vec::new(), Some(false), Some(true), true);

        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Mic: unmuted"));
        assert!(rendered.contains("Mic attached: yes"));
        assert!(!rendered.contains("Lights:"));
    }

    #[test]
    fn device_modal_shows_modal_and_state_errors() {
        let mut editor =
            DeviceEditor::new("Test Device", vec!["lights".to_string()], None, None, false);
        editor.message = Some("modal write failed".to_string());
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("modal write failed"));

        let mut state = state();
        state.last_error = Some("status write failed".to_string());
        editor.message = None;
        let rendered = render_with_device(&state, &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("status write failed"));
    }

    #[test]
    fn device_modal_renders_in_a_small_terminal() {
        let editor = DeviceEditor::new(
            "Test Device",
            vec!["lights".to_string()],
            Some(false),
            Some(true),
            false,
        );
        let rendered = render_with_device(&state(), &editor, 40, 16);

        assert!(rendered.contains("Device controls"));
        assert!(rendered.contains("Lights: Off"));
        assert!(rendered.contains("Esc close"));
    }

    #[test]
    fn device_modal_scrolls_to_the_selected_row_in_a_tiny_terminal() {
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
        editor.equalizer_presets = vec!["flat".to_string()];
        editor.handle_key(key(KeyCode::End));
        let rendered = render_with_device(&state(), &editor, 40, 12);

        assert!(rendered.contains("Mic attached: yes"));
        assert!(rendered.contains("▲ "));
        assert!(!rendered.contains("Lights: Off"));
    }

    #[test]
    fn device_modal_renders_volume_anc_and_equalizer_rows() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![
                "headset volume".to_string(),
                "anc".to_string(),
                "equalizer preset".to_string(),
            ],
            None,
            None,
            false,
        );
        editor.volume = 77;
        editor.anc_mode = crate::headset::AncMode::NoiseCancelling;
        editor.equalizer_presets = vec!["flat".to_string(), "bass".to_string()];
        editor.equalizer_preset = 1;

        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        for expected in [
            "Volume: 77/128",
            "ANC: Noise cancelling",
            "EQ preset: bass (2/2)",
            "Enter: edit volume 0-128",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_renders_generic_equalizer_names_without_names() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["equalizer preset".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_presets_count = Some(3);

        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        assert!(rendered.contains("EQ preset: Preset 1 (1/3)"));
    }

    #[test]
    fn device_modal_shows_the_volume_edit_buffer_and_footer() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["headset volume".to_string()],
            None,
            None,
            false,
        );
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Char('6')));
        editor.handle_key(key(KeyCode::Char('4')));

        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        assert!(rendered.contains("Volume: [64_]/128"));
        assert!(rendered.contains("Enter confirm"));
        assert!(rendered.contains("Esc cancel edit"));
    }

    #[test]
    fn device_modal_renders_light_color_and_sound_rows() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![
                "lights".to_string(),
                "light color".to_string(),
                "notification sound".to_string(),
                "voice prompts".to_string(),
            ],
            None,
            None,
            false,
        );
        editor.light_color = Some(crate::headset::Rgb::new(0x1a, 0x2b, 0x3c));
        editor.notification_sound = true;
        editor.voice_prompts = false;

        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        for expected in [
            "Lights: Off",
            "Light color: #1a2b3c",
            "Notification sound: On",
            "Voice prompts: Off",
            "Enter/Space: toggle",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_falls_back_to_white_for_unset_light_color() {
        let editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );

        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Light color: #ffffff"));
    }

    #[test]
    fn device_modal_shows_the_light_color_edit_buffer_and_footer() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );
        editor.handle_key(key(KeyCode::Enter));
        for character in ['f', 'f', '0', '0', 'a', 'a'] {
            editor.handle_key(key(KeyCode::Char(character)));
        }

        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        assert!(rendered.contains("Light color: #[ff00aa_]"), "{rendered}");
        assert!(rendered.contains("Light color edit"));
        assert!(rendered.contains("Enter confirm"));
        assert!(rendered.contains("Esc cancel edit"));
    }

    #[test]
    fn device_modal_renders_all_rows_and_edit_state_in_a_small_terminal() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![
                "lights".to_string(),
                "light color".to_string(),
                "notification sound".to_string(),
                "voice prompts".to_string(),
                "headset volume".to_string(),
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
        editor.equalizer_presets_count = Some(2);
        editor.light_color = Some(crate::headset::Rgb::new(0x00, 0x00, 0xff));
        editor.notification_sound = true;
        editor.voice_prompts = true;
        editor.handle_key(key(KeyCode::End));
        let rendered = render_with_device(&state(), &editor, 40, 20);

        for expected in [
            "Device controls",
            "Mic mute LED: 1/3",
            "Inactive time: Never",
            "BT when powered on: Off",
            "BT call volume: 50/100",
            "ANC startup mode: Off",
            "ANC button modes: Not configured",
            "Mic: unmuted",
            "Mic attached: yes",
            "▲ ",
            "Esc close",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("Lights: Off"), "{rendered}");

        editor.handle_key(key(KeyCode::Home));
        let rendered = render_with_device(&state(), &editor, 40, 20);
        for expected in [
            "Lights: Off",
            "Light color: #0000ff",
            "Notification sound: On",
            "Voice prompts: On",
            "▼ ",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        editor.handle_key(key(KeyCode::Down));
        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, 40, 20);
        assert!(rendered.contains("Light color: #[0000ff_]"), "{rendered}");
        assert!(rendered.contains("Esc cancel edit"));
    }

    #[test]
    fn device_modal_scrolls_all_lights_and_sound_rows_in_a_tiny_terminal() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![
                "lights".to_string(),
                "light color".to_string(),
                "notification sound".to_string(),
                "voice prompts".to_string(),
                "headset volume".to_string(),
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
        editor.equalizer_presets_count = Some(1);
        editor.handle_key(key(KeyCode::End));
        let rendered = render_with_device(&state(), &editor, 40, 12);

        assert!(rendered.contains("Mic attached: yes"), "{rendered}");
        assert!(rendered.contains("▲ "), "{rendered}");
        assert!(!rendered.contains("Lights: Off"), "{rendered}");

        editor.handle_key(key(KeyCode::Home));
        let rendered = render_with_device(&state(), &editor, 40, 12);
        assert!(rendered.contains("Lights: Off"), "{rendered}");
        assert!(rendered.contains("▼ "), "{rendered}");
        assert!(!rendered.contains("Mic attached: yes"), "{rendered}");
    }

    #[test]
    fn device_modal_scrolls_all_controls_in_a_tiny_terminal() {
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
        editor.equalizer_presets = vec!["flat".to_string()];
        editor.handle_key(key(KeyCode::End));
        let rendered = render_with_device(&state(), &editor, 40, 12);

        assert!(rendered.contains("Mic attached: yes"));
        assert!(!rendered.contains("Chatmix:"));
        assert!(rendered.contains("▲ "));
        assert!(!rendered.contains("Lights: Off"));
    }

    #[test]
    fn device_modal_renders_mic_control_rows_with_defaults() {
        let editor = DeviceEditor::new(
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
        );
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        for expected in [
            "Mic volume: 64/128",
            "Mic noise filter: Off",
            "Rotate to mute: Off",
            "Mic mute LED: 1/3",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_renders_mic_control_states() {
        let mut editor = DeviceEditor::new(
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
        );
        editor.mic_volume = 100;
        editor.noise_filter = crate::headset::NoiseFilter::High;
        editor.rotate_to_mute = true;
        editor.mic_mute_led_brightness = 0;
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        for expected in [
            "Mic volume: 100/128",
            "Mic noise filter: High",
            "Rotate to mute: On",
            "Mic mute LED: 0/3",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_shows_mic_volume_edit_buffer_and_footer() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["microphone volume".to_string()],
            None,
            None,
            false,
        );
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Char('7')));
        editor.handle_key(key(KeyCode::Char('2')));

        let rendered = render_with_device(&state(), &editor, WIDE_WIDTH, HEIGHT);

        for expected in [
            "Mic volume: [72_]/128",
            "Mic volume edit",
            "digits 0-128",
            "Enter confirm",
            "Esc cancel edit",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_shows_mic_mute_led_cycle_state() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["microphone mute led brightness".to_string()],
            None,
            None,
            false,
        );
        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            crate::device_editor::DeviceOutcome::SetMicMuteLedBrightness(2)
        );
        editor.mic_mute_led_brightness = 2;

        let rendered = render_with_device(&state(), &editor, WIDE_WIDTH, HEIGHT);

        for expected in ["Mic mute LED: 2/3", "Enter/Space: cycle", "Esc close"] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_scrolls_the_combined_row_list_in_a_small_terminal() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![
                "lights".to_string(),
                "light color".to_string(),
                "notification sound".to_string(),
                "voice prompts".to_string(),
                "headset volume".to_string(),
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
        editor.equalizer_presets = vec!["flat".to_string()];
        editor.message = Some("write failed".to_string());
        editor.handle_key(key(KeyCode::End));
        let rendered = render_with_device(&state(), &editor, 40, 16);

        for expected in [
            "Mic attached: yes",
            "BT when powered on: Off",
            "BT call volume: 50/100",
            "ANC startup mode: Off",
            "ANC button modes: Not configured",
            "Status",
            "▲ ",
            "write failed",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("Lights: Off"));
    }

    #[test]
    fn device_modal_combined_rows_stay_stable_at_40x16_and_40x12() {
        let capabilities = vec![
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
        ];
        let mut editor =
            DeviceEditor::new("Test Device", capabilities, Some(false), Some(true), false);
        editor.equalizer_presets = vec!["flat".to_string()];
        editor.equalizer_info = Some(crate::equalizer::EqualizerInfo::fallback(3));
        editor.equalizer_preset_curves = vec![vec![0.0, 0.0, 0.0]];

        let rendered = render_with_device(&state(), &editor, 40, 16);
        for expected in [
            "Lights & sound",
            "Lights: Off",
            "Audio",
            "Volume: 77/128",
            "Volume limiter: Off",
            "▼ ",
            "Esc close",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        for _ in 0..9 {
            editor.handle_key(key(KeyCode::Down));
        }
        let rendered = render_with_device(&state(), &editor, 40, 16);
        for expected in ["Equalizer: flat", "Parametric EQ: not configured"] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        editor.handle_key(key(KeyCode::End));
        let rendered = render_with_device(&state(), &editor, 40, 16);
        for expected in ["Mic attached: yes", "▲ ", "Esc close"] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        for height in [12, 16] {
            let rendered = render_with_device(&state(), &editor, 40, height);
            assert_eq!(rendered.lines().count(), usize::from(height));
        }
        let rendered = render_with_device(&state(), &editor, 40, 12);
        assert!(rendered.contains("Mic attached"), "{rendered}");
        assert!(rendered.contains("▲ "), "{rendered}");
    }

    fn power_rows_editor() -> DeviceEditor {
        DeviceEditor::new(
            "Test Device",
            vec![
                "inactive time".to_string(),
                "bluetooth when powered on".to_string(),
                "bluetooth call volume".to_string(),
                "anc startup mode".to_string(),
                "anc button modes".to_string(),
            ],
            None,
            None,
            false,
        )
    }

    #[test]
    fn device_modal_renders_power_and_bluetooth_rows_and_defaults() {
        let editor = power_rows_editor();
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        for expected in [
            "Inactive time: Never",
            "BT when powered on: Off",
            "BT call volume: 50/100",
            "ANC startup mode: Off",
            "ANC button modes: Not configured",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        let mut editor = power_rows_editor();
        editor.inactive_time = 15;
        editor.bt_when_powered_on = true;
        editor.bt_call_volume = 50;
        editor.anc_startup_mode = crate::headset::AncStartupMode::NoiseCancelling;
        editor.anc_button_modes = crate::headset::AncButtonModes {
            off: true,
            anc: true,
            ambient: false,
        };
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        for expected in [
            "Inactive time: 15 min",
            "BT when powered on: On",
            "BT call volume: 50/100",
            "ANC startup mode: Noise cancelling",
            "ANC button modes: Off, Noise cancelling",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_shows_numeric_edit_buffers_for_power_rows() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["inactive time".to_string()],
            None,
            None,
            false,
        );
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Char('2')));
        editor.handle_key(key(KeyCode::Char('5')));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        for expected in [
            "Inactive time: [25_]/90 min",
            "Inactive time edit • digits 0-90",
            "Enter confirm",
            "Esc cancel edit",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["bluetooth call volume".to_string()],
            None,
            None,
            false,
        );
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Char('7')));
        editor.handle_key(key(KeyCode::Char('5')));
        let rendered = render_with_device(&state(), &editor, 40, 16);

        for expected in [
            "BT call volume: [75_]/100",
            "BT call volume edit • digits 0-100",
            "Enter confirm",
            "Esc cancel edit",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_renders_anc_button_modes_subview() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["anc button modes".to_string()],
            None,
            None,
            false,
        );
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Char(' ')));
        editor.handle_key(key(KeyCode::Down));
        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);

        for expected in [
            "Device controls",
            "Test Device",
            "ANC button modes",
            "[x] Off",
            "[x] Noise cancelling",
            "[ ] Ambient",
            "Enter/Space toggle",
            "F2 save",
            "Esc cancel",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_wraps_long_messages_in_list_and_subview() {
        let mut editor =
            DeviceEditor::new("Test Device", vec!["lights".to_string()], None, None, false);
        editor.message = Some(LONG_ERROR.to_string());
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert_wrapped_text(&rendered, LONG_ERROR);

        let mut subview = DeviceEditor::new(
            "Test Device",
            vec!["anc button modes".to_string()],
            None,
            None,
            false,
        );
        subview.handle_key(key(KeyCode::Enter));
        subview.message = Some(LONG_ERROR.to_string());
        let rendered = render_with_device(&state(), &subview, WIDTH, HEIGHT);
        assert_wrapped_text(&rendered, LONG_ERROR);
        assert!(rendered.contains("F2 save"), "{rendered}");
    }

    #[test]
    fn device_modal_keeps_list_row_and_footer_visible_with_long_error_at_narrow_heights() {
        for (width, height) in [(40, 24), (50, 24)] {
            let mut editor =
                DeviceEditor::new("Test Device", vec!["lights".to_string()], None, None, false);
            editor.message = Some(LONG_ERROR.to_string());
            let rendered = render_with_device(&state(), &editor, width, height);
            let context = format!("{width}x{height}:\n{rendered}");

            assert!(rendered.contains("Lights: Off"), "{context}");
            assert!(rendered.contains("Esc close"), "{context}");
            assert!(rendered.contains("Enter/Space: toggle"), "{context}");
            assert_wrapped_text(&rendered, LONG_ERROR);
        }
    }

    #[test]
    fn device_subview_and_list_hints_wrap_to_the_modal_width() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["anc button modes".to_string()],
            None,
            None,
            false,
        );
        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, 40, 16);
        assert!(
            compact_text(&rendered).contains(&compact_text("↑/↓/Tab select • Enter/Space toggle")),
            "{rendered}"
        );

        let editor =
            DeviceEditor::new("Test Device", vec!["lights".to_string()], None, None, false);
        let rendered = render_with_device(&state(), &editor, 40, 16);
        assert!(
            compact_text(&rendered)
                .contains(&compact_text("↑/↓/Tab select • PgUp/PgDn page • Esc close")),
            "{rendered}"
        );
        assert!(
            compact_text(&rendered).contains(&compact_text("Enter/Space: toggle")),
            "{rendered}"
        );
    }

    #[test]
    fn device_modal_button_modes_subview_renders_message_in_small_terminal() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["anc button modes".to_string()],
            None,
            None,
            false,
        );
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::F(2)));
        let rendered = render_with_device(&state(), &editor, 40, 16);

        for expected in [
            "Device controls",
            "ANC button modes",
            "[ ] Off",
            "[ ] Noise cancelling",
            "[ ] Ambient",
            "Select at least one mode",
            "F2 save",
            "Esc cancel",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_power_rows_and_subview_render_at_narrow_width() {
        let mut editor = power_rows_editor();
        let rendered = render_with_device(&state(), &editor, 40, 20);

        for expected in [
            "Inactive time: Never",
            "BT call volume: 50/100",
            "ANC startup mode: Off",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        editor.handle_key(key(KeyCode::End));
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Char(' ')));
        editor.handle_key(key(KeyCode::Down));
        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, 40, 16);

        for expected in [
            "ANC button modes",
            "[x] Off",
            "[x] Noise cancelling",
            "[ ] Ambient",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_renders_volume_limiter_and_equalizer_rows() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![
                "volume limiter".to_string(),
                "equalizer preset".to_string(),
                "equalizer".to_string(),
                "parametric equalizer".to_string(),
            ],
            None,
            None,
            false,
        );
        editor.equalizer_presets = vec!["flat".to_string(), "bass".to_string()];
        editor.equalizer_presets_count = Some(2);
        editor.equalizer_info = Some(eq_info(3));

        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        for expected in [
            "Volume limiter: Off",
            "EQ preset: flat (1/2)",
            "Equalizer: flat",
            "Parametric EQ: not configured",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        editor.volume_limiter = true;
        editor.equalizer_mode = Some(crate::equalizer::EqualizerMode::Custom);
        editor.equalizer_curve = Some(vec![0.0; 3]);
        editor.equalizer_mode = Some(crate::equalizer::EqualizerMode::Custom);
        editor.parametric_equalizer = Some(vec![
            eq_band(100, 2.0, 1.0, crate::equalizer::ParametricKind::LowShelf),
            eq_band(1000, 0.0, 1.0, crate::equalizer::ParametricKind::Peaking),
        ]);
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        for expected in [
            "Volume limiter: On",
            "Equalizer: custom (3 bands)",
            "Parametric EQ: 2 bands",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        editor.equalizer_mode = Some(crate::equalizer::EqualizerMode::Parametric);
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Equalizer: parametric"));
    }

    #[test]
    fn device_modal_groups_rows_under_present_section_headings_without_consuming_selection() {
        let mut editor = all_capabilities_editor();
        let rows = editor.rows();
        let entries = device_list_entries(&rows);
        let headings: Vec<&str> = entries
            .iter()
            .filter_map(|entry| match entry {
                DeviceListEntry::Heading(heading) => Some(*heading),
                DeviceListEntry::Row { .. } => None,
            })
            .collect();
        assert_eq!(
            headings,
            vec![
                "Lights & sound",
                "Audio",
                "Microphone",
                "Power & Bluetooth",
                "Status"
            ]
        );
        let row_indices: Vec<usize> = entries
            .iter()
            .filter_map(|entry| match entry {
                DeviceListEntry::Row { index, .. } => Some(*index),
                DeviceListEntry::Heading(_) => None,
            })
            .collect();
        assert_eq!(row_indices, (0..rows.len()).collect::<Vec<_>>());

        let rendered = render_with_device(&state(), &editor, WIDTH, 40);
        for heading in [
            "Lights & sound",
            "Audio",
            "Microphone",
            "Power & Bluetooth",
            "Status",
        ] {
            assert!(
                rendered.contains(heading),
                "missing {heading:?}:\n{rendered}"
            );
        }

        editor.handle_key(key(KeyCode::Home));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Lights));
        editor.handle_key(key(KeyCode::Down));
        assert_eq!(editor.selected_row(), Some(DeviceRow::LightColor));
        let rendered = render_with_device(&state(), &editor, WIDTH, 40);
        assert!(
            rendered.contains("Enter: edit light color #RRGGBB"),
            "{rendered}"
        );
        editor.handle_key(key(KeyCode::End));
        assert_eq!(editor.selected_row(), Some(DeviceRow::MicAttached));
    }

    #[test]
    fn device_modal_only_renders_headings_for_present_sections() {
        const HEADINGS: [&str; 5] = [
            "Lights & sound",
            "Audio",
            "Microphone",
            "Power & Bluetooth",
            "Status",
        ];

        for (capability, expected_heading) in [
            ("lights", "Lights & sound"),
            ("headset volume", "Audio"),
            ("microphone volume", "Microphone"),
            ("inactive time", "Power & Bluetooth"),
        ] {
            let editor = DeviceEditor::new(
                "Test Device",
                vec![capability.to_string()],
                None,
                None,
                false,
            );
            let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
            for heading in HEADINGS {
                // The main screen border behind the modal is titled "Status".
                let baseline = usize::from(heading == "Status");
                let occurrences = rendered.matches(heading).count();
                if heading == expected_heading {
                    assert!(
                        occurrences > baseline,
                        "missing {expected_heading:?} for {capability}:\n{rendered}"
                    );
                } else {
                    assert_eq!(
                        occurrences, baseline,
                        "unexpected {heading:?} for {capability}:\n{rendered}"
                    );
                }
            }
        }

        let status = DeviceEditor::new("Test Device", Vec::new(), Some(true), Some(false), false);
        let rendered = render_with_device(&state(), &status, WIDTH, HEIGHT);
        for heading in HEADINGS {
            let baseline = usize::from(heading == "Status");
            let occurrences = rendered.matches(heading).count();
            if heading == "Status" {
                assert!(
                    occurrences > baseline,
                    "missing Status heading:\n{rendered}"
                );
            } else {
                assert_eq!(occurrences, 0, "unexpected {heading:?}:\n{rendered}");
            }
        }
    }

    #[test]
    fn device_modal_shows_context_footer_for_each_selected_row_type() {
        let mut editor = all_capabilities_editor();
        for (row, expected_context) in [
            (DeviceRow::Lights, "Enter/Space: toggle"),
            (DeviceRow::LightColor, "Enter: edit light color #RRGGBB"),
            (DeviceRow::NotificationSound, "Enter/Space: toggle"),
            (DeviceRow::VoicePrompts, "Enter/Space: toggle"),
            (DeviceRow::Volume, "Enter: edit volume 0-128"),
            (DeviceRow::VolumeLimiter, "Enter/Space: toggle"),
            (DeviceRow::Anc, "Enter/Space: cycle"),
            (DeviceRow::EqualizerPreset, "Enter/Space: cycle"),
            (DeviceRow::EqualizerCurve, "Enter: open"),
            (DeviceRow::ParametricEqualizer, "Enter: open"),
            (DeviceRow::MicVolume, "Enter: edit mic volume 0-128"),
            (DeviceRow::NoiseFilter, "Enter/Space: cycle"),
            (DeviceRow::RotateToMute, "Enter/Space: toggle"),
            (DeviceRow::MicMuteLedBrightness, "Enter/Space: cycle"),
            (DeviceRow::InactiveTime, "Enter: edit inactive time 0-90"),
            (DeviceRow::BtWhenPoweredOn, "Enter/Space: toggle"),
            (DeviceRow::BtCallVolume, "Enter: edit BT call volume 0-100"),
            (DeviceRow::AncStartupMode, "Enter/Space: cycle"),
            (DeviceRow::AncButtonModes, "Enter: open"),
            (DeviceRow::Mic, "Read-only"),
            (DeviceRow::MicAttached, "Read-only"),
        ] {
            select_device_row(&mut editor, row);
            let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
            assert!(
                rendered.contains(expected_context),
                "{row:?} missing {expected_context:?} in:\n{rendered}"
            );
            assert!(
                rendered.contains("↑/↓/Tab select • PgUp/PgDn page • Esc close"),
                "{row:?} missing global footer in:\n{rendered}"
            );
        }
    }

    #[test]
    fn device_modal_marks_subviews_and_styles_read_only_rows() {
        let editor = all_capabilities_editor();
        let rendered = render_with_device(&state(), &editor, WIDTH, 40);
        for expected in [
            "ANC button modes: Not configured ›",
            "Equalizer: flat ›",
            "Parametric EQ: not configured ›",
            "Mic: unmuted (read-only)",
            "Mic attached: yes (read-only)",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        let buffer = render_with_device_buffer(&state(), &editor, WIDTH, 40);
        let width = usize::from(buffer.area().width);
        let lines = buffer_to_string(&buffer);
        let text_lines: Vec<&str> = lines.lines().collect();
        let row_index = text_lines
            .iter()
            .position(|line| line.contains("Mic: unmuted (read-only)"))
            .expect("read-only row rendered");
        let column = text_lines[row_index].find("Mic:").expect("row text");
        let cell = &buffer.content()[row_index * width + column];
        assert_eq!(cell.fg, Color::DarkGray);
        assert!(cell.modifier.contains(Modifier::DIM));

        let mut selected = all_capabilities_editor();
        select_device_row(&mut selected, DeviceRow::Mic);
        let buffer = render_with_device_buffer(&state(), &selected, WIDTH, 40);
        let lines = buffer_to_string(&buffer);
        let text_lines: Vec<&str> = lines.lines().collect();
        let row_index = text_lines
            .iter()
            .position(|line| line.contains("Mic: unmuted (read-only)"))
            .expect("selected read-only row rendered");
        let column = text_lines[row_index].find("Mic:").expect("row text");
        let cell = &buffer.content()[row_index * width + column];
        assert_eq!(cell.bg, Color::Cyan);
    }

    #[test]
    fn device_modal_renders_sections_and_context_footer_without_overflow_at_40x12() {
        let mut editor = all_capabilities_editor();
        let rendered = render_with_device(&state(), &editor, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        for expected in [
            "Device controls",
            "Lights & sound",
            "Lights: Off",
            "Enter/Space: toggle",
            "▼ ",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(
            compact_text(&rendered)
                .contains(&compact_text("↑/↓/Tab select • PgUp/PgDn page • Esc close")),
            "{rendered}"
        );
        assert!(!rendered.contains("more up"), "{rendered}");
        assert!(!rendered.contains("more down"), "{rendered}");

        editor.handle_key(key(KeyCode::End));
        let rendered = render_with_device(&state(), &editor, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        for expected in ["Status", "Mic attached: yes (read-only)", "Read-only", "▲ "] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(
            compact_text(&rendered)
                .contains(&compact_text("↑/↓/Tab select • PgUp/PgDn page • Esc close")),
            "{rendered}"
        );
    }

    #[test]
    fn device_modal_does_not_show_phantom_up_indicator_above_first_row_at_40x12() {
        let mut editor = all_capabilities_editor();
        for message in [None, Some("write failed while the device was busy")] {
            editor.message = message.map(str::to_string);
            let rendered = render_with_device(&state(), &editor, 40, 12);
            let context = format!("message {message:?}:\n{rendered}");
            assert!(rendered.contains("Lights & sound"), "{context}");
            assert!(rendered.contains("Lights: Off"), "{context}");
            assert!(!rendered.contains("▲ "), "{context}");
            assert!(!rendered.contains("▲ 1"), "{context}");
        }
    }

    #[test]
    fn fit_row_text_preserves_suffix_markers_within_width() {
        let subview = fit_row_text(
            "a very long row label that will not fit".to_string(),
            " ›",
            20,
        );
        assert_eq!(subview.chars().count(), 20);
        assert!(subview.ends_with(" ›"), "{subview:?}");

        let read_only = fit_row_text(
            "a very long read only row label".to_string(),
            " (read-only)",
            20,
        );
        assert_eq!(read_only.chars().count(), 20);
        assert!(read_only.ends_with(" (read-only)"), "{read_only:?}");
    }

    #[test]
    fn device_modal_keeps_suffix_markers_visible_at_40_columns() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![
                "anc button modes".to_string(),
                "microphone mute status".to_string(),
                "microphone attachment status".to_string(),
            ],
            Some(true),
            Some(false),
            false,
        );
        editor.anc_button_modes = crate::headset::AncButtonModes {
            off: true,
            anc: true,
            ambient: false,
        };
        let rendered = render_with_device(&state(), &editor, 40, 16);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        let subview_row = rendered
            .lines()
            .find(|line| line.contains("ANC button modes:"))
            .expect("subview row rendered");
        assert!(subview_row.contains('›'), "{rendered}");
        let mic_row = rendered
            .lines()
            .find(|line| line.contains("Mic: muted"))
            .expect("mic status row rendered");
        assert!(mic_row.contains("(read-only)"), "{rendered}");
        let attached_row = rendered
            .lines()
            .find(|line| line.contains("Mic attached: no"))
            .expect("mic attachment row rendered");
        assert!(attached_row.contains("(read-only)"), "{rendered}");
    }

    #[test]
    fn device_modal_page_keys_move_selection_and_update_compact_indicators() {
        let mut editor = all_capabilities_editor();
        let rendered = render_with_device(&state(), &editor, 40, 16);
        assert!(rendered.contains("▼ 15"), "{rendered}");
        assert!(!rendered.contains("▲ "), "{rendered}");
        assert!(!rendered.contains("more down"), "{rendered}");

        editor.handle_key(key(KeyCode::PageDown));
        assert_eq!(editor.selected(), 5);
        editor.handle_key(key(KeyCode::PageDown));
        assert_eq!(editor.selected(), 10);
        let rendered = render_with_device(&state(), &editor, 40, 16);
        assert!(rendered.contains("Mic volume: 64/128"), "{rendered}");
        assert!(rendered.contains("▲ 5"), "{rendered}");
        assert!(rendered.contains("▼ 10"), "{rendered}");
        assert!(!rendered.contains("more up"), "{rendered}");

        editor.handle_key(key(KeyCode::PageUp));
        editor.handle_key(key(KeyCode::PageUp));
        assert_eq!(editor.selected(), 0);
        let rendered = render_with_device(&state(), &editor, 40, 16);
        assert!(rendered.contains("▼ 15"), "{rendered}");
        assert!(!rendered.contains("▲ "), "{rendered}");
    }

    #[test]
    fn device_modal_scroll_indicators_count_control_rows_only() {
        let editor = all_capabilities_editor();
        let rows = editor.rows();
        let entries = device_list_entries(&rows);
        assert!(matches!(
            entries.first(),
            Some(DeviceListEntry::Heading("Lights & sound"))
        ));
        // Hiding only the leading section heading hides no control rows.
        assert_eq!(hidden_control_rows(&entries, 1, entries.len()), (0, 0));

        let rendered = render_with_device(&state(), &editor, 40, 16);
        assert!(rendered.contains("▼ 15"), "{rendered}");
        assert!(!rendered.contains("▼ 24"), "{rendered}");
        assert!(!rendered.contains("▲ "), "{rendered}");
    }
}
