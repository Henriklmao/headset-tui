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

/// Draw the device controls modal centered over the main screen.
pub(super) fn draw_device_modal(f: &mut Frame, state: &UiState, editor: &DeviceEditor) {
    let area = f.area();
    let rows = editor.rows();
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
            (rows.len().max(1) as u16)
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
        DeviceView::List => device_list_lines(inner, editor, &rows, &message_lines),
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
        _ => (
            "↑/↓/Tab select • Home/End jump • Enter/Space activate",
            "Esc close • Enter edit/toggle",
        ),
    }
}

fn device_list_lines(
    inner: Rect,
    editor: &DeviceEditor,
    rows: &[DeviceRow],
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
    let scroll = ScrollWindow::new(total, selected, list_height);

    let mut lines = Vec::new();
    let indicator_style = Style::default().fg(Color::DarkGray);

    if scroll.draw_indicators && scroll.show_up {
        lines.push(Line::from(Span::styled("▲ more up", indicator_style)));
    }

    if rows.is_empty() {
        lines.push(Line::from("No device controls available"));
    } else {
        for (index, row) in rows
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

            let padded = format!("{text:<width$}", width = inner.width as usize);
            lines.push(Line::from(Span::styled(padded, line_style)));
        }
    }

    if scroll.draw_indicators && scroll.show_down {
        lines.push(Line::from(Span::styled("▼ more down", indicator_style)));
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
        HEIGHT, LONG_ERROR, WIDE_WIDTH, WIDTH, assert_wrapped_text, compact_text, eq_band, eq_info,
        key, render_with_device, state,
    };
    use crossterm::event::KeyCode;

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
        assert!(rendered.contains("more up"));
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
            "Enter edit",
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
            "Enter edit/toggle",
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
        let rendered = render_with_device(&state(), &editor, 40, 16);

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
            "more up",
            "Esc close",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("Lights: Off"), "{rendered}");

        editor.handle_key(key(KeyCode::Home));
        let rendered = render_with_device(&state(), &editor, 40, 16);
        for expected in [
            "Lights: Off",
            "Light color: #0000ff",
            "Notification sound: On",
            "Voice prompts: On",
            "more down",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        editor.handle_key(key(KeyCode::Down));
        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, 40, 16);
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
        assert!(rendered.contains("more up"), "{rendered}");
        assert!(!rendered.contains("Lights: Off"), "{rendered}");

        editor.handle_key(key(KeyCode::Home));
        let rendered = render_with_device(&state(), &editor, 40, 12);
        assert!(rendered.contains("Lights: Off"), "{rendered}");
        assert!(rendered.contains("more down"), "{rendered}");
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
        assert!(rendered.contains("more up"));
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

        for expected in ["Mic mute LED: 2/3", "Enter/Space activate", "Esc close"] {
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
            "Inactive time: Never",
            "BT when powered on: Off",
            "BT call volume: 50/100",
            "ANC startup mode: Off",
            "ANC button modes: Not configured",
            "more up",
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
            "Lights: Off",
            "Volume: 77/128",
            "Volume limiter: Off",
            "EQ preset: flat (1/1)",
            "more down",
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
        for expected in ["Mic attached: yes", "more up", "Esc close"] {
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
        assert!(rendered.contains("more up"), "{rendered}");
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
            assert!(rendered.contains("Enter edit/toggle"), "{context}");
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
            compact_text(&rendered).contains(&compact_text(
                "↑/↓/Tab select • Home/End jump • Enter/Space activate"
            )),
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
}
