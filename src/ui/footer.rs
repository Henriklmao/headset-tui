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
