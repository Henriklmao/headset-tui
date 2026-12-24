use crate::config::{KeyConfig, KeyField, format_presets};
use crate::headset::SIDETONE_MAX;
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
};

use super::Theme;
use super::footer::FooterHint;
use super::modal::{ModalFrame, wrap_message};

/// Logical lines inside the key help overlay before width-aware wrapping.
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
    lines.push("Esc quits main screen. Esc/?/Enter closes. Alt/Super unsupported.".to_string());

    lines
}

fn is_help_heading(line: &str) -> bool {
    line.starts_with("Fixed shortcuts") || line.starts_with("Configured bindings")
}

struct HelpLayout {
    max_width: u16,
    entries: Vec<(String, bool)>,
}

fn help_layout(keys: &KeyConfig, presets: &[u8; 5], terminal_width: u16) -> HelpLayout {
    let logical = super::help_overlay_lines(keys, presets);
    let content_width = logical
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    let content_width = u16::try_from(content_width).unwrap_or(u16::MAX);
    let max_width = content_width.saturating_add(4).max(44);
    let modal_width = terminal_width.saturating_sub(4).min(max_width);
    let inner_width = usize::from(modal_width.saturating_sub(2)).max(1);

    let entries = logical
        .into_iter()
        .flat_map(|line| {
            let heading = is_help_heading(&line);
            wrap_message(&line, inner_width)
                .into_iter()
                .map(move |text| (text, heading))
                .collect::<Vec<_>>()
        })
        .collect();
    HelpLayout { max_width, entries }
}

