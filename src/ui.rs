use crate::app::{BT_CALL_VOLUME_MAX, INACTIVE_TIME_MAX, UiState, format_minutes};
use crate::config::{KeyConfig, KeyField, format_presets};
use crate::config_editor::{ConfigEditor, Row};
use crate::device_editor::{
    ButtonModesEditor, CustomEqEditor, DeviceEditor, DeviceRow, DeviceView, ParametricEditor,
    ParametricField,
};
use crate::device_picker::DevicePicker;
use crate::headset::{BatteryState, SIDETONE_MAX};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Gauge, Paragraph},
};

/// Wrap the verbose capabilities summary to `width` terminal columns.
///
/// An empty capability list yields no lines. Every returned line fits within
/// `width`, splitting individual capability names if they are too long.
fn wrap_capabilities(capabilities: &[String], width: usize) -> Vec<String> {
    if capabilities.is_empty() {
        return Vec::new();
    }

    let width = width.max(1);
    let indent = "    ";
    let mut lines: Vec<String> = Vec::new();
    let mut current = format!("  Capabilities ({}):", capabilities.len());
    let mut first_line = true;
    let mut has_item = false;

    for (index, capability) in capabilities.iter().enumerate() {
        let mut item = capability.trim().to_string();
        if index + 1 < capabilities.len() {
            item.push(',');
        }
        let item_chars: Vec<char> = item.chars().collect();

        let separator = if has_item || first_line { " " } else { "" };
        let available = width.saturating_sub(current.chars().count() + separator.chars().count());
        if item_chars.len() <= available {
            current.push_str(separator);
            current.push_str(&item);
            has_item = true;
            continue;
        }

        if has_item || first_line {
            lines.push(std::mem::take(&mut current));
            current = indent.to_string();
            first_line = false;
        }

        let available = width.saturating_sub(current.chars().count());
        if item_chars.len() <= available {
            current.push_str(&item);
            has_item = true;
            continue;
        }

        let mut position = 0;
        while position < item_chars.len() {
            if current.chars().count() >= width {
                lines.push(std::mem::take(&mut current));
                current = indent.to_string();
                if current.chars().count() >= width {
                    current.clear();
                }
            }
            let available = width.saturating_sub(current.chars().count());
            if available == 0 {
                lines.push(std::mem::take(&mut current));
                continue;
            }
            let end = (position + available).min(item_chars.len());
            let chunk: String = item_chars[position..end].iter().collect();
            current.push_str(&chunk);
            position = end;
            if position < item_chars.len() {
                lines.push(std::mem::take(&mut current));
                current = indent.to_string();
                if current.chars().count() >= width {
                    current.clear();
                }
            }
        }
        has_item = true;
    }

    if has_item || !current.trim().is_empty() {
        lines.push(current.trim_end().to_string());
    }

    let mut clamped = Vec::new();
    for line in lines {
        let chars: Vec<char> = line.chars().collect();
        if chars.len() <= width {
            clamped.push(line);
        } else {
            for chunk in chars.chunks(width) {
                clamped.push(chunk.iter().collect());
            }
        }
    }
    clamped
}

pub fn draw_with_modal(
    f: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    editor: Option<&ConfigEditor>,
) {
    draw_with_overlays(f, state, keys, editor, false, None, None);
}

/// Draw the main screen with the optional configuration modal and help
/// overlay.
pub fn draw_with_help(
    f: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    editor: Option<&ConfigEditor>,
    show_help: bool,
) {
    draw_with_overlays(f, state, keys, editor, show_help, None, None);
}

/// Draw the main screen with the optional device controls modal.
pub fn draw_with_device(
    f: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    editor: Option<&ConfigEditor>,
    device: Option<&DeviceEditor>,
) {
    draw_with_overlays(f, state, keys, editor, false, device, None);
}

/// Draw the main screen with the headset picker modal.
pub fn draw_with_picker(
    f: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    picker: Option<&DevicePicker>,
) {
    draw_with_overlays(f, state, keys, None, false, None, picker);
}

fn draw_with_overlays(
    f: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    editor: Option<&ConfigEditor>,
    show_help: bool,
    device: Option<&DeviceEditor>,
    picker: Option<&DevicePicker>,
) {
    let area = f.area();
    let status_inner_width = area.width.saturating_sub(4) as usize;

    // Title
    let title_text = if state.mode.is_test() {
        "Headset TUI — simulated device"
    } else {
        "Headset TUI"
    };
    let title = Paragraph::new(title_text)
        .alignment(Alignment::Center)
        .style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        );

    // Battery status
    let battery_color = if state.battery_state == BatteryState::Charging {
        Color::Blue
    } else if state.battery.unwrap_or_default() > 50 {
        Color::Green
    } else if state.battery.unwrap_or_default() >= 15 {
        Color::Yellow
    } else {
        Color::Red
    };

    let remaining = state
        .time_to_empty_min
        .map(|minutes| format!(" ({} left)", format_minutes(minutes)))
        .unwrap_or_default();
    let mut battery_text = vec![match state.battery {
        Some(level) if level >= 0 => Line::from(vec![Span::styled(
            format!("󰋎 Battery: {level}% - {}{remaining}", state.device_name),
            Style::default().fg(battery_color),
        )]),
        _ => Line::from(vec![Span::styled(
            "󰋎 Battery: Error",
            Style::default().fg(Color::Red),
        )]),
    }];

    if state.verbose_mode {
        let detail = Style::default().fg(Color::DarkGray);

        battery_text.push(Line::from(Span::styled(
            format!(
                "  State: {}   Mode: {}",
                state.battery_state.label(),
                if state.mode.is_test() {
                    "Test"
                } else {
                    "Normal"
                }
            ),
            detail,
        )));
        if let Some(voltage) = state.battery_voltage_mv {
            battery_text.push(Line::from(Span::styled(
                format!("  Voltage: {voltage} mV"),
                detail,
            )));
        }
        battery_text.push(Line::from(Span::styled(
            format!(
                "  Sidetone: {}   Level: {}/{}",
                if state.has_sidetone {
                    "supported"
                } else {
                    "unavailable"
                },
                state.sidetone,
                SIDETONE_MAX
            ),
            detail,
        )));
        battery_text.push(Line::from(Span::styled(
            format!(
                "  Level source: {}",
                if state.sidetone_reported {
                    "read from device"
                } else {
                    "remembered by this app"
                }
            ),
            detail,
        )));
        battery_text.push(Line::from(Span::styled(
            format!(
                "  Keys: {}",
                if *keys == KeyConfig::default() {
                    "default"
                } else {
                    "customized"
                }
            ),
            detail,
        )));
        let mut timing_parts = Vec::new();
        if let Some(minutes) = state.time_to_empty_min {
            timing_parts.push(format!("Remaining: {} left", format_minutes(minutes)));
        }
        if let Some(minutes) = state.time_to_full_min {
            timing_parts.push(format!("Full in: {}", format_minutes(minutes)));
        }
        if !timing_parts.is_empty() {
            battery_text.push(Line::from(Span::styled(
                format!("  {}", timing_parts.join("   ")),
                detail,
            )));
        }
        if let Some(chatmix) = state.chatmix {
            battery_text.push(Line::from(Span::styled(
                format!("  Chatmix: {}/{}", chatmix.min(SIDETONE_MAX), SIDETONE_MAX),
                detail,
            )));
        }
        for line in wrap_capabilities(&state.capabilities, status_inner_width) {
            battery_text.push(Line::from(Span::styled(line, detail)));
        }
    }

    if let Some(error) = &state.last_error {
        battery_text.push(Line::from(vec![Span::styled(
            format!("󰅚 {error}"),
            Style::default().fg(Color::Red),
        )]));
    }

    let status_height = if state.verbose_mode {
        ((battery_text.len() as u16) + 2)
            .min(area.height.saturating_sub(11).max(3))
            .min(area.height)
    } else {
        5
    };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints(
            [
                Constraint::Length(3),
                Constraint::Length(status_height),
                Constraint::Min(3),
                Constraint::Length(3),
            ]
            .as_ref(),
        )
        .split(area);

    f.render_widget(title, chunks[0]);

    let status_title = if state.verbose_mode {
        "Status — verbose"
    } else {
        "Status"
    };
    let battery = Paragraph::new(battery_text)
        .block(Block::default().borders(Borders::ALL).title(status_title));
    f.render_widget(battery, chunks[1]);

    // Sidetone slider
    if state.has_sidetone {
        let gauge = Gauge::default()
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("Sidetone Level"),
            )
            .gauge_style(Style::default().fg(Color::Cyan))
            .percent((f64::from(state.sidetone) / f64::from(SIDETONE_MAX) * 100.0) as u16)
            .label(format!("{}/{}", state.sidetone, SIDETONE_MAX));
        f.render_widget(gauge, chunks[2]);
    } else {
        let text = Paragraph::new("Sidetone: not available")
            .block(Block::default().borders(Borders::ALL).title("Sidetone"));
        f.render_widget(text, chunks[2]);
    }

    // Help text
    let key_label = |binding: crate::keybinding::KeyBinding| binding.to_string().to_uppercase();
    let groups = [
        format!("[{}] Dec-1", key_label(keys.dec1)),
        format!("[{}] Dec-10", key_label(keys.dec10)),
        format!("[{}] Inc-1", key_label(keys.inc1)),
        format!("[{}] Inc-10", key_label(keys.inc10)),
        format!("[{}] Full", key_label(keys.full)),
        format!("[{}] None", key_label(keys.none)),
        format!("[{}] Verbose", key_label(keys.verbose)),
        format!("[{}] Config", key_label(keys.config)),
        format!("[{}] Device", key_label(keys.device)),
        format!("[{}] Select headset", key_label(keys.device_select)),
        format!("[{}] Help", key_label(keys.help)),
        format!("[{}] Quit", key_label(keys.quit)),
    ];
    let footer_width = chunks[3].width as usize;
    let mut help_lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for group in groups {
        if current.is_empty() {
            current = group;
        } else if current.chars().count() + 1 + group.chars().count() <= footer_width {
            current.push(' ');
            current.push_str(&group);
        } else {
            help_lines.push(current);
            current = group;
        }
    }
    if !current.is_empty() {
        help_lines.push(current);
    }

    let preset_values = format_presets(&state.presets.map(|value| value.min(SIDETONE_MAX)));
    help_lines.push(format!(
        "←/h/- -1   →/l/+ +1   ↓/j -10   ↑/k +10   1-5 Presets: {preset_values}"
    ));

    let help = Paragraph::new(help_lines.join("\n"))
        .alignment(Alignment::Center)
        .style(Style::default().fg(Color::DarkGray));
    f.render_widget(help, chunks[3]);

    if show_help {
        draw_help_overlay(f, keys, &state.presets);
    }

    if let Some(editor) = editor {
        draw_config_modal(f, editor);
    }

    if let Some(device) = device {
        draw_device_modal(f, state, device);
    }

    if let Some(picker) = picker {
        draw_device_picker(f, state, picker);
    }
}

