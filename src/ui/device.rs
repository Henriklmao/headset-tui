use crate::app::{BT_CALL_VOLUME_MAX, INACTIVE_TIME_MAX, UiState};
use crate::color_picker::{
    ColorPicker, ColorPickerLayout, PICKER_COLS, PICKER_ROWS, contrast_color, palette_color,
};
use crate::device_editor::{
    ButtonModesEditor, DeviceEditor, DeviceRow, DeviceView, ProfileOverlay,
};
use crate::eq_profiles::{EqProfile, validate_custom_profile, validate_parametric_profile};
use crate::headset::Rgb;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::Theme;
use super::footer::FooterHint;
use super::modal::{ModalFrame, ScrollWindow, fit_display_width, wrap_message};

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
        DeviceRow::Volume | DeviceRow::VolumeLimiter | DeviceRow::Anc | DeviceRow::Equalizer => {
            "Audio"
        }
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
    matches!(row, DeviceRow::AncButtonModes | DeviceRow::Equalizer)
}

fn is_read_only(row: DeviceRow) -> bool {
    matches!(row, DeviceRow::Mic | DeviceRow::MicAttached)
}

fn row_action_hint(row: DeviceRow) -> &'static str {
    match row {
        DeviceRow::Volume => "Enter: edit volume 0-128",
        DeviceRow::LightColor => "Enter/Space: choose light color",
        DeviceRow::Lights
        | DeviceRow::NotificationSound
        | DeviceRow::VoicePrompts
        | DeviceRow::VolumeLimiter
        | DeviceRow::RotateToMute
        | DeviceRow::BtWhenPoweredOn => "Enter/Space: toggle",
        DeviceRow::Anc
        | DeviceRow::NoiseFilter
        | DeviceRow::MicMuteLedBrightness
        | DeviceRow::AncStartupMode => "Enter/Space: cycle",
        DeviceRow::AncButtonModes | DeviceRow::Equalizer => "Enter: open",
        DeviceRow::Mic | DeviceRow::MicAttached => "Read-only",
        DeviceRow::MicVolume => "Enter: edit mic volume 0-128",
        DeviceRow::InactiveTime => "Enter: edit inactive time 0-90",
        DeviceRow::BtCallVolume => "Enter: edit BT call volume 0-100",
    }
}

/// Style successful profile operations with the success role and other
/// modal messages as errors.
pub(super) fn message_style(message: &str, theme: &Theme) -> Style {
    if message.starts_with("Saved profile \"")
        || message.starts_with("Loaded profile \"")
        || message.starts_with("Deleted profile \"")
    {
        theme.success()
    } else {
        theme.error()
    }
}

/// Draw the device controls modal centered over the main screen.
pub(super) fn draw_device_modal(
    f: &mut Frame,
    area: Rect,
    state: &UiState,
    editor: &DeviceEditor,
    theme: &Theme,
) {
    let rows = editor.rows();
    let list_entries = device_list_entries(&rows);
    let message = editor.message.as_ref().or(state.last_error.as_ref());
    let estimated_inner_width = usize::from(area.width.saturating_sub(4).min(78).saturating_sub(2));
    let desired_height = match editor.view() {
        DeviceView::List => {
            let message_rows = message
                .map(|message| wrap_message(message, estimated_inner_width).len())
                .unwrap_or(0);
            let content_rows = if rows.is_empty() {
                1
            } else {
                list_entries.len()
            };
            (content_rows as u16)
                .saturating_add(message_rows as u16)
                .saturating_add(5)
        }
        DeviceView::AncButtonModes(_) => {
            let message_rows = message
                .map(|message| wrap_message(message, estimated_inner_width).len())
                .unwrap_or(0);
            let content_rows = 1 + ButtonModesEditor::LABELS.len() + message_rows;
            (content_rows as u16).saturating_add(5)
        }
        DeviceView::EqualizerHub(hub) => {
            let message_rows = message
                .map(|message| wrap_message(message, estimated_inner_width).len())
                .unwrap_or(0);
            let note_rows = if super::equalizer::equalizer_hub_shows_note(message.is_some()) {
                wrap_message(super::equalizer::EQUALIZER_HUB_NOTE, estimated_inner_width).len()
            } else {
                0
            };
            let profile_rows = usize::from(editor.profile_count() > 0);
            let content_rows =
                1 + hub.modes().len().max(1) + profile_rows + message_rows + note_rows;
            u16::try_from(content_rows.saturating_add(5)).unwrap_or(u16::MAX)
        }
        DeviceView::EqualizerCurve(_) | DeviceView::Parametric(_) => 17,
    };
    let desired_height = desired_height.min(area.height);
    let device_name = if editor.device_name.is_empty() {
        "Unknown Device"
    } else {
        editor.device_name.as_str()
    };
    let title = format!(" Device controls — {device_name} ");
    let modal = ModalFrame::new(area, 78, desired_height, title, theme);
    let inner = modal.render(f);
    let inner_width = usize::from(inner.width);
    let message_lines: Vec<Line<'static>> = message
        .map(|message| {
            let style = message_style(message, theme);
            wrap_message(message, inner_width)
                .into_iter()
                .map(|line| Line::from(Span::styled(line, style)))
                .collect()
        })
        .unwrap_or_default();

    if let DeviceView::AncButtonModes(subview) = editor.view() {
        let mut lines = Vec::new();
        lines.push(Line::from(Span::styled(
            "ANC button modes",
            theme.heading(),
        )));
        for (index, label) in ButtonModesEditor::LABELS.iter().enumerate() {
            let line_style = if index == subview.selected() {
                theme.selected()
            } else {
                Style::default()
            };
            let checkbox = if subview.is_checked(index) { "x" } else { " " };
            let text = format!("[{checkbox}] {label}");
            let padded = format!("{text:<width$}", width = inner_width);
            lines.push(Line::from(Span::styled(padded, line_style)));
        }
        lines.extend(message_lines.iter().cloned());
        f.render_widget(Paragraph::new(lines), inner);
        return;
    }

    let lines = match editor.view() {
        DeviceView::List => {
            device_list_lines(inner, editor, &rows, &list_entries, &message_lines, theme)
        }
        DeviceView::EqualizerHub(hub) => {
            super::equalizer::equalizer_hub_lines(inner, editor, hub, &message_lines, theme)
        }
        DeviceView::EqualizerCurve(custom) => {
            super::equalizer::custom_equalizer_lines(inner, editor, custom, &message_lines, theme)
        }
        DeviceView::Parametric(param) => super::equalizer::parametric_equalizer_lines(
            inner,
            editor,
            param,
            &message_lines,
            theme,
        ),
        DeviceView::AncButtonModes(_) => unreachable!("handled above"),
    };

    f.render_widget(Paragraph::new(lines), inner);

    match editor.view() {
        DeviceView::EqualizerCurve(custom) => {
            if let Some(overlay) = custom.profile_overlay() {
                draw_profile_overlay(
                    f,
                    area,
                    editor,
                    overlay,
                    |name, profile| validate_custom_profile(name, profile, &custom.info).is_ok(),
                    theme,
                );
            }
        }
        DeviceView::Parametric(param) => {
            if let Some(overlay) = param.profile_overlay() {
                draw_profile_overlay(
                    f,
                    area,
                    editor,
                    overlay,
                    |name, profile| {
                        validate_parametric_profile(name, profile, param.info.as_ref()).is_ok()
                    },
                    theme,
                );
            }
        }
        _ => {}
    }

    if editor.is_color_picker_open()
        && let Some(picker) = editor.color_picker()
    {
        draw_light_color_picker(f, area, picker, theme);
    }
}