pub(super) fn wrapped_help_line_count(
    keys: &KeyConfig,
    presets: &[u8; 5],
    terminal_width: u16,
) -> usize {
    help_layout(keys, presets, terminal_width).entries.len()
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

/// Dynamic footer hints for the help overlay.
pub(super) fn footer_hints(scrollable: bool) -> Vec<FooterHint> {
    let mut hints = Vec::new();
    if scrollable {
        hints.push(FooterHint::optional("↑/↓ scroll"));
        hints.push(FooterHint::optional("PgUp/PgDn page"));
    }
    hints.push(FooterHint::essential("Esc/?/Enter close"));
    hints
}

/// Draw the key help overlay centered over the main screen.
pub(super) fn draw_help_overlay(
    f: &mut Frame,
    area: Rect,
    keys: &KeyConfig,
    presets: &[u8; 5],
    scroll: usize,
    theme: &Theme,
) {
    let layout = help_layout(keys, presets, area.width);
    let entries = layout.entries;
    let total = entries.len();
    let scrollable = total > usize::from(area.height.saturating_sub(2));
    let desired_height = if scrollable {
        area.height
    } else {
        (total as u16).saturating_add(2)
    };
    let modal = ModalFrame::new(area, layout.max_width, desired_height, " Key help ", theme);
    let inner = modal.render(f);

    let visible = visible_help_lines(total, area.height).max(1);
    let max_scroll = total.saturating_sub(visible);
    let scroll = scroll.min(max_scroll);
    let end = (scroll + visible).min(total);

    let heading = theme.heading();
    let mut text: Vec<Line> = entries[scroll..end]
        .iter()
        .map(|(line, is_heading)| {
            if *is_heading {
                Line::from(Span::styled(line.clone(), heading))
            } else {
                Line::from(line.clone())
            }
        })
        .collect();

    if scrollable {
        text.push(Line::from(Span::styled(
            format!("{}–{}/{}", scroll + 1, end, total),
            theme.muted(),
        )));
    }

    f.render_widget(Paragraph::new(text), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT_PRESETS;
    use crate::ui::help_overlay_line_count;
    use crate::ui::tests::{HEIGHT, WIDTH, ch, render_with_help, render_with_help_scroll, state};

    #[test]
    fn help_overlay_lists_fixed_and_configured_bindings() {
        let rendered = render_with_help(&state(), &KeyConfig::default(), WIDTH, 30);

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
            "Esc/?/Enter closes",
            "Alt/Super unsupported",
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
    fn help_overlay_shows_every_line_when_tall_enough_without_a_scroll_indicator() {
        let keys = KeyConfig::default();
        let lines = help_overlay_lines(&keys, &DEFAULT_PRESETS);
        assert_eq!(lines.len(), 22);
        let rendered = render_with_help(&state(), &keys, WIDTH, 30);

        for line in &lines {
            assert!(
                rendered.contains(line.trim()),
                "missing {line:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("1–22/22"), "{rendered}");
        assert!(!rendered.contains("–"), "{rendered}");

        let short = render_with_help(&state(), &keys, WIDTH, HEIGHT);
        let visible = crate::ui::help_overlay_visible_lines(&state(), &keys, WIDTH, HEIGHT);
        assert!(
            short.contains(&format!("1–{visible}/22")),
            "short terminal should scroll with the footer visible:\n{short}"
        );
    }

    #[test]
    fn help_overlay_scrolls_and_clamps_at_short_heights() {
        let keys = KeyConfig::default();
        assert_eq!(help_overlay_line_count(&keys, &DEFAULT_PRESETS, 80), 22);
        let visible = crate::ui::help_overlay_visible_lines(&state(), &keys, 80, 16);
        let max_scroll = 22 - visible;
        let first_page = render_with_help_scroll(&state(), &keys, 80, 16, 0);
        assert!(first_page.contains("Fixed shortcuts"), "{first_page}");
        assert!(
            first_page.contains(&format!("1–{visible}/22")),
            "{first_page}"
        );
        assert!(
            !first_page.contains("Esc quits main screen"),
            "{first_page}"
        );

        let last_page = render_with_help_scroll(&state(), &keys, 80, 16, max_scroll);
        assert!(last_page.contains("Quit the application"), "{last_page}");
        assert!(
            last_page.contains(&format!("{}–22/22", max_scroll + 1)),
            "{last_page}"
        );
        assert!(last_page.contains("Esc quits main screen"), "{last_page}");
        assert!(last_page.contains("Esc/?/Enter closes"), "{last_page}");
        assert!(last_page.contains("Alt/Super unsupported."), "{last_page}");
        assert!(!last_page.contains("Fixed shortcuts"), "{last_page}");
        assert!(!last_page.contains("Configured bindings"), "{last_page}");

        let clamped = render_with_help_scroll(&state(), &keys, 80, 16, 999);
        assert_eq!(
            clamped.lines().filter(|line| line.contains("–")).count(),
            1,
            "{clamped}"
        );
        assert!(
            clamped.contains(&format!("{}–22/22", max_scroll + 1)),
            "{clamped}"
        );

        let middle = render_with_help_scroll(&state(), &keys, 80, 16, 3);
        assert!(
            middle.contains(&format!("4–{}/22", visible + 3)),
            "{middle}"
        );
    }

    #[test]
    fn help_overlay_wraps_long_lines_at_narrow_widths() {
        let keys = KeyConfig::default();
        let logical = help_overlay_lines(&keys, &DEFAULT_PRESETS);

        for width in [40, 60] {
            let layout = help_layout(&keys, &DEFAULT_PRESETS, width);
            let modal_width = width.saturating_sub(4).min(layout.max_width);
            let inner_width = usize::from(modal_width.saturating_sub(2)).max(1);
            assert!(
                layout.entries.len() > logical.len(),
                "expected extra wrapped rows at width {width}"
            );
            for (line, _) in &layout.entries {
                assert!(
                    line.chars().count() <= inner_width,
                    "width {width}, inner {inner_width}, line {line:?}"
                );
            }
            let wrapped: String = layout
                .entries
                .iter()
                .map(|(line, _)| line.as_str())
                .collect::<Vec<_>>()
                .join("")
                .replace(' ', "");
            let original = logical.join("").replace(' ', "");
            assert_eq!(wrapped, original, "width {width}");
        }
        assert_eq!(help_overlay_line_count(&keys, &DEFAULT_PRESETS, 80), 22);
        assert_eq!(help_overlay_line_count(&keys, &DEFAULT_PRESETS, 120), 22);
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
        let rendered = render_with_help(&state(), &KeyConfig::default(), WIDTH, 30);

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
        let keys = KeyConfig::default();
        let total = help_overlay_line_count(&keys, &DEFAULT_PRESETS, 40);
        let visible = crate::ui::help_overlay_visible_lines(&state(), &keys, 40, 16);
        let max_scroll = total.saturating_sub(visible);
        assert!(total > 22, "narrow help should wrap to extra rows");

        let first = render_with_help(&state(), &keys, 40, 16);
        assert!(first.contains("Key help"));
        assert!(first.contains("Fixed shortcuts"));
        assert!(first.contains(&format!("1–{visible}/{total}")), "{first}");

        let last = render_with_help_scroll(&state(), &keys, 40, 16, max_scroll);
        assert!(
            last.contains(&format!("{}–{total}/{total}", max_scroll + 1)),
            "{last}"
        );
        assert!(last.contains("Esc/?/Enter"), "{last}");
        assert!(last.contains("closes."), "{last}");
        assert!(last.contains("Alt/Super"), "{last}");
        assert!(last.contains("unsupported."), "{last}");
    }
}
