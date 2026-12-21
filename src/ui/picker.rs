use crate::app::UiState;
use crate::device_picker::DevicePicker;
use ratatui::{
    Frame,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::modal::{ModalFrame, ScrollWindow};

/// Draw the headset picker modal centered over the main screen.
pub(super) fn draw_device_picker(f: &mut Frame, state: &UiState, picker: &DevicePicker) {
    let area = f.area();
    let content_rows = picker.entries.len().max(1);
    let desired_height = (content_rows as u16 + 7).min(area.height.saturating_sub(2));
    let modal = ModalFrame::new(area, 78, desired_height, " Select headset ");
    let inner = modal.render(f);

    let message = picker.message.as_ref().or(state.last_error.as_ref());
    let message_lines = usize::from(message.is_some());
    let list_height = usize::from(inner.height).saturating_sub(2 + message_lines);
    let total = picker.entries.len();
    let selected = if total == 0 {
        0
    } else {
        picker.selected.min(total - 1)
    };
    let scroll = ScrollWindow::new(total, selected, list_height);

    let mut lines = Vec::new();
    let indicator_style = Style::default().fg(Color::DarkGray);

    if scroll.draw_indicators {
        let top = if scroll.show_up { "▲ more up" } else { "" };
        lines.push(Line::from(Span::styled(top, indicator_style)));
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
