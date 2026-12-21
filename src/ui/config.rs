use crate::config::format_presets;
use crate::config_editor::{ConfigEditor, Row};
use ratatui::{
    Frame,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::modal::{ModalFrame, ScrollWindow};

/// Draw the configuration form centered over the main screen.
pub(super) fn draw_config_modal(f: &mut Frame, editor: &ConfigEditor) {
    let area = f.area();
    let rows = ConfigEditor::rows();
    let desired_height = (rows.len() as u16 + 7).min(area.height.saturating_sub(2));
    let title = if editor.is_dirty() {
        " Configuration — unsaved changes "
    } else {
        " Configuration "
    };
    let modal = ModalFrame::new(area, 78, desired_height, title);
    let inner = modal.render(f);

    let message_lines = usize::from(editor.message.is_some());
    let list_height = usize::from(inner.height).saturating_sub(2 + message_lines);
    let total = rows.len();
    let scroll = ScrollWindow::new(total, editor.selected(), list_height);

    let mut lines = Vec::new();
    let indicator_style = Style::default().fg(Color::DarkGray);

    if scroll.draw_indicators {
        let top = if scroll.show_up { "▲ more up" } else { "" };
        lines.push(Line::from(Span::styled(top, indicator_style)));
    }

    for (index, row) in rows
        .iter()
        .enumerate()
        .skip(scroll.start)
        .take(scroll.end - scroll.start)
    {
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

    if scroll.draw_indicators {
        let bottom = if scroll.show_down {
            "▼ more down"
        } else {
            ""
        };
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
