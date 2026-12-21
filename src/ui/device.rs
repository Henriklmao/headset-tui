use crate::app::{BT_CALL_VOLUME_MAX, INACTIVE_TIME_MAX, UiState};
use crate::device_editor::{ButtonModesEditor, DeviceEditor, DeviceRow, DeviceView};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::modal::{ModalFrame, ScrollWindow};

/// Draw the device controls modal centered over the main screen.
pub(super) fn draw_device_modal(f: &mut Frame, state: &UiState, editor: &DeviceEditor) {
    let area = f.area();
    let rows = editor.rows();
    let desired_height = match editor.view() {
        DeviceView::List => rows.len().max(1) as u16 + 7,
        DeviceView::AncButtonModes(_) => (ButtonModesEditor::LABELS.len() + 1) as u16 + 7,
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

    let message = editor.message.as_ref().or(state.last_error.as_ref());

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
            let padded = format!("{text:<width$}", width = inner.width as usize);
            lines.push(Line::from(Span::styled(padded, line_style)));
        }
        if let Some(message) = message {
            lines.push(Line::from(Span::styled(
                message.clone(),
                Style::default().fg(Color::Red),
            )));
        }
        lines.push(Line::from(Span::styled(
            "↑/↓/Tab select • Enter/Space toggle",
            Style::default().fg(Color::DarkGray),
        )));
        lines.push(Line::from(Span::styled(
            "F2 save • Esc cancel",
            Style::default().fg(Color::DarkGray),
        )));
        f.render_widget(Paragraph::new(lines), inner);
        return;
    }

    let message_lines = usize::from(message.is_some());

    let lines = match editor.view() {
        DeviceView::List => device_list_lines(inner, editor, &rows, message, message_lines),
        DeviceView::EqualizerCurve(custom) => {
            super::equalizer::custom_equalizer_lines(inner, editor, custom, message, message_lines)
        }
        DeviceView::Parametric(param) => super::equalizer::parametric_equalizer_lines(
            inner,
            editor,
            param,
            message,
            message_lines,
        ),
        DeviceView::AncButtonModes(_) => unreachable!("handled above"),
    };

    f.render_widget(Paragraph::new(lines), inner);
}

fn device_list_lines(
    inner: Rect,
    editor: &DeviceEditor,
    rows: &[DeviceRow],
    message: Option<&String>,
    message_lines: usize,
) -> Vec<Line<'static>> {
    let list_height = usize::from(inner.height).saturating_sub(2 + message_lines);
    let total = rows.len();
    let selected = if total == 0 {
        0
    } else {
        editor.selected().min(total - 1)
    };
    let scroll = ScrollWindow::new(total, selected, list_height);

    let mut lines = Vec::new();
    let indicator_style = Style::default().fg(Color::DarkGray);

    if scroll.draw_indicators {
        let top = if scroll.show_up { "▲ more up" } else { "" };
        lines.push(Line::from(Span::styled(top, indicator_style)));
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

    if scroll.draw_indicators {
        let bottom = if scroll.show_down {
            "▼ more down"
        } else {
            ""
        };
        lines.push(Line::from(Span::styled(bottom, indicator_style)));
    }

    if let Some(message) = message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(Color::Red),
        )));
    }

    let (help_line, footer_line) = match editor.numeric_edit_row() {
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
    };
    lines.push(Line::from(Span::styled(
        help_line,
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(Span::styled(
        footer_line,
        Style::default().fg(Color::DarkGray),
    )));
    lines
}