/// Lines rendered inside the key help overlay.
pub fn help_overlay_lines(keys: &KeyConfig, presets: &[u8; 5]) -> Vec<String> {
    let preset_values = format_presets(&presets.map(|value| value.min(SIDETONE_MAX)));
    let mut lines = vec![
        "Fixed shortcuts".to_string(),
        "  ←/h/-   Decrease sidetone by 1".to_string(),
        "  →/l/+   Increase sidetone by 1".to_string(),
        "  ↓/j     Decrease sidetone by 10".to_string(),
        "  ↑/k     Increase sidetone by 10".to_string(),
        format!("  1-5     Sidetone presets: {preset_values}"),
        "  Esc     Quit".to_string(),
        "Configured bindings".to_string(),
    ];

    for field in KeyField::ALL {
        lines.push(format!("  {:<8} {}", field.get(keys), field.label()));
    }

    lines.push("Config: Enter captures a key, Esc cancels, duplicates swap.".to_string());
    lines.push("Alt/Super combinations are unsupported. Esc / ? / Enter close.".to_string());

    lines
}

/// Draw the key help overlay centered over the main screen.
fn draw_help_overlay(f: &mut Frame, keys: &KeyConfig, presets: &[u8; 5]) {
    let area = f.area();
    let lines = help_overlay_lines(keys, presets);
    let content_width = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0) as u16;
    let width = (content_width + 4)
        .max(44)
        .min(area.width.saturating_sub(4));
    let height = (lines.len() as u16 + 2).min(area.height);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    let popup = Rect::new(x, y, width, height);

    f.render_widget(Clear, popup);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Key help ")
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup);
    f.render_widget(block, popup);

    let heading = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let text: Vec<Line> = lines
        .into_iter()
        .map(|line| {
            if line.starts_with("Fixed shortcuts") || line.starts_with("Configured bindings") {
                Line::from(Span::styled(line, heading))
            } else {
                Line::from(line)
            }
        })
        .collect();
    f.render_widget(Paragraph::new(text), inner);
}

/// Draw the configuration form centered over the main screen.
fn draw_config_modal(f: &mut Frame, editor: &ConfigEditor) {
    let area = f.area();
    let rows = ConfigEditor::rows();
    let width = area.width.saturating_sub(4).min(78);
    let height = (rows.len() as u16 + 7).min(area.height.saturating_sub(2));
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    let popup = Rect::new(x, y, width, height);

    f.render_widget(Clear, popup);

    let title = if editor.is_dirty() {
        " Configuration — unsaved changes "
    } else {
        " Configuration "
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup);
    f.render_widget(block, popup);

    let message_lines = usize::from(editor.message.is_some());
    let list_height = usize::from(inner.height).saturating_sub(2 + message_lines);
    let total = rows.len();
    let scrolling = total > list_height;
    let content_height = if scrolling {
        list_height.saturating_sub(2).max(1)
    } else {
        total
    };

    let mut start = 0usize;
    if scrolling && editor.selected() >= content_height {
        start = editor.selected() + 1 - content_height;
    }
    if scrolling {
        start = start.min(total.saturating_sub(content_height));
    }
    if editor.selected() < start {
        start = editor.selected();
    }
    let end = (start + content_height).min(total);
    let show_up = scrolling && start > 0;
    let show_down = scrolling && end < total;
    let draw_indicators = scrolling && list_height >= 3;

    let mut lines = Vec::new();
    let indicator_style = Style::default().fg(Color::DarkGray);

    if draw_indicators {
        let top = if show_up { "▲ more up" } else { "" };
        lines.push(Line::from(Span::styled(top, indicator_style)));
    }

    for (index, row) in rows.iter().enumerate().skip(start).take(end - start) {
        let selected = index == editor.selected();
        let line_style = if selected {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };

        let text = match row {
            Row::DefaultSidetone => {
                let value = if editor.is_editing_sidetone() {
                    format!("[{}_]", editor.sidetone_buffer())
                } else {
                    format!("[{}]", editor.config.default_sidetone)
                };
                format!("{:<38} {value}", "Default sidetone level (0-128):")
            }
            Row::Presets => {
                let value = if editor.is_editing_presets() {
                    format!("[{}_]", editor.presets_buffer())
                } else {
                    format!("[{}]", format_presets(&editor.config.presets))
                };
                format!("{:<38} {value}", "Sidetone presets (1-5):")
            }
            Row::Key(field) => {
                let label = format!("{} ({}):", field.label(), field.name());
                if editor.capturing_key() == Some(*field) {
                    format!("{label:<38} [Press key...]")
                } else {
                    format!("{label:<38} [{}]", field.get(&editor.config.keys))
                }
            }
            Row::Save => "Save changes".to_string(),
            Row::Cancel => "Cancel".to_string(),
        };

        // Pad the highlighted row to the full width so the selection reads as
        // one continuous bar.
        let padded = format!("{text:<width$}", width = inner.width as usize);
        lines.push(Line::from(Span::styled(padded, line_style)));
    }

    if draw_indicators {
        let bottom = if show_down { "▼ more down" } else { "" };
        lines.push(Line::from(Span::styled(bottom, indicator_style)));
    }

    if let Some(message) = &editor.message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(Color::Red),
        )));
    }

    lines.push(Line::from(Span::styled(
        "↑/↓ select • type a key to bind • Enter captures a key",
        Style::default().fg(Color::DarkGray),
    )));
    let footer = if editor.capturing_key().is_some() {
        "Press key • Esc cancel • Alt/Super unsupported"
    } else if editor.is_editing_sidetone() || editor.is_editing_presets() {
        "Enter confirm • Esc cancel edit • F2 save"
    } else {
        "Enter confirm • F2 save • Esc cancel"
    };
    lines.push(Line::from(Span::styled(
        footer,
        Style::default().fg(Color::DarkGray),
    )));

    f.render_widget(Paragraph::new(lines), inner);
}

