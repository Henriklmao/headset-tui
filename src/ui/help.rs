use crate::config::{KeyConfig, KeyField, format_presets};
use crate::headset::SIDETONE_MAX;
use ratatui::{
    Frame,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::modal::ModalFrame;

/// Lines rendered inside the key help overlay.
pub(super) fn help_overlay_lines(keys: &KeyConfig, presets: &[u8; 5]) -> Vec<String> {
    let preset_values = format_presets(&presets.map(|value| value.min(SIDETONE_MAX)));
    let mut lines = vec![
        "Fixed shortcuts".to_string(),
        "  ←/h/-   Decrease sidetone by 1".to_string(),
        "  →/l/+   Increase sidetone by 1".to_string(),
        "  ↓/j     Decrease sidetone by 10".to_string(),
        "  ↑/k     Increase sidetone by 10".to_string(),
        format!("  1-5     Sidetone presets: {preset_values}   Esc Quit"),
        "Configured bindings".to_string(),
    ];

    for field in KeyField::ALL {
        lines.push(format!("  {:<8} {}", field.get(keys), field.label()));
    }

    lines
        .push("Footer shows primary/configured keys only. Fixed aliases: h/j/k/l, -/+".to_string());
    lines.push("Config: Enter captures a key, Esc cancels, duplicates swap.".to_string());
    lines.push("Alt/Super combinations are unsupported. Esc / ? / Enter close.".to_string());

    lines
}

/// Draw the key help overlay centered over the main screen.
pub(super) fn draw_help_overlay(f: &mut Frame, keys: &KeyConfig, presets: &[u8; 5]) {
    let area = f.area();
    let lines = super::help_overlay_lines(keys, presets);
    let content_width = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0) as u16;
    let max_width = (content_width + 4).max(44);
    let desired_height = (lines.len() as u16 + 2).min(area.height);
    let modal = ModalFrame::new(area, max_width, desired_height, " Key help ");
    let inner = modal.render(f);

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT_PRESETS;
    use crate::ui::tests::{HEIGHT, WIDTH, ch, render_with_help, state};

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
    fn help_overlay_notes_that_footer_shows_primary_and_configured_keys() {
        let rendered = render_with_help(&state(), &KeyConfig::default(), WIDTH, HEIGHT);

        assert!(rendered.contains("Footer shows primary/configured keys only"));
        assert!(rendered.contains("Fixed aliases: h/j/k/l, -/+"));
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
}
