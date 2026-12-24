use crate::app::UiState;
use crate::config::format_presets;
use crate::config_editor::{ConfigEditor, Row};
use ratatui::{
    Frame,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};

use super::Theme;
use super::footer::FooterHint;
use super::modal::{ModalFrame, ScrollWindow, wrap_message};

/// Draw the configuration form centered over the main screen.
pub(super) fn draw_config_modal(
    f: &mut Frame,
    area: ratatui::layout::Rect,
    state: &UiState,
    editor: &ConfigEditor,
    theme: &Theme,
) {
    let rows = ConfigEditor::rows();
    let desired_height = (rows.len() as u16 + 5).min(area.height);
    let title = if editor.is_dirty() {
        " Configuration — unsaved changes "
    } else {
        " Configuration "
    };
    let modal = ModalFrame::new(area, 78, desired_height, title, theme);
    let inner = modal.render(f);
    let inner_width = usize::from(inner.width);

    let message = editor.message.as_ref().or(state.last_error.as_ref());
    let message_lines = message
        .map(|message| wrap_message(message, inner_width))
        .unwrap_or_default();
    let list_height = usize::from(inner.height).saturating_sub(message_lines.len());
    let total = rows.len();
    let scroll = ScrollWindow::new(total, editor.selected(), list_height);

    let mut lines = Vec::new();
    let indicator_style = theme.muted();

    if let Some(indicator) = scroll.up_indicator(indicator_style) {
        lines.push(indicator);
    }

    for (index, row) in rows
        .iter()
        .enumerate()
        .skip(scroll.start)
        .take(scroll.end - scroll.start)
    {
        let selected = index == editor.selected();
        let line_style = if selected {
            theme.selected()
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

    if let Some(indicator) = scroll.down_indicator(indicator_style) {
        lines.push(indicator);
    }

    for message in &message_lines {
        lines.push(Line::from(Span::styled(message.clone(), theme.error())));
    }

    f.render_widget(Paragraph::new(lines), inner);
}

/// Dynamic footer hints for the active configuration capture/edit state.
pub(super) fn footer_hints(editor: &ConfigEditor) -> Vec<FooterHint> {
    if editor.capturing_key().is_some() {
        vec![
            FooterHint::essential("Press key"),
            FooterHint::essential("Esc cancel"),
            FooterHint::optional("Alt/Super unsupported"),
        ]
    } else if editor.is_editing_sidetone() || editor.is_editing_presets() {
        vec![
            FooterHint::essential("Enter confirm"),
            FooterHint::essential("Esc cancel edit"),
            FooterHint::essential("F2 save"),
        ]
    } else {
        vec![
            FooterHint::optional("↑/↓ select"),
            FooterHint::optional("type a key to bind"),
            FooterHint::optional("Enter captures a key"),
            FooterHint::essential("Enter confirm"),
            FooterHint::essential("F2 save"),
            FooterHint::essential("Esc cancel"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::config::KeyConfig;
    use crate::ui::tests::{
        HEIGHT, LONG_ERROR, WIDTH, assert_wrapped_text, ch, editor, key, render_with_editor, state,
    };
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
        assert!(rendered.contains("▼ "));
        assert!(rendered.contains("F2 save"));
    }

    #[test]
    fn config_modal_scrolls_to_the_selected_row_in_a_small_terminal() {
        let mut editor = editor();
        editor.handle_key(key(KeyCode::End));
        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, 40, 16);

        assert!(rendered.contains("Cancel"));
        assert!(rendered.contains("▲ "));
        assert!(!rendered.contains("Default sidetone level"));
    }

    #[test]
    fn config_modal_page_keys_move_selection_and_update_compact_indicators() {
        let mut editor = editor();
        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, 40, 16);
        assert!(rendered.contains("▼ "), "{rendered}");
        assert!(!rendered.contains("▲ "), "{rendered}");
        assert!(!rendered.contains("more down"), "{rendered}");

        editor.handle_key(key(KeyCode::PageDown));
        editor.handle_key(key(KeyCode::PageDown));
        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, 40, 16);
        assert!(rendered.contains("▲ "), "{rendered}");
        assert!(rendered.contains("▼ "), "{rendered}");
        assert!(!rendered.contains("more up"), "{rendered}");

        editor.handle_key(key(KeyCode::PageUp));
        editor.handle_key(key(KeyCode::PageUp));
        assert_eq!(editor.selected(), 0);
        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, 40, 16);
        assert!(rendered.contains("▼ "), "{rendered}");
        assert!(!rendered.contains("▲ "), "{rendered}");
    }

    #[test]
    fn config_modal_wraps_long_editor_and_state_messages() {
        let mut editor = editor();
        editor.message = Some(LONG_ERROR.to_string());
        let rendered = render_with_editor(&state(), &KeyConfig::default(), &editor, WIDTH, HEIGHT);
        assert_wrapped_text(&rendered, LONG_ERROR);
        assert!(rendered.contains("F2 save"), "{rendered}");

        let mut state = state();
        state.last_error = Some(LONG_ERROR.to_string());
        editor.message = None;
        let rendered = render_with_editor(&state, &KeyConfig::default(), &editor, WIDTH, HEIGHT);
        assert_wrapped_text(&rendered, LONG_ERROR);
    }
}