/// Draw the device controls modal centered over the main screen.
fn draw_device_modal(f: &mut Frame, state: &UiState, editor: &DeviceEditor) {
    let area = f.area();
    let rows = editor.rows();
    let desired_height = match editor.view() {
        DeviceView::List => rows.len().max(1) as u16 + 7,
        DeviceView::AncButtonModes(_) => (ButtonModesEditor::LABELS.len() + 1) as u16 + 7,
        DeviceView::EqualizerCurve(_) | DeviceView::Parametric(_) => 17,
    };
    let width = area.width.saturating_sub(4).min(78);
    let height = desired_height.min(area.height.saturating_sub(2));
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    let popup = Rect::new(x, y, width, height);

    f.render_widget(Clear, popup);

    let device_name = if editor.device_name.is_empty() {
        "Unknown Device"
    } else {
        editor.device_name.as_str()
    };
    let title = format!(" Device controls — {device_name} ");
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup);
    f.render_widget(block, popup);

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
            custom_equalizer_lines(inner, editor, custom, message, message_lines)
        }
        DeviceView::Parametric(param) => {
            parametric_equalizer_lines(inner, editor, param, message, message_lines)
        }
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
    let scrolling = total > list_height;
    let content_height = if scrolling {
        list_height.saturating_sub(2).max(1)
    } else {
        total.max(1)
    };

    let mut start = 0usize;
    if scrolling && selected >= content_height {
        start = selected + 1 - content_height;
    }
    if scrolling {
        start = start.min(total.saturating_sub(content_height));
    }
    if scrolling && selected < start {
        start = selected;
    }
    let end = (start + content_height).min(total);
    let show_up = scrolling && start > 0;
    let show_down = scrolling && end < total;
    let draw_indicators = scrolling && list_height >= 3;

    let mut lines = Vec::new();
    let indicator_style = Style::default().fg(Color::DarkGray);

    if draw_indicators {
        let top = if show_up { "▲ more up" } else { "" };
        lines.push(Line::from(Span::styled(top, indicator_style)));
    }

    if rows.is_empty() {
        lines.push(Line::from("No device controls available"));
    } else {
        for (index, row) in rows.iter().enumerate().skip(start).take(end - start) {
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

    if draw_indicators {
        let bottom = if show_down { "▼ more down" } else { "" };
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

fn format_eq_number(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        value.to_string()
    }
}

const EQ_BAND_PALETTE: [Color; 12] = [
    Color::Cyan,
    Color::LightGreen,
    Color::Yellow,
    Color::LightMagenta,
    Color::LightBlue,
    Color::LightCyan,
    Color::LightYellow,
    Color::Magenta,
    Color::Green,
    Color::LightRed,
    Color::Blue,
    Color::Red,
];

fn eq_band_color(index: usize) -> Color {
    EQ_BAND_PALETTE[index % EQ_BAND_PALETTE.len()]
}

fn parametric_field_color(field: ParametricField) -> Color {
    match field {
        ParametricField::Freq => Color::Cyan,
        ParametricField::Gain => Color::LightGreen,
        ParametricField::Q => Color::LightMagenta,
        ParametricField::Kind => Color::Yellow,
    }
}

struct EqChartMetrics {
    with_axis: bool,
    axis_label_width: usize,
    col_width: usize,
    bar_width: usize,
    left_pad: usize,
    show_labels: bool,
    show_gains: bool,
    show_units: bool,
}

impl EqChartMetrics {
    fn new(inner_width: usize, total: usize, min: f64, max: f64, baseline: f64) -> Self {
        let axis_label_width = [min, max, baseline]
            .iter()
            .map(|value| format_eq_number(*value).chars().count())
            .max()
            .unwrap_or(1)
            .max(3);
        let axis_width = axis_label_width + 2;
        let with_axis = inner_width >= 60;
        let usable_width = inner_width.saturating_sub(if with_axis { axis_width } else { 0 });
        let raw_col_width = usable_width.checked_div(total).unwrap_or(1);
        let col_width = raw_col_width.clamp(1, 12);
        let bar_width = match col_width {
            0..=3 => 1,
            4..=8 => 3,
            _ => 5,
        };
        let left_pad = usable_width.saturating_sub(col_width * total) / 2;
        let show_labels = col_width >= 2;
        let show_gains = col_width >= 5;
        let show_units = col_width >= 9;
        Self {
            with_axis,
            axis_label_width,
            col_width,
            bar_width,
            left_pad,
            show_labels,
            show_gains,
            show_units,
        }
    }

    fn label_rows(&self) -> usize {
        usize::from(self.show_labels) + usize::from(self.show_gains)
    }

    fn axis_gutter(&self, label: &str) -> String {
        format!("{label:>width$} │", width = self.axis_label_width)
    }
}

fn center_eq_text(text: &str, width: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= width {
        return chars[..width].iter().collect();
    }
    let left = (width - chars.len()) / 2;
    let right = width - chars.len() - left;
    format!("{}{}{}", " ".repeat(left), text, " ".repeat(right))
}

fn eq_value_row(value: f64, min: f64, max: f64, rows: usize) -> usize {
    if rows <= 1 || max <= min {
        return 0;
    }
    let ratio = ((max - value) / (max - min)).clamp(0.0, 1.0);
    (ratio * (rows - 1) as f64).round() as usize
}

/// Format a parametric band frequency so it fits `width` terminal columns.
///
/// Exact `Hz` is preferred; larger values fall back to an exact `kHz`
/// representation and `None` when even that does not fit.
fn format_eq_frequency(freq: u16, width: usize) -> Option<String> {
    let exact = format!("{freq}Hz");
    if exact.chars().count() <= width {
        return Some(exact);
    }
    if freq < 1000 {
        return None;
    }

    let mut candidates = Vec::new();
    if freq.is_multiple_of(1000) {
        candidates.push(format!("{}kHz", freq / 1000));
    }
    let khz = f64::from(freq) / 1000.0;
    for precision in [1usize, 2] {
        let rounded = format!("{khz:.precision$}");
        let Ok(parsed) = rounded.parse::<f64>() else {
            continue;
        };
        if (parsed * 1000.0 - f64::from(freq)).abs() >= 0.5 {
            continue;
        }
        let trimmed = rounded
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string();
        candidates.push(format!("{trimmed}kHz"));
    }
    candidates
        .into_iter()
        .find(|candidate| candidate.chars().count() <= width)
}

#[derive(Debug, Clone, Copy)]
struct EqScale {
    min: f64,
    max: f64,
    baseline: f64,
}

/// Render the vertical side-by-side equalizer band chart and its label rows.
///
/// `freqs` is optional; the custom equalizer has no reported band frequencies,
/// while parametric bands label each column with its frequency when it fits.
fn eq_chart_lines(
    gains: &[f64],
    freqs: Option<&[u16]>,
    selected: usize,
    scale: EqScale,
    inner_width: usize,
    rows: usize,
) -> (Vec<Line<'static>>, Vec<Line<'static>>) {
    let EqScale { min, max, baseline } = scale;
    let total = gains.len();
    let metrics = EqChartMetrics::new(inner_width, total, min, max, baseline);
    let mut chart_lines = Vec::with_capacity(rows);
    if total == 0 || rows == 0 {
        return (chart_lines, Vec::new());
    }

    let baseline_row = eq_value_row(baseline, min, max, rows);
    let axis_style = Style::default().fg(Color::DarkGray);
    for row in 0..rows {
        let mut spans: Vec<Span<'static>> = Vec::new();
        if metrics.with_axis {
            let label = if row == 0 {
                format_eq_number(max)
            } else if row == rows - 1 {
                format_eq_number(min)
            } else if row == baseline_row {
                format_eq_number(baseline)
            } else {
                String::new()
            };
            spans.push(Span::styled(metrics.axis_gutter(&label), axis_style));
        }
        if metrics.left_pad > 0 {
            spans.push(Span::raw(" ".repeat(metrics.left_pad)));
        }
        for (index, gain) in gains.iter().enumerate() {
            let gain_row = eq_value_row(*gain, min, max, rows);
            let low = gain_row.min(baseline_row);
            let high = gain_row.max(baseline_row);
            let filled = gain_row != baseline_row && row >= low && row <= high;
            let mut cell = vec![' '; metrics.col_width];
            let bar_start = (metrics.col_width - metrics.bar_width) / 2;
            if filled {
                for cell_item in &mut cell[bar_start..bar_start + metrics.bar_width] {
                    *cell_item = '█';
                }
            } else if row == baseline_row {
                let center = bar_start + metrics.bar_width / 2;
                cell[center] = '│';
            }
            let color = eq_band_color(index);
            let style = if index == selected {
                Style::default().fg(color).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(color)
            };
            spans.push(Span::styled(cell.into_iter().collect::<String>(), style));
        }
        chart_lines.push(Line::from(spans));
    }

    let frequency_labels: Option<Vec<String>> = freqs
        .filter(|freqs| freqs.len() == total)
        .and_then(|freqs| {
            freqs
                .iter()
                .map(|freq| format_eq_frequency(*freq, metrics.col_width))
                .collect()
        });
    let band_labels: Vec<String> =
        frequency_labels.unwrap_or_else(|| (1..=total).map(|index| index.to_string()).collect());

    let mut label_lines = Vec::new();
    if metrics.show_labels {
        let mut spans = Vec::new();
        if metrics.with_axis {
            spans.push(Span::styled(metrics.axis_gutter(""), axis_style));
        }
        if metrics.left_pad > 0 {
            spans.push(Span::raw(" ".repeat(metrics.left_pad)));
        }
        for (index, label) in band_labels.iter().enumerate() {
            let color = eq_band_color(index);
            let style = if index == selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(color)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(color)
            };
            spans.push(Span::styled(
                center_eq_text(label, metrics.col_width),
                style,
            ));
        }
        label_lines.push(Line::from(spans));
    }
    if metrics.show_gains {
        let mut spans = Vec::new();
        if metrics.with_axis {
            spans.push(Span::styled(metrics.axis_gutter(""), axis_style));
        }
        if metrics.left_pad > 0 {
            spans.push(Span::raw(" ".repeat(metrics.left_pad)));
        }
        for (index, gain) in gains.iter().enumerate() {
            let color = eq_band_color(index);
            let style = if index == selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(color)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(color)
            };
            let text = if metrics.show_units {
                format!("{:+.1} dB", gain)
            } else {
                format!("{:+.1}", gain)
            };
            spans.push(Span::styled(
                center_eq_text(&text, metrics.col_width),
                style,
            ));
        }
        label_lines.push(Line::from(spans));
    }
    (chart_lines, label_lines)
}

