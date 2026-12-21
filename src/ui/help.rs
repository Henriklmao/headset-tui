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
        format!("  1-5     Sidetone presets: {preset_values}"),
        "Configured bindings".to_string(),
    ];

    for field in KeyField::ALL {
        lines.push(format!("  {:<8} {}", field.get(keys), field.label()));
    }

    lines
        .push("Footer shows primary/configured keys only. Fixed aliases: h/j/k/l, -/+".to_string());
    lines.push("Config: Enter captures a key, Esc cancels, duplicates swap.".to_string());
    lines.push(
        "Esc quits main screen. Esc / ? / Enter close overlay. Alt/Super unsupported.".to_string(),
    );

    lines
}

/// Number of help lines visible at `terminal_height`.
///
/// When the overlay cannot show every line it fills the terminal, reserves
/// one row for the position indicator, and scrolls the remaining rows.
pub(super) fn visible_help_lines(total: usize, terminal_height: u16) -> usize {
    let max_inner = usize::from(terminal_height.saturating_sub(2));
    if total <= max_inner {
        total
    } else {
        usize::from(terminal_height.saturating_sub(3))
    }
}

/// Draw the key help overlay centered over the main screen.
pub(super) fn draw_help_overlay(f: &mut Frame, keys: &KeyConfig, presets: &[u8; 5], scroll: usize) {
    let area = f.area();
    let lines = super::help_overlay_lines(keys, presets);
    let total = lines.len();
    let content_width = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0) as u16;
    let max_width = (content_width + 4).max(44);
    let scrollable = total > usize::from(area.height.saturating_sub(2));
    let desired_height = if scrollable {
        area.height
    } else {
        (total as u16).saturating_add(2)
    };
    let modal = ModalFrame::new(area, max_width, desired_height, " Key help ");
    let inner = modal.render(f);

    let visible = visible_help_lines(total, area.height).max(1);
    let max_scroll = total.saturating_sub(visible);
    let scroll = scroll.min(max_scroll);
    let end = (scroll + visible).min(total);

    let heading = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let mut text: Vec<Line> = lines[scroll..end]
        .iter()
        .map(|line| {
            if line.starts_with("Fixed shortcuts") || line.starts_with("Configured bindings") {
                Line::from(Span::styled(line.clone(), heading))
            } else {
                Line::from(line.clone())
            }
        })
        .collect();

    if scrollable {
        text.push(Line::from(Span::styled(
            format!("{}–{}/{}", scroll + 1, end, total),
            Style::default().fg(Color::DarkGray),
        )));
    }

    f.render_widget(Paragraph::new(text), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT_PRESETS;
    use crate::ui::tests::{HEIGHT, WIDTH, ch, render_with_help, render_with_help_scroll, state};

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
            "Esc quits main screen",
            "Esc / ? / Enter close overlay",
        ] {
            assert!(
                rendered.contains(expected),
                "{expected:?} missing from help overlay:\n{rendered}"
            );
        }
        assert!(!rendered.contains("Esc Quit"), "{rendered}");
        assert!(
            rendered
                .lines()
                .all(|line| line.chars().count() <= usize::from(WIDTH)),
            "{rendered}"
        );
    }

    #[test]
    fn help_overlay_shows_every_line_at_120x24_without_a_scroll_indicator() {
        let keys = KeyConfig::default();
        let lines = help_overlay_lines(&keys, &DEFAULT_PRESETS);
        assert_eq!(lines.len(), 22);
        let rendered = render_with_help(&state(), &keys, WIDTH, HEIGHT);

        for line in &lines {
            assert!(
                rendered.contains(line.trim()),
                "missing {line:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("1–22/22"), "{rendered}");
        assert!(!rendered.contains("–"), "{rendered}");
    }

    #[test]
    fn help_overlay_scrolls_and_clamps_at_short_heights() {
        let keys = KeyConfig::default();
        let first_page = render_with_help_scroll(&state(), &keys, 80, 16, 0);
        assert!(first_page.contains("Fixed shortcuts"), "{first_page}");
        assert!(first_page.contains("1–13/22"), "{first_page}");
        assert!(
            !first_page.contains("Esc quits main screen"),
            "{first_page}"
        );

        let last_page = render_with_help_scroll(&state(), &keys, 80, 16, 9);
        assert!(last_page.contains("Quit the application"), "{last_page}");
        assert!(last_page.contains("10–22/22"), "{last_page}");
        assert!(last_page.contains("Esc quits main screen"), "{last_page}");
        assert!(!last_page.contains("Fixed shortcuts"), "{last_page}");
        assert!(!last_page.contains("Configured bindings"), "{last_page}");

        let clamped = render_with_help_scroll(&state(), &keys, 80, 16, 999);
        assert_eq!(
            clamped.lines().filter(|line| line.contains("–")).count(),
            1,
            "{clamped}"
        );
        assert!(clamped.contains("10–22/22"), "{clamped}");

        let middle = render_with_help_scroll(&state(), &keys, 80, 16, 3);
        assert!(middle.contains("4–16/22"), "{middle}");
    }

    #[test]
    fn help_overlay_visible_lines_depends_on_height() {
        assert_eq!(visible_help_lines(22, 24), 22);
        assert_eq!(visible_help_lines(22, 16), 13);
        assert_eq!(visible_help_lines(22, 12), 9);
        assert_eq!(visible_help_lines(22, 20), 17);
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
        assert!(rendered.contains("1–13/22"));
    }
}