fn swatch_cell_style(color: Rgb, selected: bool, theme: &Theme) -> Style {
    if selected {
        if theme.colors_enabled() {
            let contrast = contrast_color(color);
            Style::default()
                .fg(Color::Rgb(contrast.r, contrast.g, contrast.b))
                .bg(Color::Rgb(color.r, color.g, color.b))
                .add_modifier(theme.selected().add_modifier)
        } else {
            theme.selected()
        }
    } else if theme.colors_enabled() {
        // Unselected swatches render a full-block glyph, so the terminal
        // paints the foreground color across the cell. Keep the background
        // transparent and put the palette RGB on the foreground.
        Style::default().fg(Color::Rgb(color.r, color.g, color.b))
    } else {
        Style::default()
    }
}

fn preview_swatch_span(color: Rgb, width: usize, theme: &Theme) -> Span<'static> {
    let hex = format!("#{}", color.to_hex());
    if theme.colors_enabled() {
        let contrast = contrast_color(color);
        let style = Style::default()
            .fg(Color::Rgb(contrast.r, contrast.g, contrast.b))
            .bg(Color::Rgb(color.r, color.g, color.b));
        Span::styled(format!("{hex:^width$}"), style)
    } else {
        Span::raw(format!("[{hex}]"))
    }
}

fn light_color_picker_preview_line(
    picker: &ColorPicker,
    inner_width: usize,
    theme: &Theme,
) -> Line<'static> {
    let (prefix, swatch_color, spaced) = if picker.is_hex_mode() {
        (
            format!("Hex #[{}_]", picker.hex_buffer()),
            picker.hex_preview(),
            true,
        )
    } else {
        (
            "Preview ".to_string(),
            Some(picker.highlighted_color()),
            false,
        )
    };
    let prefix_width = prefix.chars().count();
    let separator = usize::from(spaced && swatch_color.is_some());
    let rendered_swatch_width = match swatch_color {
        Some(_) if theme.colors_enabled() => {
            inner_width.saturating_sub(prefix_width + separator).min(18)
        }
        Some(_) => 9,
        None => 0,
    };
    let total_width = prefix_width + separator + rendered_swatch_width;
    let pad = inner_width.saturating_sub(total_width) / 2;
    let mut spans = Vec::new();
    if pad > 0 {
        spans.push(Span::raw(" ".repeat(pad)));
    }
    spans.push(Span::raw(prefix));
    if spaced && swatch_color.is_some() {
        spans.push(Span::raw(" "));
    }
    if let Some(color) = swatch_color {
        spans.push(preview_swatch_span(color, rendered_swatch_width, theme));
    }
    Line::from(spans)
}

fn light_color_picker_grid_line(
    row: usize,
    layout: &ColorPickerLayout,
    picker: &ColorPicker,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = Vec::new();
    if layout.grid_pad > 0 {
        spans.push(Span::raw(" ".repeat(usize::from(layout.grid_pad))));
    }
    let selected_row = row == picker.row();
    if selected_row {
        spans.push(Span::styled("›".to_string(), theme.selected()));
    } else {
        spans.push(Span::raw(" "));
    }
    for column in 0..PICKER_COLS {
        let selected = selected_row && column == picker.col();
        let color = palette_color(row, column);
        let glyph = if selected { "▓▓▓" } else { "███" };
        spans.push(Span::styled(
            glyph.to_string(),
            swatch_cell_style(color, selected, theme),
        ));
        if column + 1 < PICKER_COLS {
            spans.push(Span::raw(" "));
        }
    }
    Line::from(spans)
}