fn custom_equalizer_lines(
    inner: Rect,
    _editor: &DeviceEditor,
    custom: &CustomEqEditor,
    message: Option<&String>,
    message_lines: usize,
) -> Vec<Line<'static>> {
    let info = custom.info;
    let total = custom.bands.len();
    let selected = custom.selected().min(total.saturating_sub(1));
    let inner_width = usize::from(inner.width);
    let mut lines = Vec::new();
    let header = format!(
        "{} bands · step {} dB · range {}..{}",
        info.bands,
        format_eq_number(info.step),
        format_eq_number(info.min),
        format_eq_number(info.max)
    );
    let header = if header.chars().count() > inner_width {
        format!(
            "{} bands · {}..{} dB · step {}",
            info.bands,
            format_eq_number(info.min),
            format_eq_number(info.max),
            format_eq_number(info.step)
        )
    } else {
        header
    };
    lines.push(Line::from(Span::styled(
        header,
        Style::default().fg(Color::DarkGray),
    )));

    if total == 0 {
        lines.push(Line::from(Span::styled(
            "No equalizer bands",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        let color = eq_band_color(selected);
        let gain = custom.bands.get(selected).copied().unwrap_or(info.baseline);
        lines.push(Line::from(vec![
            Span::styled("Band ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                format!("{}/{}", selected + 1, total),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled("  ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                format!("{gain:+.1} dB"),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
        ]));
    }

    let metrics = EqChartMetrics::new(inner_width, total, info.min, info.max, info.baseline);
    let label_rows = if total == 0 { 0 } else { metrics.label_rows() };
    let fixed_lines = 2 + label_rows + 2 + message_lines;
    let chart_rows = usize::from(inner.height).saturating_sub(fixed_lines);
    if total > 0 {
        if chart_rows >= 3 {
            let (chart_lines, label_lines) = eq_chart_lines(
                &custom.bands,
                None,
                selected,
                EqScale {
                    min: info.min,
                    max: info.max,
                    baseline: info.baseline,
                },
                inner_width,
                chart_rows,
            );
            lines.extend(chart_lines);
            lines.extend(label_lines);
        } else if chart_rows >= 1 {
            let col_width = (inner_width.checked_div(total).unwrap_or(1)).clamp(1, 4);
            let mut spans = Vec::new();
            for index in 0..total {
                let color = eq_band_color(index);
                let style = if index == selected {
                    Style::default()
                        .fg(Color::Black)
                        .bg(color)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(color)
                };
                let label = center_eq_text(&(index + 1).to_string(), col_width);
                spans.push(Span::styled(label, style));
            }
            lines.push(Line::from(spans));
        }
    }

    if let Some(message) = message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(Color::Red),
        )));
    }
    lines.push(Line::from(Span::styled(
        "←/→ band • ↑/↓ gain • r/R reset",
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(Span::styled(
        "F2 apply • Esc discard",
        Style::default().fg(Color::DarkGray),
    )));
    lines
}

fn parametric_equalizer_lines(
    inner: Rect,
    _editor: &DeviceEditor,
    param: &ParametricEditor,
    message: Option<&String>,
    message_lines: usize,
) -> Vec<Line<'static>> {
    let (min, max) = param
        .info
        .map_or((-12.0, 12.0), |info| (info.min, info.max));
    let baseline = param.info.map_or(0.0, |info| info.baseline);
    let inner_width = usize::from(inner.width);
    let total = param.bands.len();
    let selected = param.selected_band().min(total.saturating_sub(1));
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        format!(
            "{} bands · gain {}..{} dB",
            total,
            format_eq_number(min),
            format_eq_number(max)
        ),
        Style::default().fg(Color::DarkGray),
    )));

    if total == 0 {
        lines.push(Line::from(Span::styled(
            "No parametric bands",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        let metrics = EqChartMetrics::new(inner_width, total, min, max, baseline);
        // Header, field grid and footer are always visible; the chart,
        // labels and selected-band heading use the remaining rows.
        let fixed_lines = 1 + 2 + 2 + message_lines;
        let remaining = usize::from(inner.height).saturating_sub(fixed_lines);
        let chart_overhead = 1 + metrics.label_rows();
        let chart_rows = if remaining > chart_overhead {
            (remaining - chart_overhead).min(8)
        } else {
            0
        };
        let gains: Vec<f64> = param.bands.iter().map(|band| band.gain).collect();
        let freqs: Vec<u16> = param.bands.iter().map(|band| band.freq).collect();

        if chart_rows >= 3 {
            let (chart_lines, label_lines) = eq_chart_lines(
                &gains,
                Some(&freqs),
                selected,
                EqScale { min, max, baseline },
                inner_width,
                chart_rows,
            );
            lines.extend(chart_lines);
            lines.extend(label_lines);
        }

        if let Some(band) = param.bands.get(selected) {
            if remaining >= 1 {
                let color = eq_band_color(selected);
                lines.push(Line::from(vec![
                    Span::styled("Band ", Style::default().fg(Color::DarkGray)),
                    Span::styled(
                        format!("{}/{}", selected + 1, total),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(" · ", Style::default().fg(Color::DarkGray)),
                    Span::styled(band.kind.as_arg().to_string(), Style::default().fg(color)),
                ]));
            }

            let half = inner_width / 2;
            let widths = [half, inner_width.saturating_sub(half)];
            let rows = [
                [ParametricField::Freq, ParametricField::Gain],
                [ParametricField::Q, ParametricField::Kind],
            ];
            for fields in rows {
                let mut spans = Vec::new();
                for (column, field) in fields.iter().enumerate() {
                    spans.push(parametric_field_cell(param, band, *field, widths[column]));
                }
                lines.push(Line::from(spans));
            }
        }
    }

    if let Some(message) = message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(Color::Red),
        )));
    }
    if param.is_editing() {
        lines.push(Line::from(Span::styled(
            "Numeric edit • digits . -",
            Style::default().fg(Color::DarkGray),
        )));
        lines.push(Line::from(Span::styled(
            "Enter confirm • Esc cancel input",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "↑/↓ band • ←/→ field • +/- adjust",
            Style::default().fg(Color::DarkGray),
        )));
        lines.push(Line::from(Span::styled(
            "a add • d del • F2 apply • Esc",
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines
}

fn parametric_field_cell(
    param: &ParametricEditor,
    band: &crate::equalizer::ParametricBand,
    field: ParametricField,
    width: usize,
) -> Span<'static> {
    let selected = field == param.selected_field();
    let label = match field {
        ParametricField::Freq => "Freq",
        ParametricField::Gain => "Gain",
        ParametricField::Q => "Q",
        ParametricField::Kind => "Type",
    };
    let value = if selected && param.is_editing() && field != ParametricField::Kind {
        format!("[{}_]", param.edit_buffer().unwrap_or(""))
    } else {
        match field {
            ParametricField::Freq => format!("{} Hz", band.freq),
            ParametricField::Gain => format!("{:+.1} dB", band.gain),
            ParametricField::Q => format!("{:.2}", band.q),
            ParametricField::Kind => band.kind.as_arg().to_string(),
        }
    };
    let text = format!("{label}: {value}");
    let truncated: String = text.chars().take(width).collect();
    let padded = format!("{truncated:<width$}");
    let style = if selected {
        Style::default()
            .fg(Color::Black)
            .bg(parametric_field_color(field))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(parametric_field_color(field))
    };
    Span::styled(padded, style)
}

/// Draw the headset picker modal centered over the main screen.
fn draw_device_picker(f: &mut Frame, state: &UiState, picker: &DevicePicker) {
    let area = f.area();
    let width = area.width.saturating_sub(4).min(78);
    let content_rows = picker.entries.len().max(1);
    let height = (content_rows as u16 + 7).min(area.height.saturating_sub(2));
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    let popup = Rect::new(x, y, width, height);

    f.render_widget(Clear, popup);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Select headset ")
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup);
    f.render_widget(block, popup);

    let message = picker.message.as_ref().or(state.last_error.as_ref());
    let message_lines = usize::from(message.is_some());
    let list_height = usize::from(inner.height).saturating_sub(2 + message_lines);
    let total = picker.entries.len();
    let selected = if total == 0 {
        0
    } else {
        picker.selected.min(total - 1)
    };
    let scrolling = total > list_height;
    let content_height = if scrolling {
        list_height.saturating_sub(2).max(1)
    } else {
        total.max(1)
    };

    let mut start = 0usize;
    if scrolling && selected >= content_height {
        start = selected + 1 - content_height;
    }
    if scrolling {
        start = start.min(total.saturating_sub(content_height));
    }
    if scrolling && selected < start {
        start = selected;
    }
    let end = (start + content_height).min(total);
    let show_up = scrolling && start > 0;
    let show_down = scrolling && end < total;
    let draw_indicators = scrolling && list_height >= 3;

    let mut lines = Vec::new();
    let indicator_style = Style::default().fg(Color::DarkGray);

    if draw_indicators {
        let top = if show_up { "▲ more up" } else { "" };
        lines.push(Line::from(Span::styled(top, indicator_style)));
    }

    if picker.entries.is_empty() {
        lines.push(Line::from("No supported headset found"));
    } else {
        for (index, entry) in picker
            .entries
            .iter()
            .enumerate()
            .skip(start)
            .take(end - start)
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

    if draw_indicators {
        let bottom = if show_down { "▼ more down" } else { "" };
        lines.push(Line::from(Span::styled(bottom, indicator_style)));
    }

    if let Some(message) = message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(Color::Red),
        )));
    }

    lines.push(Line::from(Span::styled(
        "↑/↓/Tab select • Home/End jump • Enter select",
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(Span::styled(
        "Esc close",
        Style::default().fg(Color::DarkGray),
    )));

    f.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Mode;
    use crate::config::{Config, DEFAULT_PRESETS};
    use crate::headset::{DeviceId, DeviceSummary};
    use crate::keybinding::KeyBinding;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;

    const WIDTH: u16 = 120;
    const HEIGHT: u16 = 24;
    /// Wide enough that the whole help footer fits on one row.
    const WIDE_WIDTH: u16 = 200;

    fn state() -> UiState {
        let mut state = UiState::new(42, Mode::Normal);
        state.battery = Some(42);
        state.battery_state = BatteryState::Medium;
        state.device_name = "Test Device".to_string();
        state.has_sidetone = true;
        state
    }

    fn render_buffer(state: &UiState, keys: &KeyConfig, width: u16, height: u16) -> Buffer {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|frame| draw_with_modal(frame, state, keys, None))
            .expect("draw should succeed");
        terminal.backend().buffer().clone()
    }

    /// Render `state` and flatten the buffer, one line per terminal row.
    fn render(state: &UiState, keys: &KeyConfig) -> String {
        buffer_to_string(&render_buffer(state, keys, WIDTH, HEIGHT))
    }

    fn render_with_editor(
        state: &UiState,
        keys: &KeyConfig,
        editor: &ConfigEditor,
        width: u16,
        height: u16,
    ) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|frame| draw_with_modal(frame, state, keys, Some(editor)))
            .expect("draw should succeed");

        buffer_to_string(terminal.backend().buffer())
    }

    fn render_with_device(
        state: &UiState,
        editor: &DeviceEditor,
        width: u16,
        height: u16,
    ) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|frame| draw_with_device(frame, state, &KeyConfig::default(), None, Some(editor)))
            .expect("draw should succeed");

        buffer_to_string(terminal.backend().buffer())
    }

    fn render_with_device_buffer(
        state: &UiState,
        editor: &DeviceEditor,
        width: u16,
        height: u16,
    ) -> Buffer {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|frame| draw_with_device(frame, state, &KeyConfig::default(), None, Some(editor)))
            .expect("draw should succeed");

        terminal.backend().buffer().clone()
    }

    fn render_with_help(state: &UiState, keys: &KeyConfig, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|frame| draw_with_help(frame, state, keys, None, true))
            .expect("draw should succeed");

        buffer_to_string(terminal.backend().buffer())
    }

    fn render_with_picker(
        state: &UiState,
        picker: &DevicePicker,
        width: u16,
        height: u16,
    ) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|frame| draw_with_picker(frame, state, &KeyConfig::default(), Some(picker)))
            .expect("draw should succeed");

        buffer_to_string(terminal.backend().buffer())
    }

    fn summary(
        device_id: Option<DeviceId>,
        product: &str,
        vendor: &str,
        battery_level: Option<i32>,
        battery_state: Option<BatteryState>,
    ) -> DeviceSummary {
        DeviceSummary {
            device_id,
            product: product.to_string(),
            vendor: vendor.to_string(),
            status: "success".to_string(),
            battery_level,
            battery_state,
        }
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn editor() -> ConfigEditor {
        ConfigEditor::new(Config::default())
    }

    fn buffer_to_string(buffer: &Buffer) -> String {
        let width = buffer.area().width as usize;
        buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Position of the first cell where `needle` starts, if it was rendered.
    fn find_text(buffer: &Buffer, needle: &str) -> Option<(u16, u16)> {
        let width = buffer.area().width as usize;

        for (y, row) in buffer.content().chunks(width).enumerate() {
            let text: String = row.iter().map(|cell| cell.symbol()).collect();

            if let Some(offset) = text.find(needle) {
                let x = text[..offset].chars().count() as u16;
                return Some((x, y as u16));
            }
        }

        None
    }

    fn cell_at(buffer: &Buffer, needle: &str) -> ratatui::buffer::Cell {
        let (x, y) = find_text(buffer, needle).unwrap_or_else(|| {
            panic!("{needle:?} was not rendered:\n{}", buffer_to_string(buffer))
        });
        buffer[(x, y)].clone()
    }

    fn color_at(buffer: &Buffer, needle: &str) -> Color {
        cell_at(buffer, needle).fg
    }

    fn ch(character: char) -> KeyBinding {
        KeyBinding::Char(character)
    }

    fn custom_keys() -> KeyConfig {
        KeyConfig {
            dec1: ch('j'),
            dec10: ch('k'),
            inc1: ch('l'),
            inc10: ch('i'),
            full: ch('o'),
            none: ch('u'),
            quit: ch('x'),
            config: ch('y'),
            device: ch('m'),
            device_select: ch('s'),
            verbose: ch('h'),
            help: ch('?'),
        }
    }

    #[test]
    fn normal_mode_shows_plain_title() {
        let rendered = render(&state(), &KeyConfig::default());

        assert!(rendered.contains("Headset TUI"));
        assert!(!rendered.contains("simulated device"));
    }

    #[test]
    fn test_mode_shows_simulated_device_title() {
        let mut state = state();
        state.mode = Mode::Test;

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Headset TUI — simulated device"));
    }

    #[test]
    fn battery_line_shows_level_and_device_name() {
        let rendered = render(&state(), &KeyConfig::default());

        assert!(rendered.contains("Battery: 42% - Test Device"));
        assert!(rendered.contains("Sidetone Level"));
        assert!(rendered.contains("42/128"));
    }

    #[test]
    fn battery_line_shows_compact_remaining_time_when_present() {
        let mut state = state();
        state.time_to_empty_min = Some(144);

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Battery: 42% - Test Device"));
        assert!(rendered.contains("Battery: 42% - Test Device (2h 24m left)"));
    }

    #[test]
    fn battery_line_omits_remaining_time_when_missing() {
        let rendered = render(&state(), &KeyConfig::default());

        assert!(rendered.contains("Battery: 42% - Test Device"));
        assert!(!rendered.contains("(2h"));
        assert!(!rendered.contains("Remaining:"));
    }

    #[test]
    fn battery_line_shows_zero_remaining_time() {
        let mut state = state();
        state.time_to_empty_min = Some(0);

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Battery: 42% - Test Device (0m left)"));
    }

    #[test]
    fn battery_error_when_level_is_missing() {
        let mut state = state();
        state.battery = None;

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Battery: Error"));
        assert!(!rendered.contains("42%"));
    }

    #[test]
    fn battery_error_when_level_is_negative() {
        // A negative reading cannot be a percentage, so it renders as an error.
        let mut state = state();
        state.battery = Some(-1);

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Battery: Error"));
        assert!(!rendered.contains("-1%"));
    }

    #[test]
    fn battery_error_is_red() {
        let mut state = state();
        state.battery = None;

        let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);

        assert_eq!(color_at(&buffer, "Battery: Error"), Color::Red);
    }

    #[test]
    fn battery_is_green_above_50_percent() {
        let mut state = state();
        state.battery = Some(51);
        state.battery_state = BatteryState::Good;

        let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);

        assert_eq!(color_at(&buffer, "Battery: 51%"), Color::Green);
    }

    #[test]
    fn battery_is_yellow_from_15_to_50_percent() {
        for level in [15, 42, 50] {
            let mut state = state();
            state.battery = Some(level);
            state.battery_state = BatteryState::Medium;

            let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);
            let needle = format!("Battery: {level}%");

            assert_eq!(color_at(&buffer, &needle), Color::Yellow, "level {level}");
        }
    }

    #[test]
    fn battery_is_red_below_15_percent() {
        for level in [0, 14] {
            let mut state = state();
            state.battery = Some(level);
            state.battery_state = BatteryState::Low;

            let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);
            let needle = format!("Battery: {level}%");

            assert_eq!(color_at(&buffer, &needle), Color::Red, "level {level}");
        }
    }

    #[test]
    fn battery_is_blue_while_charging() {
        let mut state = state();
        state.battery = Some(5);
        state.battery_state = BatteryState::Charging;

        let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);

        // Charging wins over the level-based color.
        assert_eq!(color_at(&buffer, "Battery: 5%"), Color::Blue);
    }

    #[test]
    fn backend_write_error_is_rendered_in_red() {
        let mut state = state();
        state.last_error = Some("headsetcontrol exited with status 1".to_string());

        let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);
        let rendered = buffer_to_string(&buffer);

        assert!(rendered.contains("headsetcontrol exited with status 1"));
        assert_eq!(
            color_at(&buffer, "headsetcontrol exited with status 1"),
            Color::Red
        );
    }

    #[test]
    fn no_error_line_is_rendered_without_an_error() {
        let buffer = render_buffer(&state(), &KeyConfig::default(), WIDTH, HEIGHT);

        assert!(!buffer_to_string(&buffer).contains("headsetcontrol"));
    }

    #[test]
    fn sidetone_gauge_label_matches_level() {
        for level in [0, 1, 42, 64, 127, 128] {
            let mut state = state();
            state.sidetone = level;

            let rendered = render(&state, &KeyConfig::default());

            assert!(
                rendered.contains(&format!("{level}/128")),
                "missing label for {level} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn sidetone_gauge_handles_boundaries() {
        let mut state = state();
        state.sidetone = 0;
        assert!(render(&state, &KeyConfig::default()).contains("0/128"));

        state.sidetone = SIDETONE_MAX;
        assert!(render(&state, &KeyConfig::default()).contains("128/128"));
    }

    #[test]
    fn sidetone_unavailable_when_unsupported() {
        let mut state = state();
        state.has_sidetone = false;

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Sidetone: not available"));
        assert!(!rendered.contains("42/128"));
        assert!(!rendered.contains("Sidetone Level"));
    }

    // -- verbose mode ------------------------------------------------------

    #[test]
    fn verbose_mode_shows_extra_status_details() {
        let mut state = state();
        state.verbose_mode = true;
        state.sidetone_reported = true;

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Status — verbose"));
        assert!(rendered.contains("State: Medium"));
        assert!(rendered.contains("Mode: Normal"));
        assert!(rendered.contains("Sidetone: supported"));
        assert!(rendered.contains("Level: 42/128"));
        assert!(rendered.contains("Level source: read from device"));
        assert!(rendered.contains("Keys: default"));
    }

    #[test]
    fn verbose_mode_hides_the_extra_details_when_off() {
        let rendered = render(&state(), &KeyConfig::default());

        assert!(rendered.contains("Status"));
        assert!(!rendered.contains("Status — verbose"));
        assert!(!rendered.contains("Level source:"));
    }

    #[test]
    fn verbose_mode_reports_remembered_levels_and_custom_keys() {
        let mut state = state();
        state.verbose_mode = true;
        state.sidetone_reported = false;
        let keys = KeyConfig {
            dec1: ch('j'),
            ..KeyConfig::default()
        };

        let rendered = render(&state, &keys);

        assert!(rendered.contains("Level source: remembered by this app"));
        assert!(rendered.contains("Keys: customized"));
    }

    #[test]
    fn verbose_mode_shows_test_mode() {
        let mut state = state();
        state.verbose_mode = true;
        state.mode = Mode::Test;

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Mode: Test"));
    }

    #[test]
    fn verbose_mode_shows_battery_remaining_and_full_times() {
        let mut state = state();
        state.verbose_mode = true;
        state.time_to_empty_min = Some(144);
        state.time_to_full_min = Some(45);

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Remaining: 2h 24m left"));
        assert!(rendered.contains("Full in: 45m"));
    }

    #[test]
    fn verbose_mode_shows_only_available_battery_time() {
        let mut state = state();
        state.verbose_mode = true;
        state.time_to_empty_min = Some(144);

        let rendered = render(&state, &KeyConfig::default());
        assert!(rendered.contains("Remaining: 2h 24m left"));
        assert!(!rendered.contains("Full in:"));

        state.time_to_empty_min = None;
        state.time_to_full_min = Some(45);
        let rendered = render(&state, &KeyConfig::default());
        assert!(!rendered.contains("Remaining:"));
        assert!(rendered.contains("Full in: 45m"));
    }

    #[test]
    fn verbose_mode_omits_battery_time_when_unavailable() {
        let mut state = state();
        state.verbose_mode = true;

        let rendered = render(&state, &KeyConfig::default());

        assert!(!rendered.contains("Remaining:"));
        assert!(!rendered.contains("Full in:"));
    }

    #[test]
    fn verbose_mode_shows_chatmix_when_reported_and_omits_it_otherwise() {
        let mut state = state();
        state.verbose_mode = true;

        let rendered = render(&state, &KeyConfig::default());
        assert!(!rendered.contains("Chatmix:"));

        state.chatmix = Some(64);
        let rendered = render(&state, &KeyConfig::default());
        assert!(rendered.contains("Chatmix: 64/128"));
    }

    #[test]
    fn verbose_mode_renders_in_a_small_terminal() {
        let mut state = state();
        state.verbose_mode = true;

        let buffer = render_buffer(&state, &KeyConfig::default(), 40, 16);
        let rendered = buffer_to_string(&buffer);

        assert!(rendered.contains("Status — verbose"));
        assert_eq!(buffer.area().width, 40);
    }

    #[test]
    fn verbose_mode_shows_battery_voltage_only_when_present_and_verbose() {
        let mut state = state();
        state.battery_voltage_mv = Some(3650);

        let rendered = render(&state, &KeyConfig::default());
        assert!(!rendered.contains("Voltage:"));

        state.verbose_mode = true;
        let rendered = render(&state, &KeyConfig::default());
        assert!(rendered.contains("Voltage: 3650 mV"));

        state.battery_voltage_mv = None;
        let rendered = render(&state, &KeyConfig::default());
        assert!(!rendered.contains("Voltage:"));
    }

    #[test]
    fn verbose_mode_shows_capabilities_and_omits_an_empty_list() {
        let mut state = state();
        state.verbose_mode = true;

        let rendered = render(&state, &KeyConfig::default());
        assert!(!rendered.contains("Capabilities"));

        state.capabilities = vec![
            "sidetone".to_string(),
            "battery".to_string(),
            "chatmix".to_string(),
        ];
        let rendered = render(&state, &KeyConfig::default());
        assert!(rendered.contains("Capabilities (3): sidetone, battery, chatmix"));
    }

    #[test]
    fn verbose_mode_wraps_a_long_capability_list() {
        let mut state = state();
        state.verbose_mode = true;
        state.battery_voltage_mv = Some(3650);
        state.capabilities = [
            "sidetone",
            "battery",
            "notification sound",
            "lights",
            "inactive time",
            "chatmix",
            "voice prompts",
            "rotate to mute",
            "equalizer preset",
            "equalizer",
            "parametric equalizer",
            "microphone mute led brightness",
            "microphone volume",
            "volume limiter",
            "bluetooth when powered on",
            "bluetooth call volume",
            "microphone noise filter",
            "sidetone status",
            "anc",
            "anc startup mode",
            "anc button modes",
            "microphone attachment status",
            "microphone mute status",
            "headset volume",
            "light color",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Capabilities (25):"));
        assert!(rendered.contains("light color"));
        assert!(rendered.contains("Voltage: 3650 mV"));
        assert!(rendered.contains("Status — verbose"));
    }

    #[test]
    fn wrap_capabilities_keeps_every_line_within_width() {
        assert!(wrap_capabilities(&[], 40).is_empty());

        let capabilities: Vec<String> = [
            "sidetone",
            "microphone mute led brightness",
            "light color",
            &"x".repeat(100),
        ]
        .into_iter()
        .map(str::to_string)
        .collect();

        for width in [40, 20, 5, 1] {
            let lines = wrap_capabilities(&capabilities, width);
            assert!(!lines.is_empty(), "width {width}");
            for line in &lines {
                assert!(
                    line.chars().count() <= width,
                    "width {width}, line {line:?}"
                );
            }
            let joined: String = lines
                .iter()
                .map(|line| line.trim())
                .collect::<Vec<_>>()
                .join("")
                .replace(' ', "");
            assert!(joined.contains("sidetone"), "width {width}");
            assert!(joined.contains("lightcolor"), "width {width}");
            assert_eq!(joined.matches('x').count(), 100, "width {width}");
        }
    }

    #[test]
    fn verbose_mode_with_voltage_and_long_capabilities_is_stable_at_40x16() {
        let mut state = state();
        state.verbose_mode = true;
        state.battery_voltage_mv = Some(3650);
        state.chatmix = Some(64);
        state.capabilities = (0..40)
            .map(|index| format!("capability number {index} with a long name"))
            .collect();

        let buffer = render_buffer(&state, &KeyConfig::default(), 40, 16);
        let rendered = buffer_to_string(&buffer);

        assert_eq!(buffer.area().width, 40);
        assert!(rendered.contains("Status — verbose"));
        assert!(rendered.contains("Sidetone Level"));
        assert!(rendered.contains("Dec-1"));
    }

    // -- configuration modal ----------------------------------------------

    #[test]
    fn config_modal_renders_every_row() {
        let editor = editor();
        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, WIDTH, HEIGHT);

        for expected in [
            "Configuration",
            "Default sidetone level (0-128):",
            "Sidetone presets (1-5):",
            "Decrease sidetone by 1 (dec1):",
            "Decrease sidetone by 10 (dec10):",
            "Increase sidetone by 1 (inc1):",
            "Increase sidetone by 10 (inc10):",
            "Set sidetone to full (128) (full):",
            "Set sidetone to none (0) (none):",
            "Open configuration menu (config):",
            "Open device controls (device):",
            "Select headset (device_select):",
            "Toggle verbose mode (verbose):",
            "Show key help (help):",
            "Quit the application (quit):",
            "Save changes",
            "Cancel",
            "F2 save",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn config_modal_shows_current_values() {
        let editor = editor();
        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, WIDTH, HEIGHT);

        assert!(rendered.contains("[0]"));
        assert!(rendered.contains("[0,32,64,96,128]"));
        assert!(rendered.contains("[a]"));
    }

    #[test]
    fn config_modal_marks_unsaved_changes() {
        let mut editor = editor();
        editor.config.keys.dec1 = ch('z');

        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, WIDTH, HEIGHT);

        assert!(rendered.contains("unsaved changes"));
    }

    #[test]
    fn config_modal_shows_the_sidetone_edit_buffer() {
        let mut editor = editor();
        editor.handle_key(key(KeyCode::Char('6')));

        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, WIDTH, HEIGHT);

        assert!(rendered.contains("[6_]"));
    }

    #[test]
    fn config_modal_shows_the_presets_edit_buffer() {
        let mut editor = editor();
        editor.handle_key(key(KeyCode::Down));
        editor.handle_key(key(KeyCode::Enter));

        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, WIDTH, HEIGHT);

        assert!(rendered.contains("[0,32,64,96,128_]"));
        assert!(rendered.contains("Esc cancel edit"));
    }

    #[test]
    fn config_modal_shows_the_capture_prompt() {
        let mut editor = editor();
        editor.handle_key(key(KeyCode::Down));
        editor.handle_key(key(KeyCode::Down));
        editor.handle_key(key(KeyCode::Enter));

        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, WIDTH, HEIGHT);

        assert!(rendered.contains("[Press key...]"));
        assert!(rendered.contains("Esc cancel"));
        assert!(rendered.contains("Alt/Super unsupported"));
    }

    #[test]
    fn config_modal_renders_in_a_small_terminal() {
        let editor = editor();
        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, 40, 16);

        assert!(rendered.contains("Configuration"));
        assert!(rendered.contains("Default sidetone level"));
        assert!(rendered.contains("more down"));
        assert!(rendered.contains("F2 save"));
    }

    #[test]
    fn config_modal_scrolls_to_the_selected_row_in_a_small_terminal() {
        let mut editor = editor();
        editor.handle_key(key(KeyCode::End));
        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, 40, 16);

        assert!(rendered.contains("Cancel"));
        assert!(rendered.contains("more up"));
        assert!(!rendered.contains("Default sidetone level"));
    }

    #[test]
    fn help_footer_lists_default_keys_in_uppercase() {
        let rendered = buffer_to_string(&render_buffer(
            &state(),
            &KeyConfig::default(),
            WIDE_WIDTH,
            HEIGHT,
        ));

        for expected in [
            "[A] Dec-1",
            "[S] Dec-10",
            "[D] Inc-1",
            "[W] Inc-10",
            "[F] Full",
            "[E] None",
            "[V] Verbose",
            "[C] Config",
            "[M] Device",
            "[P] Select headset",
            "[?] Help",
            "[Q] Quit",
        ] {
            assert!(
                rendered.contains(expected),
                "{expected:?} missing from help footer:\n{rendered}"
            );
        }
    }

    #[test]
    fn help_footer_lists_arrow_and_hjkl_shortcuts() {
        let rendered = render(&state(), &KeyConfig::default());

        for expected in ["←/h/- -1", "→/l/+ +1", "↓/j -10", "↑/k +10"] {
            assert!(
                rendered.contains(expected),
                "{expected:?} missing from help footer:\n{rendered}"
            );
        }
    }

    #[test]
    fn help_footer_mentions_plus_and_minus() {
        let rendered = render(&state(), &KeyConfig::default());

        assert!(rendered.contains("←/h/- -1"), "{rendered}");
        assert!(rendered.contains("→/l/+ +1"), "{rendered}");
    }

    #[test]
    fn help_footer_shows_preset_keys_and_values() {
        let rendered = render(&state(), &KeyConfig::default());

        assert!(
            rendered.contains("1-5 Presets: 0,32,64,96,128"),
            "{rendered}"
        );
    }

    #[test]
    fn help_footer_follows_configured_presets_and_clamps_them() {
        let mut state = state();
        state.presets = [200, 129, 128, 0, 255];
        let rendered = render(&state, &KeyConfig::default());

        assert!(
            rendered.contains("1-5 Presets: 128,128,128,0,128"),
            "{rendered}"
        );
    }

    #[test]
    fn help_footer_shortcuts_fit_at_the_documented_width() {
        let rendered = buffer_to_string(&render_buffer(&state(), &KeyConfig::default(), 100, 24));

        for expected in [
            "[A] Dec-1",
            "[S] Dec-10",
            "[D] Inc-1",
            "[W] Inc-10",
            "[F] Full",
            "[E] None",
            "[V] Verbose",
            "[C] Config",
            "[M] Device",
            "[P] Select headset",
            "[?] Help",
            "[Q] Quit",
            "↑/k +10",
            "1-5 Presets: 0,32,64,96,128",
        ] {
            assert!(
                rendered.contains(expected),
                "{expected:?} clipped at 100 columns:\n{rendered}"
            );
        }
    }

    #[test]
    fn help_footer_follows_rebound_keys() {
        let rendered =
            buffer_to_string(&render_buffer(&state(), &custom_keys(), WIDE_WIDTH, HEIGHT));

        for expected in [
            "[J] Dec-1",
            "[K] Dec-10",
            "[L] Inc-1",
            "[I] Inc-10",
            "[O] Full",
            "[U] None",
            "[H] Verbose",
            "[Y] Config",
            "[S] Select headset",
            "[?] Help",
            "[X] Quit",
        ] {
            assert!(rendered.contains(expected), "{expected:?} missing");
        }

        // The default letters are no longer advertised.
        for stale in ["[A] Dec-1", "[S] Dec-10", "[Q] Quit"] {
            assert!(!rendered.contains(stale), "{stale:?} should be gone");
        }
    }

    #[test]
    fn help_footer_shows_a_rebound_help_key() {
        let keys = KeyConfig {
            help: ch('g'),
            ..KeyConfig::default()
        };
        let rendered = buffer_to_string(&render_buffer(&state(), &keys, WIDE_WIDTH, HEIGHT));

        assert!(rendered.contains("[G] Help"), "{rendered}");
        assert!(!rendered.contains("[?] Help"), "{rendered}");
    }

    // -- device controls modal ---------------------------------------------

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
        let rendered = render_with_device(&state(), &editor, 40, 9);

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
        let rendered = render_with_device(&state(), &editor, 40, 9);

        assert!(rendered.contains("Mic attached: yes"), "{rendered}");
        assert!(rendered.contains("more up"), "{rendered}");
        assert!(!rendered.contains("Lights: Off"), "{rendered}");

        editor.handle_key(key(KeyCode::Home));
        let rendered = render_with_device(&state(), &editor, 40, 9);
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
        let rendered = render_with_device(&state(), &editor, 40, 9);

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
    fn device_modal_combined_rows_stay_stable_at_40x16_and_40x9() {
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

        for height in [9, 16] {
            let rendered = render_with_device(&state(), &editor, 40, height);
            assert_eq!(rendered.lines().count(), usize::from(height));
        }
        let rendered = render_with_device(&state(), &editor, 40, 9);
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
        let rendered = render_with_device(&state(), &editor, 32, 20);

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
        let rendered = render_with_device(&state(), &editor, 32, 16);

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

    // -- headset picker modal ----------------------------------------------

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
        assert!(rendered.contains("more up"));
        assert!(rendered.contains("Esc close"));
        assert!(!rendered.contains("Device 01"));
        assert_eq!(rendered.lines().count(), 16);
    }

    // -- help overlay ------------------------------------------------------

    #[test]
    fn help_overlay_lists_fixed_and_configured_bindings() {
        let rendered = render_with_help(&state(), &KeyConfig::default(), WIDTH, HEIGHT);

        for expected in [
            "Key help",
            "Fixed shortcuts",
            "←/h/-",
            "→/l/+",
            "↓/j",
            "↑/k",
            "1-5",
            "Sidetone presets: 0,32,64,96,128",
            "Esc",
            "Configured bindings",
            "Decrease sidetone by 1",
            "Increase sidetone by 10",
            "Open configuration menu",
            "Open device controls",
            "Select headset",
            "Show key help",
            "Quit the application",
            "captures a key",
            "duplicates swap",
            "Esc / ? / Enter close",
        ] {
            assert!(
                rendered.contains(expected),
                "{expected:?} missing from help overlay:\n{rendered}"
            );
        }
    }

    #[test]
    fn help_overlay_uses_the_configured_bindings() {
        let keys = KeyConfig {
            dec1: ch('z'),
            help: ch('g'),
            ..KeyConfig::default()
        };

        let lines = help_overlay_lines(&keys, &DEFAULT_PRESETS);

        assert!(lines.iter().any(|line| line.starts_with("  z ")));
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("  g ") && line.ends_with("Show key help"))
        );
        assert!(
            !lines
                .iter()
                .any(|line| line.ends_with("Show key help") && line.starts_with("  ? "))
        );
    }

    #[test]
    fn help_overlay_lists_and_clamps_current_presets() {
        let lines = help_overlay_lines(&KeyConfig::default(), &[200, 129, 128, 0, 255]);

        assert!(
            lines
                .iter()
                .any(|line| line.contains("Sidetone presets: 128,128,128,0,128")),
            "{lines:?}"
        );
    }

    #[test]
    fn help_overlay_renders_in_a_small_terminal() {
        let rendered = render_with_help(&state(), &KeyConfig::default(), 40, 16);

        assert!(rendered.contains("Key help"));
        assert!(rendered.contains("Fixed shortcuts"));
    }

    #[test]
    fn renders_in_a_small_terminal() {
        for has_sidetone in [true, false] {
            let mut state = state();
            state.has_sidetone = has_sidetone;

            let buffer = render_buffer(&state, &KeyConfig::default(), 40, 16);
            let rendered = buffer_to_string(&buffer);

            assert!(rendered.contains("Headset TUI"));
            assert!(rendered.contains("Battery: 42%"));
        }
    }

    #[test]
    fn garbage_device_names_still_render() {
        let names = [
            String::new(),
            "  ".to_string(),
            "🎧 Ünïcödé 日本語 \"quoted\" — name".to_string(),
            "x".repeat(500),
        ];

        for name in names {
            let mut state = state();
            state.device_name = name;

            let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);
            let rendered = buffer_to_string(&buffer);

            assert!(rendered.contains("Battery: 42%"));
            assert!(rendered.contains("Headset TUI"));
            assert_eq!(buffer.area().width, WIDTH);
        }
    }

    fn eq_info(bands: u8) -> crate::equalizer::EqualizerInfo {
        crate::equalizer::EqualizerInfo::new(bands, 0.0, 0.5, -12.0, 12.0).unwrap()
    }

    fn eq_band(
        freq: u16,
        gain: f64,
        q: f64,
        kind: crate::equalizer::ParametricKind,
    ) -> crate::equalizer::ParametricBand {
        crate::equalizer::ParametricBand {
            freq,
            gain,
            q,
            kind,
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

    fn custom_editor_with_curve(
        bands: Vec<f64>,
        info: Option<crate::equalizer::EqualizerInfo>,
    ) -> DeviceEditor {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["equalizer".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_info = info;
        editor.equalizer_curve = Some(bands);
        editor.equalizer_mode = Some(crate::equalizer::EqualizerMode::Custom);
        editor.handle_key(key(KeyCode::Enter));
        editor
    }

    #[test]
    fn custom_equalizer_editor_renders_header_bars_and_values() {
        let info = crate::equalizer::EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        let mut editor = custom_editor_with_curve(vec![0.0, 2.0, -2.0], Some(info));
        editor.handle_key(key(KeyCode::Up));
        editor.handle_key(key(KeyCode::Left));
        editor.handle_key(key(KeyCode::Down));

        let buffer = render_with_device_buffer(&state(), &editor, WIDTH, HEIGHT);
        let rendered = buffer_to_string(&buffer);
        for expected in [
            "3 bands · step 0.5 dB · range -12..12",
            "Band 3/3",
            "+0.5 dB",
            "+2.0 dB",
            "-2.5 dB",
            "F2 apply",
            "Esc discard",
            "█",
            "│",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        // All bands are drawn side by side with their gain labels on one row.
        let width = buffer.area().width as usize;
        let rows: Vec<String> = buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        assert!(
            rows.iter().any(|row| row.contains("+0.5 dB")
                && row.contains("+2.0 dB")
                && row.contains("-2.5 dB")),
            "gain labels should share one row:\n{rendered}"
        );

        // Each band uses its own color for bar and labels.
        let mut bar_colors = Vec::new();
        for cell in buffer.content() {
            if cell.symbol() == "█" && !bar_colors.contains(&cell.fg) {
                bar_colors.push(cell.fg);
            }
        }
        assert!(
            bar_colors.len() >= 3,
            "expected a distinct color per band, got {bar_colors:?}"
        );
    }

    #[test]
    fn custom_equalizer_editor_keeps_bands_side_by_side_in_small_terminal() {
        let info = crate::equalizer::EqualizerInfo::new(10, 0.0, 0.5, -12.0, 12.0).unwrap();
        let curve: Vec<f64> = (0..10).map(|index| index as f64).collect();
        let mut editor = custom_editor_with_curve(curve, Some(info));
        // Wrap left to the last band.
        editor.handle_key(key(KeyCode::Left));

        let buffer = render_with_device_buffer(&state(), &editor, 40, 16);
        let rendered = buffer_to_string(&buffer);
        for expected in [
            "10 bands · -12..12 dB · step 0.5",
            "Band 10/10  +9.0 dB",
            "█",
            "F2 apply",
            "Esc discard",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("more up"));
        let width = buffer.area().width as usize;
        let rows: Vec<String> = buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        assert!(
            rows.iter()
                .any(|row| row.contains('1') && row.contains('2') && row.contains("10")),
            "band labels should share one row:\n{rendered}"
        );

        let narrow = render_with_device(&state(), &editor, 30, 16);
        assert!(narrow.contains("10 bands"), "{narrow}");
        assert!(narrow.contains("Band 10/10"), "{narrow}");
        assert!(narrow.contains("F2 apply"), "{narrow}");

        let tiny = render_with_device(&state(), &editor, 40, 9);
        assert!(tiny.contains("Band 10/10"), "{tiny}");
        assert!(tiny.contains("F2 apply"), "{tiny}");
    }

    #[test]
    fn custom_equalizer_editor_shows_validation_errors_in_the_subview() {
        let mut editor = custom_editor_with_curve(vec![0.0, 0.0, 0.0], Some(eq_info(3)));
        if let DeviceView::EqualizerCurve(custom) = editor.view_mut() {
            custom.bands[1] = f64::NAN;
        }
        editor.handle_key(key(KeyCode::F(2)));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("finite"), "{rendered}");
        assert!(rendered.contains("F2 apply"), "{rendered}");
    }

    #[test]
    fn equalizer_subviews_show_write_errors_in_a_small_terminal() {
        let info = eq_info(3);
        let mut custom = custom_editor_with_curve(vec![0.0, 0.0, 0.0], Some(info));
        custom.message = Some("write failed".to_string());
        let rendered = render_with_device(&state(), &custom, 40, 16);
        assert!(rendered.contains("write failed"), "{rendered}");
        assert!(rendered.contains("F2 apply"), "{rendered}");

        let mut param = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        param.equalizer_info = Some(info);
        param.handle_key(key(KeyCode::Enter));
        param.message = Some("write failed".to_string());
        let rendered = render_with_device(&state(), &param, 40, 16);
        assert!(rendered.contains("write failed"), "{rendered}");
        assert!(rendered.contains("F2 apply"), "{rendered}");
    }

    #[test]
    fn parametric_editor_renders_fields_highlight_and_numeric_edit() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_info = Some(eq_info(3));
        editor.parametric_equalizer = Some(vec![
            eq_band(100, 2.0, 1.5, crate::equalizer::ParametricKind::LowShelf),
            eq_band(1000, 0.0, 1.0, crate::equalizer::ParametricKind::Peaking),
        ]);
        editor.handle_key(key(KeyCode::Enter));

        let buffer = render_with_device_buffer(&state(), &editor, WIDTH, HEIGHT);
        let rendered = buffer_to_string(&buffer);
        for expected in [
            "2 bands · gain -12..12 dB",
            "Band 1/2 · lowshelf",
            "100Hz",
            "1000Hz",
            "Freq: 100 Hz",
            "Gain: +2.0 dB",
            "Q: 1.50",
            "Type: lowshelf",
            "F2 apply",
            "a add",
            "Esc",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("peaking"), "{rendered}");

        // The selected field uses its field color as background while the
        // other field on the same row keeps its own foreground color.
        let width = buffer.area().width as usize;
        let field_row = buffer
            .content()
            .chunks(width)
            .find(|row| {
                let text: String = row.iter().map(|cell| cell.symbol()).collect();
                text.contains("Freq: 100 Hz")
            })
            .expect("field row");
        assert!(
            field_row
                .iter()
                .any(|cell| cell.style().bg == Some(Color::Cyan))
        );
        assert!(
            field_row
                .iter()
                .any(|cell| cell.style().fg == Some(Color::LightGreen))
        );

        // Bands are displayed side by side in a colored chart, with their
        // reported frequencies sharing one label row.
        let rows: Vec<String> = buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        assert!(
            rows.iter()
                .any(|row| row.contains("100Hz") && row.contains("1000Hz")),
            "frequency labels should share one row:\n{rendered}"
        );
        let mut bar_colors = Vec::new();
        for cell in buffer.content() {
            if matches!(cell.symbol(), "█" | "│")
                && cell.fg != Color::DarkGray
                && !bar_colors.contains(&cell.fg)
            {
                bar_colors.push(cell.fg);
            }
        }
        assert!(
            bar_colors.len() >= 2,
            "expected a distinct color per band, got {bar_colors:?}"
        );

        // Selecting another band swaps the detail fields below the chart.
        editor.handle_key(key(KeyCode::Down));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        for expected in [
            "Band 2/2 · peaking",
            "Freq: 1000 Hz",
            "Gain: +0.0 dB",
            "Q: 1.00",
            "Type: peaking",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        editor.handle_key(key(KeyCode::Up));

        // Move to gain, start numeric input and type a negative decimal.
        editor.handle_key(key(KeyCode::Right));
        editor.handle_key(key(KeyCode::Enter));
        for character in ['-', '1', '.', '5'] {
            editor.handle_key(key(KeyCode::Char(character)));
        }
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        for expected in [
            "Gain: [-1.5_]",
            "Numeric edit",
            "Enter confirm",
            "Esc cancel input",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Gain: -1.5 dB"), "{rendered}");
    }

    #[test]
    fn parametric_editor_shows_validation_errors_and_side_by_side_bands_narrow() {
        let mut bad = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        bad.parametric_equalizer = Some(vec![eq_band(
            10,
            0.0,
            1.0,
            crate::equalizer::ParametricKind::Peaking,
        )]);
        bad.handle_key(key(KeyCode::Enter));
        bad.handle_key(key(KeyCode::F(2)));
        let rendered = render_with_device(&state(), &bad, WIDTH, HEIGHT);
        assert!(rendered.contains("frequency"), "{rendered}");

        let bands: Vec<_> = (0..10)
            .map(|index| {
                eq_band(
                    1000 + index as u16 * 100,
                    index as f64,
                    1.0,
                    crate::equalizer::ParametricKind::Peaking,
                )
            })
            .collect();
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_info = Some(eq_info(10));
        editor.parametric_equalizer = Some(bands);
        editor.handle_key(key(KeyCode::Enter));
        // Wrap up to the last band.
        editor.handle_key(key(KeyCode::Up));

        let buffer = render_with_device_buffer(&state(), &editor, 40, 16);
        let rendered = buffer_to_string(&buffer);
        for expected in [
            "Band 10/10 · peaking",
            "Freq: 1900 Hz",
            "Gain: +9.0 dB",
            "Q: 1.00",
            "Type: peaking",
            "F2 apply",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("more up"));
        let width = buffer.area().width as usize;
        let rows: Vec<String> = buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        assert!(
            rows.iter()
                .any(|row| row.contains('█') && row.chars().filter(|c| *c == '█').count() >= 2),
            "expected side-by-side colored bars:\n{rendered}"
        );
        assert!(
            rows.iter()
                .any(|row| row.contains('1') && row.contains('2') && row.contains("10")),
            "band labels should share one row:\n{rendered}"
        );

        let wide = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(wide.contains("1000Hz"), "{wide}");
        assert!(wide.contains("1900Hz"), "{wide}");
    }

    #[test]
    fn format_eq_frequency_prefers_exact_hz_and_falls_back_to_khz() {
        assert_eq!(format_eq_frequency(100, 6).as_deref(), Some("100Hz"));
        assert_eq!(format_eq_frequency(1000, 7).as_deref(), Some("1000Hz"));
        assert_eq!(format_eq_frequency(1000, 5).as_deref(), Some("1kHz"));
        assert_eq!(format_eq_frequency(20000, 6).as_deref(), Some("20kHz"));
        assert_eq!(format_eq_frequency(1250, 6).as_deref(), Some("1250Hz"));
        assert_eq!(format_eq_frequency(1250, 5), None);
        assert_eq!(format_eq_frequency(20, 3), None);
    }
}
