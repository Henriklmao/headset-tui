use crate::app::UiState;
use crate::config::{KeyConfig, format_presets};
use crate::headset::SIDETONE_MAX;
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Style},
    widgets::Paragraph,
};

use super::modal::footer_lines;

/// Draw the compact key footer below the main screen.
pub(super) fn draw_footer(f: &mut Frame, area: Rect, state: &UiState, keys: &KeyConfig) {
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
    let footer_width = area.width as usize;
    let mut help_lines = footer_lines(&groups, footer_width);

    let preset_values = format_presets(&state.presets.map(|value| value.min(SIDETONE_MAX)));
    help_lines.push(format!(
        "←/h/- -1   →/l/+ +1   ↓/j -10   ↑/k +10   1-5 Presets: {preset_values}"
    ));

    let help = Paragraph::new(help_lines.join("\n"))
        .alignment(Alignment::Center)
        .style(Style::default().fg(Color::DarkGray));
    f.render_widget(help, area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{
        HEIGHT, WIDE_WIDTH, buffer_to_string, ch, custom_keys, render, render_buffer, state,
    };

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
}