fn draw_light_color_picker(f: &mut Frame, area: Rect, picker: &ColorPicker, theme: &Theme) {
    let layout = ColorPickerLayout::new(area);
    let modal = ModalFrame::from_rect(layout.modal, " Light color ", theme);
    let inner = modal.render(f);
    debug_assert_eq!(inner, layout.inner);
    let inner_width = usize::from(layout.inner.width);
    let inner_height = usize::from(layout.inner.height);
    let mut lines = vec![Line::default(); inner_height];
    let preview_row = usize::from(layout.preview_row);
    if preview_row < inner_height {
        lines[preview_row] = light_color_picker_preview_line(picker, inner_width, theme);
    }
    for row in 0..PICKER_ROWS {
        let line_index = usize::from(layout.grid_row) + row;
        if line_index < inner_height {
            lines[line_index] = light_color_picker_grid_line(row, &layout, picker, theme);
        }
    }
    if let Some(error) = picker.error() {
        let error_row = usize::from(layout.error_row);
        if error_row < inner_height {
            let text: String = error.chars().take(inner_width).collect();
            let pad = inner_width.saturating_sub(text.chars().count()) / 2;
            let mut spans = Vec::new();
            if pad > 0 {
                spans.push(Span::raw(" ".repeat(pad)));
            }
            spans.push(Span::styled(text, theme.error()));
            lines[error_row] = Line::from(spans);
        }
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_profile_overlay<F>(
    f: &mut Frame,
    area: Rect,
    editor: &DeviceEditor,
    overlay: &ProfileOverlay,
    compatible: F,
    theme: &Theme,
) where
    F: Fn(&str, &EqProfile) -> bool,
{
    let entries = editor.device_profiles();
    let estimated_inner_width = usize::from(area.width.saturating_sub(4).min(60).saturating_sub(2));
    let confirm_rows = overlay
        .delete_confirm()
        .map(|name| {
            wrap_message(
                &format!("Delete profile \"{name}\"?"),
                estimated_inner_width,
            )
            .len()
        })
        .unwrap_or(0);
    let message_rows = editor
        .message
        .as_deref()
        .map(|message| wrap_message(message, estimated_inner_width).len())
        .unwrap_or(0);
    let list_rows = entries.len().max(1);
    let bottom_rows = confirm_rows + message_rows;
    let max_height = usize::from(area.height).max(3);
    let desired_height = list_rows
        .saturating_add(bottom_rows)
        .saturating_add(2)
        .min(max_height) as u16;
    let title = format!(" Saved profiles ({}) ", entries.len());
    let modal = ModalFrame::new(area, 60, desired_height, title, theme);
    let inner = modal.render(f);
    let inner_width = usize::from(inner.width);
    let inner_height = usize::from(inner.height);

    let confirm_lines: Vec<String> = overlay
        .delete_confirm()
        .map(|name| wrap_message(&format!("Delete profile \"{name}\"?"), inner_width))
        .unwrap_or_default();
    let bottom_fixed = confirm_lines.len();
    let list_reserve = 1usize.min(inner_height.saturating_sub(bottom_fixed));
    let message_budget = inner_height.saturating_sub(bottom_fixed + list_reserve);
    let message_lines: Vec<String> = editor
        .message
        .as_deref()
        .map(|message| wrap_message(message, inner_width))
        .unwrap_or_default()
        .into_iter()
        .take(message_budget)
        .collect();
    let bottom_rows = confirm_lines.len() + message_lines.len();
    let list_height = inner_height.saturating_sub(bottom_rows);

    let mut lines: Vec<Line<'static>> = Vec::new();
    if list_height > 0 {
        if entries.is_empty() {
            lines.push(Line::from(Span::styled("No saved profiles", theme.muted())));
        } else {
            let selected = overlay.selected().min(entries.len() - 1);
            let scroll = ScrollWindow::new(entries.len(), selected, list_height);
            let indicator_style = theme.muted();
            if let Some(indicator) = scroll.up_indicator(indicator_style) {
                lines.push(indicator);
            }
            for (index, (name, profile)) in entries
                .iter()
                .enumerate()
                .skip(scroll.start)
                .take(scroll.end - scroll.start)
            {
                let is_compatible = compatible(name, profile);
                let marker = if is_compatible { "  " } else { "! " };
                let text = format!("{marker}{name} ({})", profile.summary());
                let padded = fit_display_width(&text, inner_width);
                let style = if index == selected {
                    theme.selected()
                } else if is_compatible {
                    Style::default()
                } else {
                    theme.read_only()
                };
                lines.push(Line::from(Span::styled(padded, style)));
            }
            if let Some(indicator) = scroll.down_indicator(indicator_style) {
                lines.push(indicator);
            }
        }
    }
    for line in confirm_lines {
        lines.push(Line::from(Span::styled(line, theme.warning())));
    }
    let overlay_message_style = editor
        .message
        .as_deref()
        .map(|message| message_style(message, theme))
        .unwrap_or_else(|| theme.error());
    for line in message_lines {
        lines.push(Line::from(Span::styled(line, overlay_message_style)));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn device_list_lines(
    inner: Rect,
    editor: &DeviceEditor,
    rows: &[DeviceRow],
    entries: &[DeviceListEntry],
    message_lines: &[Line<'static>],
    theme: &Theme,
) -> Vec<Line<'static>> {
    let inner_width = usize::from(inner.width);
    let list_height = usize::from(inner.height).saturating_sub(message_lines.len());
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
    let indicator_style = theme.muted();
    let heading_style = theme.heading();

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
                theme.selected()
            } else if is_read_only(row) {
                theme.read_only()
            } else {
                Style::default()
            };

            let text = match row {
                DeviceRow::Lights => {
                    format!("Lights: {}", if editor.lights_on { "On" } else { "Off" })
                }
                DeviceRow::LightColor => {
                    format!("Light color: #{}", editor.current_light_color())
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
                DeviceRow::Equalizer => {
                    format!("Equalizer: {}", editor.equalizer_label())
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

    lines.extend(message_lines.iter().cloned());
    lines
}

/// Dynamic footer hints for the active device modal state.
pub(super) fn footer_hints(editor: &DeviceEditor) -> Vec<FooterHint> {
    match editor.view() {
        DeviceView::AncButtonModes(_) => vec![
            FooterHint::optional("↑/↓/Tab select"),
            FooterHint::essential("Enter/Space toggle"),
            FooterHint::essential("F2 save"),
            FooterHint::essential("Esc cancel"),
        ],
        DeviceView::EqualizerHub(_) => super::equalizer::hub_footer_hints(),
        DeviceView::EqualizerCurve(custom) => super::equalizer::custom_footer_hints(custom),
        DeviceView::Parametric(param) => super::equalizer::parametric_footer_hints(param),
        DeviceView::List => {
            if let Some(picker) = editor.color_picker() {
                return light_color_picker_footer_hints(picker);
            }
            if let Some(row) = editor.numeric_edit_row() {
                let (label, range) = match row {
                    DeviceRow::Volume => ("Volume edit", "digits 0-128"),
                    DeviceRow::MicVolume => ("Mic volume edit", "digits 0-128"),
                    DeviceRow::InactiveTime => ("Inactive time edit", "digits 0-90"),
                    DeviceRow::BtCallVolume => ("BT call volume edit", "digits 0-100"),
                    _ => return Vec::new(),
                };
                return vec![
                    FooterHint::essential(label),
                    FooterHint::optional(range),
                    FooterHint::essential("Enter confirm"),
                    FooterHint::essential("Esc cancel edit"),
                ];
            }
            let context = editor
                .selected_row()
                .map(row_action_hint)
                .unwrap_or("No controls available");
            vec![
                FooterHint::essential(context),
                FooterHint::optional("↑/↓/Tab select"),
                FooterHint::optional("PgUp/PgDn page"),
                FooterHint::essential("Esc close"),
            ]
        }
    }
}

fn light_color_picker_footer_hints(picker: &ColorPicker) -> Vec<FooterHint> {
    if picker.is_hex_mode() {
        let enter = if picker.error().is_some() {
            "Enter retry"
        } else {
            "Enter apply"
        };
        vec![
            FooterHint::optional("Hex #RRGGBB"),
            FooterHint::essential(enter),
            FooterHint::essential("Tab grid"),
            FooterHint::essential("Esc cancel"),
        ]
    } else {
        vec![
            FooterHint::optional("←→↑↓ select"),
            FooterHint::essential("Enter/Space apply"),
            FooterHint::essential("Tab hex"),
            FooterHint::essential("Esc cancel"),
            FooterHint::optional("mouse click"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{
        HEIGHT, LONG_ERROR, WIDE_WIDTH, WIDTH, assert_cell_style, assert_wrapped_text,
        compact_text, eq_band, eq_info, key, render_with_device, render_with_device_buffer, state,
        theme,
    };
    use crossterm::event::KeyCode;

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
            "Equalizer: preset · bass (2/2)",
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
        assert!(
            rendered.contains("Equalizer: preset · Preset 1 (1/3)"),
            "{rendered}"
        );

        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Preset 1 (1/3)"), "{rendered}");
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

    fn open_light_color_picker(editor: &mut DeviceEditor) {
        let index = editor
            .rows()
            .iter()
            .position(|row| *row == DeviceRow::LightColor)
            .expect("light color row exists");
        editor.handle_key(key(KeyCode::Home));
        for _ in 0..index {
            editor.handle_key(key(KeyCode::Down));
        }
        assert_eq!(editor.selected_row(), Some(DeviceRow::LightColor));
        editor.handle_key(key(KeyCode::Enter));
        assert!(editor.is_color_picker_open());
    }

    fn render_device_with_theme(
        editor: &DeviceEditor,
        width: u16,
        height: u16,
        theme: &Theme,
    ) -> ratatui::buffer::Buffer {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                crate::ui::draw_with_device(
                    frame,
                    &state(),
                    &crate::config::KeyConfig::default(),
                    None,
                    Some(editor),
                    theme,
                );
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn light_color_picker_renders_at_supported_sizes_without_overflow() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );
        open_light_color_picker(&mut editor);
        for (width, height) in [(40u16, 12u16), (40, 16), (80, 24), (120, 24)] {
            let buffer = render_with_device_buffer(&state(), &editor, width, height);
            let rendered = crate::ui::tests::buffer_to_string(&buffer);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            for expected in ["Light color", "Preview", "#ffffff", "›", "▓▓▓", "███"] {
                assert!(
                    rendered.contains(expected),
                    "{width}x{height} missing {expected:?}:\n{rendered}"
                );
            }
            assert_eq!(rendered.matches("▓▓▓").count(), 1, "{rendered}");
            assert!(
                rendered.contains("›███ ███ ███ ███ ███ ███ ███ ▓▓▓"),
                "{rendered}"
            );
            assert!(
                rendered
                    .lines()
                    .filter(|line| line.contains("███") || line.contains("▓▓▓"))
                    .count()
                    >= 5,
                "all five grid rows should be rendered:\n{rendered}"
            );
            assert!(
                rendered.contains("Enter/Space apply"),
                "picker hints should render in the main footer:\n{rendered}"
            );
        }
    }

    #[test]
    fn light_color_picker_preview_updates_on_navigation_and_hover_state() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );
        open_light_color_picker(&mut editor);
        let initial = render_with_device(&state(), &editor, 120, 24);
        assert!(initial.contains("#ffffff"), "{initial}");

        editor.handle_key(key(KeyCode::Home));
        let black = render_with_device(&state(), &editor, 120, 24);
        assert!(black.contains("Preview"), "{black}");
        assert!(black.contains("#000000"), "{black}");
        assert!(!black.contains("#ffffff"), "{black}");

        editor.handle_key(key(KeyCode::Down));
        editor.handle_key(key(KeyCode::Down));
        let red = render_with_device(&state(), &editor, 120, 24);
        assert!(red.contains("#ff0000"), "{red}");
        assert!(red.contains("›"), "{red}");

        editor.handle_key(key(KeyCode::Right));
        let orange = render_with_device(&state(), &editor, 120, 24);
        assert!(orange.contains("#ff8000"), "{orange}");
    }

    #[test]
    fn light_color_picker_hex_mode_shows_buffer_preview_and_error() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );
        open_light_color_picker(&mut editor);
        editor.handle_key(key(KeyCode::Tab));
        let prefill = render_with_device(&state(), &editor, 120, 24);
        assert!(prefill.contains("Hex #[ffffff_]"), "{prefill}");
        assert!(prefill.contains("#ffffff"), "{prefill}");

        editor.handle_key(key(KeyCode::Char('1')));
        editor.handle_key(key(KeyCode::Enter));
        for (width, height) in [(40u16, 12u16), (40, 16), (80, 24), (120, 24)] {
            let rendered = render_with_device(&state(), &editor, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(
                rendered.contains("Hex #[1_]"),
                "{width}x{height}:\n{rendered}"
            );
            assert!(
                rendered.contains(crate::device_editor::LIGHT_COLOR_ERROR),
                "{width}x{height}:\n{rendered}"
            );
        }

        editor.handle_key(key(KeyCode::Char('2')));
        editor.handle_key(key(KeyCode::Char('3')));
        editor.handle_key(key(KeyCode::Char('4')));
        editor.handle_key(key(KeyCode::Char('5')));
        editor.handle_key(key(KeyCode::Char('6')));
        let valid = render_with_device(&state(), &editor, 120, 24);
        assert!(valid.contains("Hex #[123456_]"), "{valid}");
        assert!(valid.contains("#123456"), "{valid}");
        assert!(
            !valid.contains(crate::device_editor::LIGHT_COLOR_ERROR),
            "{valid}"
        );
    }

    #[test]
    fn light_color_picker_uses_rgb_swatches_and_contrast_text() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );
        open_light_color_picker(&mut editor);
        let theme = theme();
        let buffer = render_device_with_theme(&editor, 120, 24, &theme);
        let preview = crate::ui::tests::cell_at(&buffer, "#ffffff");
        assert_eq!(preview.bg, Color::Rgb(255, 255, 255));
        assert_eq!(preview.fg, Color::Rgb(0, 0, 0));

        let layout =
            ColorPickerLayout::new(crate::ui::device_overlay_area(&editor, &state(), 120, 24));
        let cell_at_grid = |row: usize, column: usize| {
            let x = layout.grid_x + 1 + column as u16 * 4;
            let y = layout.grid_y + row as u16;
            &buffer[(x, y)]
        };
        for row in 0..crate::color_picker::PICKER_ROWS {
            for column in 0..crate::color_picker::PICKER_COLS {
                let expected = crate::color_picker::palette_color(row, column);
                let cell = cell_at_grid(row, column);
                let expected_rgb = Color::Rgb(expected.r, expected.g, expected.b);
                let selected = row == 0 && column == 7;
                if selected {
                    let contrast = crate::color_picker::contrast_color(expected);
                    assert_eq!(cell.symbol(), "▓");
                    assert_eq!(cell.bg, expected_rgb);
                    assert_eq!(cell.fg, Color::Rgb(contrast.r, contrast.g, contrast.b));
                    assert!(cell.modifier.contains(ratatui::style::Modifier::REVERSED));
                    assert!(cell.modifier.contains(ratatui::style::Modifier::BOLD));
                } else {
                    assert_eq!(cell.symbol(), "█");
                    assert_eq!(
                        cell.fg, expected_rgb,
                        "row {row} column {column} should show its palette RGB"
                    );
                    assert_eq!(
                        cell.bg,
                        Color::Reset,
                        "unselected full-block swatch should have a transparent background"
                    );
                    let contrast = crate::color_picker::contrast_color(expected);
                    assert!(
                        cell.fg != Color::Rgb(contrast.r, contrast.g, contrast.b)
                            || contrast == expected,
                        "row {row} column {column} rendered contrast color instead of palette RGB"
                    );
                }
            }
        }

        // Selecting another palette entry keeps the actual RGB plus contrast
        // and selection cues.
        editor.handle_key(key(KeyCode::Home));
        editor.handle_key(key(KeyCode::Down));
        editor.handle_key(key(KeyCode::Down));
        let buffer = render_device_with_theme(&editor, 120, 24, &theme);
        let layout =
            ColorPickerLayout::new(crate::ui::device_overlay_area(&editor, &state(), 120, 24));
        let selected_x = layout.grid_x + 1;
        let selected_y = layout.grid_y + 2;
        let selected = &buffer[(selected_x, selected_y)];
        assert_eq!(selected.symbol(), "▓");
        assert_eq!(selected.bg, Color::Rgb(255, 0, 0));
        assert_eq!(selected.fg, Color::Rgb(255, 255, 255));
        assert!(
            selected
                .modifier
                .contains(ratatui::style::Modifier::REVERSED)
        );
        assert!(selected.modifier.contains(ratatui::style::Modifier::BOLD));
        let unselected_orange = &buffer[(selected_x + 4, selected_y)];
        assert_eq!(unselected_orange.symbol(), "█");
        assert_eq!(unselected_orange.fg, Color::Rgb(255, 128, 0));
        assert_eq!(unselected_orange.bg, Color::Reset);
    }

    #[test]
    fn light_color_picker_no_color_omits_rgb_and_keeps_glyph_cues() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );
        open_light_color_picker(&mut editor);
        let theme = Theme::no_color();
        let buffer = render_device_with_theme(&editor, 120, 24, &theme);
        let rendered = crate::ui::tests::buffer_to_string(&buffer);
        for expected in [
            "Light color",
            "Preview",
            "[#ffffff]",
            "›",
            "▓▓▓",
            "███",
            "Enter/Space apply",
            "Esc cancel",
        ] {
            assert!(rendered.contains(expected), "{expected:?}:\n{rendered}");
        }
        for cell in buffer.content() {
            assert!(
                !matches!(cell.fg, Color::Rgb(_, _, _)),
                "NO_COLOR must not emit RGB foreground: {cell:?}"
            );
            assert!(
                !matches!(cell.bg, Color::Rgb(_, _, _)),
                "NO_COLOR must not emit RGB background: {cell:?}"
            );
        }
        let selected = crate::ui::tests::cell_at(&buffer, "▓");
        assert_eq!(selected.fg, Color::Reset);
        assert_eq!(selected.bg, Color::Reset);
        assert!(
            selected
                .modifier
                .contains(ratatui::style::Modifier::REVERSED)
        );
        assert!(selected.modifier.contains(ratatui::style::Modifier::BOLD));
        let gutter = crate::ui::tests::cell_at(&buffer, "›");
        assert_eq!(gutter.fg, Color::Reset);
        assert_eq!(gutter.bg, Color::Reset);
        assert!(gutter.modifier.contains(ratatui::style::Modifier::REVERSED));
        let footer_hint = crate::ui::tests::cell_at(&buffer, "Enter/Space apply");
        assert_eq!(footer_hint.fg, Color::Reset);
        assert_eq!(footer_hint.bg, Color::Reset);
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
        assert!(rendered.contains("Light color"), "{rendered}");
        assert!(rendered.contains("Preview"), "{rendered}");
        assert!(rendered.contains("▓▓▓"), "{rendered}");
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

        select_device_row(&mut editor, DeviceRow::Equalizer);
        let rendered = render_with_device(&state(), &editor, 40, 16);
        assert!(
            rendered.contains("Equalizer: preset · flat (1/1)"),
            "{rendered}"
        );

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
        for expected in [
            "↑/↓/Tab select",
            "Enter/Space toggle",
            "F2 save",
            "Esc cancel",
        ] {
            assert!(
                compact_text(&rendered).contains(&compact_text(expected)),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(
            !rendered
                .lines()
                .any(|line| line.trim_start().starts_with('•')),
            "{rendered}"
        );

        let editor =
            DeviceEditor::new("Test Device", vec!["lights".to_string()], None, None, false);
        let rendered = render_with_device(&state(), &editor, 40, 16);
        for expected in [
            "Enter/Space: toggle",
            "↑/↓/Tab select",
            "PgUp/PgDn page",
            "Esc close",
        ] {
            assert!(
                compact_text(&rendered).contains(&compact_text(expected)),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(
            !rendered
                .lines()
                .any(|line| line.trim_start().starts_with('•')),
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
        for expected in ["Volume limiter: Off", "Equalizer: preset · flat (1/2)"] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        editor.volume_limiter = true;
        editor.equalizer_mode = Some(crate::equalizer::EqualizerMode::Custom);
        editor.equalizer_curve = Some(vec![0.0; 3]);
        editor.parametric_equalizer = Some(vec![
            eq_band(100, 2.0, 1.0, crate::equalizer::ParametricKind::LowShelf),
            eq_band(1000, 0.0, 1.0, crate::equalizer::ParametricKind::Peaking),
        ]);
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        for expected in ["Volume limiter: On", "Equalizer: custom (3 bands)"] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        editor.equalizer_mode = Some(crate::equalizer::EqualizerMode::Parametric);
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(
            rendered.contains("Equalizer: parametric (2 bands)"),
            "{rendered}"
        );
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
            rendered.contains("Enter/Space: choose light color"),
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
            (DeviceRow::LightColor, "Enter/Space: choose light color"),
            (DeviceRow::NotificationSound, "Enter/Space: toggle"),
            (DeviceRow::VoicePrompts, "Enter/Space: toggle"),
            (DeviceRow::Volume, "Enter: edit volume 0-128"),
            (DeviceRow::VolumeLimiter, "Enter/Space: toggle"),
            (DeviceRow::Anc, "Enter/Space: cycle"),
            (DeviceRow::Equalizer, "Enter: open"),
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
            "Equalizer: preset · Preset 1 (1/1) ›",
            "Mic: unmuted (read-only)",
            "Mic attached: yes (read-only)",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        let buffer = render_with_device_buffer(&state(), &editor, WIDTH, 40);
        assert_cell_style(&buffer, "Mic: unmuted (read-only)", theme().read_only());

        let mut selected = all_capabilities_editor();
        select_device_row(&mut selected, DeviceRow::Mic);
        let buffer = render_with_device_buffer(&state(), &selected, WIDTH, 40);
        assert_cell_style(&buffer, "Mic: unmuted (read-only)", theme().selected());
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
        for expected in ["↑/↓/Tab select", "PgUp/PgDn page", "Esc close"] {
            assert!(
                compact_text(&rendered).contains(&compact_text(expected)),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(
            !rendered
                .lines()
                .any(|line| line.trim_start().starts_with('•')),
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
        for expected in ["↑/↓/Tab select", "PgUp/PgDn page", "Esc close"] {
            assert!(
                compact_text(&rendered).contains(&compact_text(expected)),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(
            !rendered
                .lines()
                .any(|line| line.trim_start().starts_with('•')),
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
        assert!(rendered.contains("▼ 11"), "{rendered}");
        assert!(!rendered.contains("▲ "), "{rendered}");
        assert!(!rendered.contains("more down"), "{rendered}");

        editor.handle_key(key(KeyCode::PageDown));
        assert_eq!(editor.selected(), 5);
        editor.handle_key(key(KeyCode::PageDown));
        assert_eq!(editor.selected(), 10);
        let rendered = render_with_device(&state(), &editor, 40, 16);
        assert!(rendered.contains("Mic volume: 64/128"), "{rendered}");
        assert!(rendered.contains("▲ 4"), "{rendered}");
        assert!(rendered.contains("▼ 8"), "{rendered}");
        assert!(!rendered.contains("more up"), "{rendered}");

        editor.handle_key(key(KeyCode::PageUp));
        editor.handle_key(key(KeyCode::PageUp));
        assert_eq!(editor.selected(), 0);
        let rendered = render_with_device(&state(), &editor, 40, 16);
        assert!(rendered.contains("▼ 11"), "{rendered}");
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
        assert!(rendered.contains("▼ 11"), "{rendered}");
        assert!(!rendered.contains("▼ 24"), "{rendered}");
        assert!(!rendered.contains("▲ "), "{rendered}");
    }

    fn profile_overlay_editor(
        custom: bool,
        profiles: crate::eq_profiles::EqProfiles,
    ) -> DeviceEditor {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![if custom {
                "equalizer".to_string()
            } else {
                "parametric equalizer".to_string()
            }],
            None,
            None,
            false,
        );
        editor.equalizer_info = Some(eq_info(3));
        if custom {
            editor.equalizer_curve = Some(vec![0.0; 3]);
        } else {
            editor.parametric_equalizer = Some(vec![eq_band(
                1000,
                0.0,
                1.0,
                crate::equalizer::ParametricKind::Peaking,
            )]);
        }
        editor.set_profiles("unknown", profiles);
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::F(6)));
        editor
    }

    fn overlay_profiles() -> crate::eq_profiles::EqProfiles {
        let mut profiles = crate::eq_profiles::EqProfiles::default();
        profiles.insert(
            "unknown",
            "Bass".to_string(),
            crate::eq_profiles::EqProfile::Custom(vec![4.0, -2.0, 1.0]),
        );
        profiles.insert(
            "unknown",
            "Vocal".to_string(),
            crate::eq_profiles::EqProfile::Parametric(vec![eq_band(
                250,
                -2.0,
                1.0,
                crate::equalizer::ParametricKind::LowShelf,
            )]),
        );
        profiles.insert(
            "unknown",
            "A very long profile name that still fits".to_string(),
            crate::eq_profiles::EqProfile::Custom(vec![0.0; 3]),
        );
        profiles
    }

    #[test]
    fn profile_overlay_renders_list_markers_and_footer_without_overflow() {
        let mut editor = profile_overlay_editor(true, overlay_profiles());
        editor.handle_key(key(KeyCode::Down));
        for (width, height) in [(40u16, 12u16), (40, 16), (120, 24)] {
            let buffer = render_with_device_buffer(&state(), &editor, width, height);
            let rendered = crate::ui::tests::buffer_to_string(&buffer);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            for expected in [
                "Saved profiles (3)",
                "Bass (custom",
                "Vocal (parametric",
                "A very long profile name",
            ] {
                assert!(
                    rendered.contains(expected),
                    "{width}x{height} missing {expected:?}:\n{rendered}"
                );
            }
            let compact = compact_text(&rendered);
            for expected in ["↑/↓ select", "Enter load", "d delete", "Esc close"] {
                assert!(
                    compact.contains(&compact_text(expected)),
                    "{width}x{height} missing {expected:?}:\n{rendered}"
                );
            }
            assert!(
                !rendered
                    .lines()
                    .any(|line| line.trim_start().starts_with('•')),
                "{width}x{height}:\n{rendered}"
            );
            if width == WIDTH {
                assert_cell_style(&buffer, "Bass (custom", theme().selected());
                assert_cell_style(&buffer, "Vocal (parametric", theme().read_only());
                assert_cell_style(&buffer, "Enter load", theme().muted());
            }
            assert!(
                rendered.lines().any(|line| line.contains("! Vocal")),
                "incompatible profile marker missing:\n{rendered}"
            );
        }

        editor.handle_key(key(KeyCode::Char('d')));
        for (width, height) in [(40u16, 12u16), (40, 16), (120, 24)] {
            let buffer = render_with_device_buffer(&state(), &editor, width, height);
            let rendered = crate::ui::tests::buffer_to_string(&buffer);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(
                rendered.contains("Delete profile \"Bass\"?"),
                "{width}x{height}:\n{rendered}"
            );
            for expected in ["Enter/y delete", "Esc/n cancel"] {
                assert!(
                    compact_text(&rendered).contains(&compact_text(expected)),
                    "{width}x{height} missing {expected:?}:\n{rendered}"
                );
            }
            if width == WIDTH {
                assert_cell_style(&buffer, "Delete profile", theme().warning());
            }
        }
    }

    #[test]
    fn profile_overlay_renders_param_compatibility_and_empty_state() {
        let editor = profile_overlay_editor(false, overlay_profiles());
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("! Bass"), "{rendered}");
        assert!(rendered.contains("  Vocal (parametric"), "{rendered}");
        assert!(rendered.contains("A very long profile name"), "{rendered}");

        let mut empty = profile_overlay_editor(true, crate::eq_profiles::EqProfiles::default());
        for (width, height) in [(40u16, 12u16), (120, 24)] {
            let rendered = render_with_device(&state(), &empty, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height}:\n{rendered}"
            );
            assert!(rendered.contains("Saved profiles (0)"), "{rendered}");
            assert!(rendered.contains("No saved profiles"), "{rendered}");
        }

        empty.message = Some(LONG_ERROR.to_string());
        let rendered = render_with_device(&state(), &empty, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        assert_wrapped_text(&rendered, LONG_ERROR);
        assert!(
            compact_text(&rendered).contains(&compact_text("Esc close")),
            "{rendered}"
        );
    }

    #[test]
    fn profile_overlay_uses_selected_and_read_only_roles_without_color() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let mut editor = profile_overlay_editor(true, overlay_profiles());
        editor.handle_key(key(KeyCode::Down));
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        let theme = Theme::no_color();
        terminal
            .draw(|frame| {
                draw_device_modal(frame, frame.area(), &state(), &editor, &theme);
            })
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        let rendered = crate::ui::tests::buffer_to_string(&buffer);
        assert!(rendered.contains("Saved profiles (3)"), "{rendered}");
        let selected = crate::ui::tests::cell_at(&buffer, "Bass (custom");
        assert_eq!(selected.fg, ratatui::style::Color::Reset);
        assert_eq!(selected.bg, ratatui::style::Color::Reset);
        assert!(
            selected
                .modifier
                .contains(ratatui::style::Modifier::REVERSED)
        );
        let incompatible = crate::ui::tests::cell_at(&buffer, "Vocal (parametric");
        assert_eq!(incompatible.fg, ratatui::style::Color::Reset);
        assert_eq!(incompatible.bg, ratatui::style::Color::Reset);
        assert!(
            incompatible
                .modifier
                .contains(ratatui::style::Modifier::DIM)
        );
    }

    #[test]
    fn profile_overlay_reserves_selected_row_and_hint_with_long_error_at_40x12() {
        let mut editor = profile_overlay_editor(true, overlay_profiles());
        editor.handle_key(key(KeyCode::Down));
        editor.message = Some(format!("{LONG_ERROR} {LONG_ERROR}"));
        let rendered = render_with_device(&state(), &editor, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        assert!(rendered.contains("Saved profiles (3)"), "{rendered}");
        assert!(rendered.contains("Bass (custom"), "{rendered}");
        let compact = compact_text(&rendered);
        for expected in ["↑/↓ select", "Enter load", "d delete", "Esc close"] {
            assert!(
                compact.contains(&compact_text(expected)),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(
            !rendered
                .lines()
                .any(|line| line.trim_start().starts_with('•')),
            "{rendered}"
        );
    }

    #[test]
    fn profile_overlay_scrolls_with_many_profiles_at_40x12_and_40x16() {
        let mut profiles = crate::eq_profiles::EqProfiles::default();
        for index in 1..=12 {
            profiles.insert(
                "unknown",
                format!("Profile {index:02}"),
                crate::eq_profiles::EqProfile::Custom(vec![0.0; 3]),
            );
        }
        for (width, height) in [(40u16, 12u16), (40, 16)] {
            let mut editor = profile_overlay_editor(true, profiles.clone());
            let rendered = render_with_device(&state(), &editor, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(rendered.contains("Saved profiles (12)"), "{rendered}");
            assert!(rendered.contains("Profile 01"), "{rendered}");
            assert!(rendered.contains("▼ "), "{rendered}");
            assert!(!rendered.contains("▲ "), "{rendered}");

            editor.handle_key(key(KeyCode::End));
            let rendered = render_with_device(&state(), &editor, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(rendered.contains("Profile 12"), "{rendered}");
            assert!(rendered.contains("▲ "), "{rendered}");
            assert!(!rendered.contains("▼ "), "{rendered}");
        }
    }

    #[test]
    fn profile_overlay_handles_wide_unicode_names_at_40x12() {
        let wide_name = "低音增强超长名称测试一二三四五六七八九十";
        let mut profiles = crate::eq_profiles::EqProfiles::default();
        profiles.insert(
            "unknown",
            wide_name.to_string(),
            crate::eq_profiles::EqProfile::Custom(vec![0.0; 3]),
        );
        profiles.insert(
            "unknown",
            "Short".to_string(),
            crate::eq_profiles::EqProfile::Custom(vec![0.0; 3]),
        );
        for (width, height) in [(40u16, 12u16), (40, 16)] {
            let editor = profile_overlay_editor(true, profiles.clone());
            let rendered = render_with_device(&state(), &editor, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(rendered.contains("Saved profiles (2)"), "{rendered}");
            assert!(rendered.contains("低"), "{rendered}");
            assert!(rendered.contains("六"), "{rendered}");
            assert!(!rendered.contains("七"), "{rendered}");
            assert!(rendered.contains("Short"), "{rendered}");
        }
    }

    #[test]
    fn device_modal_and_overlay_style_success_messages_with_success_role() {
        let mut editor = all_capabilities_editor();
        for message in [
            "Saved profile \"Bass\"",
            "Loaded profile \"Bass\"",
            "Deleted profile \"Bass\"",
        ] {
            editor.message = Some(message.to_string());
            let buffer = render_with_device_buffer(&state(), &editor, WIDTH, HEIGHT);
            let prefix = &message[..13];
            assert_cell_style(&buffer, prefix, theme().success());
        }
        editor.message = Some("Could not save profile \"Bass\": disk full".to_string());
        let buffer = render_with_device_buffer(&state(), &editor, WIDTH, HEIGHT);
        assert_cell_style(&buffer, "Could not save", theme().error());

        let mut overlay = profile_overlay_editor(true, overlay_profiles());
        overlay.message = Some("Saved profile \"Bass\"".to_string());
        let buffer = render_with_device_buffer(&state(), &overlay, WIDTH, HEIGHT);
        assert_cell_style(&buffer, "Saved profile \"Bass\"", theme().success());
        overlay.message = Some("Could not delete profile \"Bass\": disk full".to_string());
        let buffer = render_with_device_buffer(&state(), &overlay, WIDTH, HEIGHT);
        assert_cell_style(&buffer, "Could not delete", theme().error());
    }
    #[test]
    fn light_color_picker_hover_updates_rendered_preview() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );
        open_light_color_picker(&mut editor);
        let area = crate::ui::device_overlay_area(&editor, &state(), 80, 24);
        let layout = ColorPickerLayout::new(area);
        let mouse = crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Moved,
            column: layout.grid_x + 1 + 4,
            row: layout.grid_y + 2,
            modifiers: crossterm::event::KeyModifiers::NONE,
        };
        assert_eq!(
            editor.handle_picker_mouse(mouse, area),
            crate::device_editor::DeviceOutcome::Continue
        );
        let rendered = render_with_device(&state(), &editor, 80, 24);
        assert!(rendered.contains("#ff8000"), "{rendered}");
        assert!(rendered.contains("›"), "{rendered}");
        assert!(rendered.contains("▓▓▓"), "{rendered}");
    }

    #[test]
    fn light_color_picker_layout_matches_rendered_grid_and_footer_boundary() {
        for (width, height) in [
            (40u16, 12u16),
            (40, 16),
            (50, 24),
            (55, 24),
            (60, 24),
            (62, 24),
            (70, 24),
            (80, 24),
            (120, 24),
        ] {
            let mut editor = DeviceEditor::new(
                "Test Device",
                vec!["light color".to_string()],
                None,
                None,
                false,
            );
            open_light_color_picker(&mut editor);
            let buffer = render_with_device_buffer(&state(), &editor, width, height);
            let area = crate::ui::device_overlay_area(&editor, &state(), width, height);
            let layout = ColorPickerLayout::new(area);
            let selected_x = layout.grid_x + 1 + 7 * 4;
            let selected_y = layout.grid_y;
            assert_eq!(buffer[(selected_x, selected_y)].symbol(), "▓");
            assert_eq!(buffer[(layout.grid_x + 1, selected_y)].symbol(), "█");
            assert_eq!(
                buffer[(layout.modal.left(), layout.modal.top())].symbol(),
                "┌"
            );
            assert_eq!(
                buffer[(layout.modal.left(), layout.modal.bottom() - 1)].symbol(),
                "└"
            );
            let (_, footer_y) = crate::ui::tests::find_text(&buffer, "Enter/Space apply")
                .expect("picker footer hint rendered");
            assert!(
                footer_y >= area.height,
                "{width}x{height}: footer at {footer_y} above overlay end {}",
                area.height
            );
            let rendered = crate::ui::tests::buffer_to_string(&buffer);
            let footer_line = rendered.lines().nth(usize::from(footer_y)).unwrap_or("");
            assert!(
                !footer_line.contains('│') && !footer_line.contains('└'),
                "{width}x{height}: modal overlaps footer:\n{rendered}"
            );
        }
    }

    #[test]
    fn light_color_picker_is_larger_when_space_permits() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );
        open_light_color_picker(&mut editor);
        for (width, height) in [(80u16, 24u16), (120, 24)] {
            let buffer = render_with_device_buffer(&state(), &editor, width, height);
            let layout = ColorPickerLayout::new(crate::ui::device_overlay_area(
                &editor,
                &state(),
                width,
                height,
            ));
            assert_eq!(layout.modal.width, 60);
            assert_eq!(layout.modal.height, 13);
            assert_eq!(layout.inner.height, 11);
            assert_eq!(layout.preview_row, 1);
            assert_eq!(layout.grid_row, 3);
            assert_eq!(layout.error_row, 10);
            let preview_y = layout.inner.y + layout.preview_row;
            let swatch_cells = (layout.inner.left()..layout.inner.right())
                .filter(|&x| {
                    let cell = &buffer[(x, preview_y)];
                    cell.bg == Color::Rgb(255, 255, 255) && cell.fg == Color::Rgb(0, 0, 0)
                })
                .count();
            assert_eq!(swatch_cells, 18, "wide preview swatch at {width}x{height}");
            let rendered = crate::ui::tests::buffer_to_string(&buffer);
            assert!(rendered.contains("███ ███"), "{rendered}");
            assert!(rendered.contains("▓▓▓"), "{rendered}");
        }
        let compact =
            ColorPickerLayout::new(crate::ui::device_overlay_area(&editor, &state(), 40, 12));
        assert_eq!(compact.modal.width, 36);
        assert_eq!(compact.modal.height, 9);
        assert_eq!(compact.inner.height, 7);
    }

    #[test]
    fn light_color_picker_compact_error_and_hints_fit_at_small_sizes() {
        for (width, height) in [(40u16, 12u16), (40, 16)] {
            let mut editor = DeviceEditor::new(
                "Test Device",
                vec!["light color".to_string()],
                None,
                None,
                false,
            );
            open_light_color_picker(&mut editor);
            let grid = render_with_device(&state(), &editor, width, height);
            for expected in ["Enter/Space apply", "Tab hex", "Esc cancel"] {
                assert!(
                    grid.contains(expected),
                    "{width}x{height} missing {expected:?}:\n{grid}"
                );
            }

            editor.handle_key(key(KeyCode::Tab));
            editor.handle_key(key(KeyCode::Char('1')));
            editor.handle_key(key(KeyCode::Enter));
            let rendered = render_with_device(&state(), &editor, width, height);
            for expected in [
                "Light color",
                "Hex #[1_]",
                crate::device_editor::LIGHT_COLOR_ERROR,
                "Enter retry",
                "Tab grid",
                "Esc cancel",
            ] {
                assert!(
                    rendered.contains(expected),
                    "{width}x{height} missing {expected:?}:\n{rendered}"
                );
            }
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize)
            );
        }
    }

    #[test]
    fn light_color_picker_overlay_area_tracks_grid_hex_and_error_hints() {
        for (width, height) in [(50u16, 24u16), (55, 24), (62, 24)] {
            let mut editor = DeviceEditor::new(
                "Test Device",
                vec!["light color".to_string()],
                None,
                None,
                false,
            );
            open_light_color_picker(&mut editor);
            let check = |editor: &DeviceEditor, footer: &str| {
                let area = crate::ui::device_overlay_area(editor, &state(), width, height);
                let layout = ColorPickerLayout::new(area);
                assert!(layout.modal.bottom() <= area.height);
                let buffer = render_with_device_buffer(&state(), editor, width, height);
                assert_eq!(
                    buffer[(layout.modal.left(), layout.modal.top())].symbol(),
                    "┌"
                );
                let (_, footer_y) = crate::ui::tests::find_text(&buffer, footer)
                    .unwrap_or_else(|| panic!("{width}x{height}: missing {footer:?}"));
                assert!(
                    footer_y >= area.height,
                    "{width}x{height}: {footer:?} at {footer_y}, overlay ends at {}",
                    area.height
                );
            };
            check(&editor, "Enter/Space apply");

            editor.handle_key(key(KeyCode::Tab));
            check(&editor, "Enter apply");

            editor.handle_key(key(KeyCode::Char('1')));
            editor.handle_key(key(KeyCode::Enter));
            check(&editor, "Enter retry");
        }
    }
}
