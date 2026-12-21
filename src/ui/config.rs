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

#[cfg(test)]
mod tests {
    use crate::config::KeyConfig;
    use crate::ui::tests::{HEIGHT, WIDTH, ch, editor, key, render_with_editor, state};
    use crossterm::event::KeyCode;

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
}
