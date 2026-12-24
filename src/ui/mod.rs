use crate::app::{UiState, format_minutes};
use crate::config::KeyConfig;
use crate::config_editor::ConfigEditor;
use crate::device_editor::DeviceEditor;
use crate::device_picker::DevicePicker;
use crate::headset::{BatteryState, SIDETONE_MAX};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, Paragraph},
};

mod config;
mod device;
mod equalizer;
mod footer;
mod help;
mod modal;
mod picker;
mod theme;

pub use theme::Theme;

use modal::{push_wrapped, wrap_message};

/// Smallest terminal supported by the full layout.
pub const MIN_TERMINAL_WIDTH: u16 = 40;
pub const MIN_TERMINAL_HEIGHT: u16 = 12;

/// Message shown when the terminal is below the minimum supported size.
pub const TOO_SMALL_MESSAGE: &str = "Terminal too small — need at least 40x12";

/// Wrap the verbose capabilities summary to `width` terminal columns.
///
/// An empty capability list yields no lines. Every returned line fits within
/// `width`, splitting individual capability names if they are too long.
fn wrap_capabilities(capabilities: &[String], width: usize) -> Vec<String> {
    if capabilities.is_empty() {
        return Vec::new();
    }

    let width = width.max(1);
    let indent = "    ";
    let mut lines: Vec<String> = Vec::new();
    let mut current = format!("  Capabilities ({}):", capabilities.len());
    let mut first_line = true;
    let mut has_item = false;

    for (index, capability) in capabilities.iter().enumerate() {
        let mut item = capability.trim().to_string();
        if index + 1 < capabilities.len() {
            item.push(',');
        }
        let item_chars: Vec<char> = item.chars().collect();

        let separator = if has_item || first_line { " " } else { "" };
        let available = width.saturating_sub(current.chars().count() + separator.chars().count());
        if item_chars.len() <= available {
            current.push_str(separator);
            current.push_str(&item);
            has_item = true;
            continue;
        }

        if has_item || first_line {
            lines.push(std::mem::take(&mut current));
            current = indent.to_string();
            first_line = false;
        }

        let available = width.saturating_sub(current.chars().count());
        if item_chars.len() <= available {
            current.push_str(&item);
            has_item = true;
            continue;
        }

        let mut position = 0;
        while position < item_chars.len() {
            if current.chars().count() >= width {
                lines.push(std::mem::take(&mut current));
                current = indent.to_string();
                if current.chars().count() >= width {
                    current.clear();
                }
            }
            let available = width.saturating_sub(current.chars().count());
            if available == 0 {
                lines.push(std::mem::take(&mut current));
                continue;
            }
            let end = (position + available).min(item_chars.len());
            let chunk: String = item_chars[position..end].iter().collect();
            current.push_str(&chunk);
            position = end;
            if position < item_chars.len() {
                lines.push(std::mem::take(&mut current));
                current = indent.to_string();
                if current.chars().count() >= width {
                    current.clear();
                }
            }
        }
        has_item = true;
    }

    if has_item || !current.trim().is_empty() {
        lines.push(current.trim_end().to_string());
    }

    let mut clamped = Vec::new();
    for line in lines {
        clamped.extend(wrap_message(&line, width));
    }
    clamped
}

fn draw_too_small(f: &mut Frame, area: ratatui::layout::Rect, theme: &Theme) {
    let width = usize::from(area.width.max(1));
    let wrapped = wrap_message(TOO_SMALL_MESSAGE, width);
    let height = (wrapped.len() as u16).min(area.height);
    let y = area.y + area.height.saturating_sub(height) / 2;
    let rect = ratatui::layout::Rect::new(area.x, y, area.width, height);
    let text: Vec<Line> = wrapped.into_iter().map(Line::from).collect();
    let paragraph = Paragraph::new(text)
        .alignment(Alignment::Center)
        .style(theme.warning());
    f.render_widget(paragraph, rect);
}

struct Overlays<'a> {
    editor: Option<&'a ConfigEditor>,
    help_scroll: Option<usize>,
    device: Option<&'a DeviceEditor>,
    picker: Option<&'a DevicePicker>,
    theme: &'a Theme,
}

pub fn draw_with_modal(
    f: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    editor: Option<&ConfigEditor>,
    theme: &Theme,
) {
    draw_with_overlays(
        f,
        state,
        keys,
        Overlays {
            editor,
            help_scroll: None,
            device: None,
            picker: None,
            theme,
        },
    );
}

/// Draw the main screen with the optional configuration modal and help
/// overlay.
#[allow(dead_code)]
pub fn draw_with_help(
    f: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    editor: Option<&ConfigEditor>,
    show_help: bool,
    theme: &Theme,
) {
    draw_with_overlays(
        f,
        state,
        keys,
        Overlays {
            editor,
            help_scroll: show_help.then_some(0),
            device: None,
            picker: None,
            theme,
        },
    );
}

/// Draw the main screen with the help overlay at a saved scroll offset.
pub fn draw_with_help_scroll(
    f: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    editor: Option<&ConfigEditor>,
    scroll: usize,
    theme: &Theme,
) {
    draw_with_overlays(
        f,
        state,
        keys,
        Overlays {
            editor,
            help_scroll: Some(scroll),
            device: None,
            picker: None,
            theme,
        },
    );
}

/// Draw the main screen with the optional device controls modal.
pub fn draw_with_device(
    f: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    editor: Option<&ConfigEditor>,
    device: Option<&DeviceEditor>,
    theme: &Theme,
) {
    draw_with_overlays(
        f,
        state,
        keys,
        Overlays {
            editor,
            help_scroll: None,
            device,
            picker: None,
            theme,
        },
    );
}

/// Draw the main screen with the headset picker modal.
pub fn draw_with_picker(
    f: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    picker: Option<&DevicePicker>,
    theme: &Theme,
) {
    draw_with_overlays(
        f,
        state,
        keys,
        Overlays {
            editor: None,
            help_scroll: None,
            device: None,
            picker,
            theme,
        },
    );
}

fn draw_with_overlays(f: &mut Frame, state: &UiState, keys: &KeyConfig, overlays: Overlays<'_>) {
    let Overlays {
        editor,
        help_scroll,
        device,
        picker,
        theme,
    } = overlays;
    let area = f.area();
    if area.width < MIN_TERMINAL_WIDTH || area.height < MIN_TERMINAL_HEIGHT {
        draw_too_small(f, area, theme);
        return;
    }
    let status_inner_width = area.width.saturating_sub(4) as usize;

    // Title
    let title_text = if state.mode.is_test() {
        "Headset TUI — simulated device"
    } else {
        "Headset TUI"
    };
    let title = Paragraph::new(title_text)
        .alignment(Alignment::Center)
        .style(theme.heading());

    // Battery status
    let battery_style = if state.battery_state == BatteryState::Charging {
        theme.accent()
    } else if state.battery.unwrap_or_default() > 50 {
        theme.success()
    } else if state.battery.unwrap_or_default() >= 15 {
        theme.warning()
    } else {
        theme.error()
    };

    let remaining = state
        .time_to_empty_min
        .map(|minutes| format!(" ({} left)", format_minutes(minutes)))
        .unwrap_or_default();
    let mut battery_text = vec![match state.battery {
        Some(level) if level >= 0 => Line::from(vec![Span::styled(
            format!("󰋎 Battery: {level}% - {}{remaining}", state.device_name),
            battery_style,
        )]),
        _ => Line::from(vec![Span::styled("󰋎 Battery: Error", theme.error())]),
    }];

    if state.verbose_mode {
        let detail = theme.muted();

        battery_text.push(Line::from(Span::styled(
            format!(
                "  State: {}   Mode: {}",
                state.battery_state.label(),
                if state.mode.is_test() {
                    "Test"
                } else {
                    "Normal"
                }
            ),
            detail,
        )));
        if let Some(voltage) = state.battery_voltage_mv {
            battery_text.push(Line::from(Span::styled(
                format!("  Voltage: {voltage} mV"),
                detail,
            )));
        }
        battery_text.push(Line::from(Span::styled(
            format!(
                "  Sidetone: {}   Level: {}/{}",
                if state.has_sidetone {
                    "supported"
                } else {
                    "unavailable"
                },
                state.sidetone,
                SIDETONE_MAX
            ),
            detail,
        )));
        battery_text.push(Line::from(Span::styled(
            format!(
                "  Level source: {}",
                if state.sidetone_reported {
                    "read from device"
                } else {
                    "remembered by this app"
                }
            ),
            detail,
        )));
        battery_text.push(Line::from(Span::styled(
            format!(
                "  Keys: {}",
                if *keys == KeyConfig::default() {
                    "default"
                } else {
                    "customized"
                }
            ),
            detail,
        )));
        let mut timing_parts = Vec::new();
        if let Some(minutes) = state.time_to_empty_min {
            timing_parts.push(format!("Remaining: {} left", format_minutes(minutes)));
        }
        if let Some(minutes) = state.time_to_full_min {
            timing_parts.push(format!("Full in: {}", format_minutes(minutes)));
        }
        if !timing_parts.is_empty() {
            battery_text.push(Line::from(Span::styled(
                format!("  {}", timing_parts.join("   ")),
                detail,
            )));
        }
        if let Some(chatmix) = state.chatmix {
            battery_text.push(Line::from(Span::styled(
                format!("  Chatmix: {}/{}", chatmix.min(SIDETONE_MAX), SIDETONE_MAX),
                detail,
            )));
        }
        for line in wrap_capabilities(&state.capabilities, status_inner_width) {
            battery_text.push(Line::from(Span::styled(line, detail)));
        }
    }

    if let Some(error) = &state.last_error {
        push_wrapped(
            &mut battery_text,
            &format!("󰅚 {error}"),
            status_inner_width,
            theme.error(),
        );
    }

    const TITLE_HEIGHT: u16 = 3;
    const STATUS_MIN_HEIGHT: u16 = 3;
    const MAIN_MIN_HEIGHT: u16 = 3;

    let inner_height = area.height.saturating_sub(2);
    let footer_budget = inner_height
        .saturating_sub(TITLE_HEIGHT + STATUS_MIN_HEIGHT + MAIN_MIN_HEIGHT)
        .clamp(1, footer::MAX_FOOTER_LINES as u16) as usize;
    let footer_width = area.width.saturating_sub(2) as usize;
    let footer_lines = footer::build_footer_lines(state, keys, footer_width, footer_budget);
    let footer_height = footer_lines.len() as u16;

    let status_available = inner_height.saturating_sub(
        TITLE_HEIGHT
            .saturating_add(MAIN_MIN_HEIGHT)
            .saturating_add(footer_height),
    );
    let minimum_status_height = if state.verbose_mode {
        STATUS_MIN_HEIGHT
    } else {
        5
    };
    let desired_status_height = (battery_text.len() as u16)
        .saturating_add(2)
        .max(minimum_status_height);
    let status_height = desired_status_height.min(status_available);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints(
            [
                Constraint::Length(TITLE_HEIGHT),
                Constraint::Length(status_height),
                Constraint::Min(MAIN_MIN_HEIGHT),
                Constraint::Length(footer_height),
            ]
            .as_ref(),
        )
        .split(area);

    f.render_widget(title, chunks[0]);

    let status_title = if state.verbose_mode {
        "Status — verbose"
    } else {
        "Status"
    };
    let battery = Paragraph::new(battery_text).block(
        Block::default()
            .borders(Borders::ALL)
            .title(status_title)
            .border_style(theme.accent())
            .title_style(theme.heading()),
    );
    f.render_widget(battery, chunks[1]);

    // Sidetone slider
    if state.has_sidetone {
        let gauge = Gauge::default()
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("Sidetone Level")
                    .border_style(theme.accent())
                    .title_style(theme.heading()),
            )
            .gauge_style(theme.accent())
            .percent((f64::from(state.sidetone) / f64::from(SIDETONE_MAX) * 100.0) as u16)
            .label(format!("{}/{}", state.sidetone, SIDETONE_MAX));
        f.render_widget(gauge, chunks[2]);
    } else {
        let text = Paragraph::new("Sidetone: not available").block(
            Block::default()
                .borders(Borders::ALL)
                .title("Sidetone")
                .border_style(theme.accent())
                .title_style(theme.heading()),
        );
        f.render_widget(text, chunks[2]);
    }

    footer::draw_footer(f, chunks[3], &footer_lines, theme);

    if let Some(scroll) = help_scroll {
        help::draw_help_overlay(f, keys, &state.presets, scroll, theme);
    }

    if let Some(editor) = editor {
        config::draw_config_modal(f, state, editor, theme);
    }

    if let Some(device) = device {
        device::draw_device_modal(f, state, device, theme);
    }

    if let Some(picker) = picker {
        picker::draw_device_picker(f, state, picker, theme);
    }
}

/// Logical lines of the key help overlay before width-aware wrapping.
pub fn help_overlay_lines(keys: &KeyConfig, presets: &[u8; 5]) -> Vec<String> {
    help::help_overlay_lines(keys, presets)
}

/// Number of wrapped help overlay lines at `terminal_width`.
pub fn help_overlay_line_count(keys: &KeyConfig, presets: &[u8; 5], terminal_width: u16) -> usize {
    help::wrapped_help_line_count(keys, presets, terminal_width)
}

/// Number of help overlay lines visible at `terminal_height`.
pub fn help_visible_lines(total: usize, terminal_height: u16) -> usize {
    help::visible_help_lines(total, terminal_height)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cli::Mode;
    use crate::config::Config;
    use crate::headset::{DeviceId, DeviceSummary};
    use crate::keybinding::KeyBinding;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::{Color, Style};

    pub(crate) const WIDTH: u16 = 120;
    pub(crate) const HEIGHT: u16 = 24;
    /// Wide enough that the whole help footer fits on one row.
    pub(crate) const WIDE_WIDTH: u16 = 200;
    /// Error message long enough to wrap in panels and modals.
    pub(crate) const LONG_ERROR: &str = "headsetcontrol failed to write the requested setting because the device disconnected and the retry attempt also timed out after 5 seconds";

    pub(crate) fn state() -> UiState {
        let mut state = UiState::new(42, Mode::Normal);
        state.battery = Some(42);
        state.battery_state = BatteryState::Medium;
        state.device_name = "Test Device".to_string();
        state.has_sidetone = true;
        state
    }

    pub(crate) fn theme() -> Theme {
        Theme::default()
    }

    pub(crate) fn render_buffer(
        state: &UiState,
        keys: &KeyConfig,
        width: u16,
        height: u16,
    ) -> Buffer {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let theme = theme();
        terminal
            .draw(|frame| draw_with_modal(frame, state, keys, None, &theme))
            .expect("draw should succeed");
        terminal.backend().buffer().clone()
    }

    /// Render `state` and flatten the buffer, one line per terminal row.
    pub(crate) fn render(state: &UiState, keys: &KeyConfig) -> String {
        buffer_to_string(&render_buffer(state, keys, WIDTH, HEIGHT))
    }

    pub(crate) fn render_with_editor(
        state: &UiState,
        keys: &KeyConfig,
        editor: &ConfigEditor,
        width: u16,
        height: u16,
    ) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let theme = theme();
        terminal
            .draw(|frame| draw_with_modal(frame, state, keys, Some(editor), &theme))
            .expect("draw should succeed");

        buffer_to_string(terminal.backend().buffer())
    }

    pub(crate) fn render_with_device(
        state: &UiState,
        editor: &DeviceEditor,
        width: u16,
        height: u16,
    ) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let theme = theme();
        terminal
            .draw(|frame| {
                draw_with_device(
                    frame,
                    state,
                    &KeyConfig::default(),
                    None,
                    Some(editor),
                    &theme,
                )
            })
            .expect("draw should succeed");

        buffer_to_string(terminal.backend().buffer())
    }

    pub(crate) fn render_with_device_buffer(
        state: &UiState,
        editor: &DeviceEditor,
        width: u16,
        height: u16,
    ) -> Buffer {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let theme = theme();
        terminal
            .draw(|frame| {
                draw_with_device(
                    frame,
                    state,
                    &KeyConfig::default(),
                    None,
                    Some(editor),
                    &theme,
                )
            })
            .expect("draw should succeed");

        terminal.backend().buffer().clone()
    }

    pub(crate) fn render_with_help(
        state: &UiState,
        keys: &KeyConfig,
        width: u16,
        height: u16,
    ) -> String {
        render_with_help_scroll(state, keys, width, height, 0)
    }

    pub(crate) fn render_with_help_scroll(
        state: &UiState,
        keys: &KeyConfig,
        width: u16,
        height: u16,
        scroll: usize,
    ) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let theme = theme();
        terminal
            .draw(|frame| draw_with_help_scroll(frame, state, keys, None, scroll, &theme))
            .expect("draw should succeed");

        buffer_to_string(terminal.backend().buffer())
    }

    pub(crate) fn render_with_picker(
        state: &UiState,
        picker: &DevicePicker,
        width: u16,
        height: u16,
    ) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let theme = theme();
        terminal
            .draw(|frame| {
                draw_with_picker(frame, state, &KeyConfig::default(), Some(picker), &theme)
            })
            .expect("draw should succeed");

        buffer_to_string(terminal.backend().buffer())
    }

    pub(crate) fn summary(
        device_id: Option<DeviceId>,
        product: &str,
        vendor: &str,
        battery_level: Option<i32>,
        battery_state: Option<BatteryState>,
    ) -> DeviceSummary {
        DeviceSummary {
            device_id,
            product: product.to_string(),
            vendor: vendor.to_string(),
            status: "success".to_string(),
            battery_level,
            battery_state,
        }
    }

    pub(crate) fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    pub(crate) fn editor() -> ConfigEditor {
        ConfigEditor::new(Config::default())
    }

    pub(crate) fn buffer_to_string(buffer: &Buffer) -> String {
        let width = buffer.area().width as usize;
        buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Remove layout characters and whitespace so wrapped text can be matched
    /// across line breaks.
    pub(crate) fn compact_text(rendered: &str) -> String {
        rendered
            .chars()
            .filter(|character| {
                !character.is_whitespace()
                    && !matches!(
                        character,
                        '│' | '─'
                            | '┌'
                            | '┐'
                            | '└'
                            | '┘'
                            | '├'
                            | '┤'
                            | '┬'
                            | '┴'
                            | '┼'
                            | '█'
                            | '▓'
                            | '▒'
                            | '░'
                    )
            })
            .collect()
    }

    pub(crate) fn assert_wrapped_text(rendered: &str, message: &str) {
        let compact_rendered = compact_text(rendered);
        let compact_message = compact_text(message);
        assert!(
            compact_rendered.contains(&compact_message),
            "{message:?} was clipped:\n{rendered}"
        );
    }

    /// Position of the first cell where `needle` starts, if it was rendered.
    pub(crate) fn find_text(buffer: &Buffer, needle: &str) -> Option<(u16, u16)> {
        let width = buffer.area().width as usize;

        for (y, row) in buffer.content().chunks(width).enumerate() {
            let text: String = row.iter().map(|cell| cell.symbol()).collect();

            if let Some(offset) = text.find(needle) {
                let x = text[..offset].chars().count() as u16;
                return Some((x, y as u16));
            }
        }

        None
    }

    pub(crate) fn cell_at(buffer: &Buffer, needle: &str) -> ratatui::buffer::Cell {
        let (x, y) = find_text(buffer, needle).unwrap_or_else(|| {
            panic!("{needle:?} was not rendered:\n{}", buffer_to_string(buffer))
        });
        buffer[(x, y)].clone()
    }

    pub(crate) fn cell_has_style(cell: &ratatui::buffer::Cell, style: Style) -> bool {
        let fg = style.fg.unwrap_or(Color::Reset);
        let bg = style.bg.unwrap_or(Color::Reset);
        cell.fg == fg && cell.bg == bg && cell.modifier == style.add_modifier
    }

    pub(crate) fn assert_cell_style(buffer: &Buffer, needle: &str, style: Style) {
        let cell = cell_at(buffer, needle);
        assert!(
            cell_has_style(&cell, style),
            "{needle:?} has style {:?}, expected {style:?}",
            cell.style()
        );
    }

    pub(crate) fn ch(character: char) -> KeyBinding {
        KeyBinding::Char(character)
    }

    pub(crate) fn custom_keys() -> KeyConfig {
        KeyConfig {
            dec1: ch('j'),
            dec10: ch('k'),
            inc1: ch('l'),
            inc10: ch('i'),
            full: ch('o'),
            none: ch('u'),
            quit: ch('x'),
            config: ch('y'),
            device: ch('m'),
            device_select: ch('s'),
            verbose: ch('h'),
            help: ch('?'),
        }
    }

    #[test]
    fn normal_mode_shows_plain_title() {
        let rendered = render(&state(), &KeyConfig::default());

        assert!(rendered.contains("Headset TUI"));
        assert!(!rendered.contains("simulated device"));
    }

    #[test]
    fn test_mode_shows_simulated_device_title() {
        let mut state = state();
        state.mode = Mode::Test;

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Headset TUI — simulated device"));
    }

    #[test]
    fn battery_line_shows_level_and_device_name() {
        let rendered = render(&state(), &KeyConfig::default());

        assert!(rendered.contains("Battery: 42% - Test Device"));
        assert!(rendered.contains("Sidetone Level"));
        assert!(rendered.contains("42/128"));
    }

    #[test]
    fn battery_line_shows_compact_remaining_time_when_present() {
        let mut state = state();
        state.time_to_empty_min = Some(144);

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Battery: 42% - Test Device"));
        assert!(rendered.contains("Battery: 42% - Test Device (2h 24m left)"));
    }

    #[test]
    fn battery_line_omits_remaining_time_when_missing() {
        let rendered = render(&state(), &KeyConfig::default());

        assert!(rendered.contains("Battery: 42% - Test Device"));
        assert!(!rendered.contains("(2h"));
        assert!(!rendered.contains("Remaining:"));
    }

    #[test]
    fn battery_line_shows_zero_remaining_time() {
        let mut state = state();
        state.time_to_empty_min = Some(0);

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Battery: 42% - Test Device (0m left)"));
    }

    #[test]
    fn battery_error_when_level_is_missing() {
        let mut state = state();
        state.battery = None;

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Battery: Error"));
        assert!(!rendered.contains("42%"));
    }

    #[test]
    fn battery_error_when_level_is_negative() {
        // A negative reading cannot be a percentage, so it renders as an error.
        let mut state = state();
        state.battery = Some(-1);

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Battery: Error"));
        assert!(!rendered.contains("-1%"));
    }

    #[test]
    fn battery_error_uses_error_role() {
        let mut state = state();
        state.battery = None;

        let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);

        assert_cell_style(&buffer, "Battery: Error", theme().error());
    }

    #[test]
    fn battery_uses_success_role_above_50_percent() {
        let mut state = state();
        state.battery = Some(51);
        state.battery_state = BatteryState::Good;

        let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);

        assert_cell_style(&buffer, "Battery: 51%", theme().success());
    }

    #[test]
    fn battery_uses_warning_role_from_15_to_50_percent() {
        for level in [15, 42, 50] {
            let mut state = state();
            state.battery = Some(level);
            state.battery_state = BatteryState::Medium;

            let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);
            let needle = format!("Battery: {level}%");

            assert_cell_style(&buffer, &needle, theme().warning());
        }
    }

    #[test]
    fn battery_uses_error_role_below_15_percent() {
        for level in [0, 14] {
            let mut state = state();
            state.battery = Some(level);
            state.battery_state = BatteryState::Low;

            let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);
            let needle = format!("Battery: {level}%");

            assert_cell_style(&buffer, &needle, theme().error());
        }
    }

    #[test]
    fn battery_uses_accent_role_while_charging() {
        let mut state = state();
        state.battery = Some(5);
        state.battery_state = BatteryState::Charging;

        let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);

        // Charging wins over the level-based style.
        assert_cell_style(&buffer, "Battery: 5%", theme().accent());
    }

    #[test]
    fn backend_write_error_uses_error_role() {
        let mut state = state();
        state.last_error = Some("headsetcontrol exited with status 1".to_string());

        let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);
        let rendered = buffer_to_string(&buffer);

        assert!(rendered.contains("headsetcontrol exited with status 1"));
        assert_cell_style(
            &buffer,
            "headsetcontrol exited with status 1",
            theme().error(),
        );
    }

    #[test]
    fn no_error_line_is_rendered_without_an_error() {
        let buffer = render_buffer(&state(), &KeyConfig::default(), WIDTH, HEIGHT);

        assert!(!buffer_to_string(&buffer).contains("headsetcontrol"));
    }

    #[test]
    fn sidetone_gauge_label_matches_level() {
        for level in [0, 1, 42, 64, 127, 128] {
            let mut state = state();
            state.sidetone = level;

            let rendered = render(&state, &KeyConfig::default());

            assert!(
                rendered.contains(&format!("{level}/128")),
                "missing label for {level} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn sidetone_gauge_handles_boundaries() {
        let mut state = state();
        state.sidetone = 0;
        assert!(render(&state, &KeyConfig::default()).contains("0/128"));

        state.sidetone = SIDETONE_MAX;
        assert!(render(&state, &KeyConfig::default()).contains("128/128"));
    }

    #[test]
    fn sidetone_unavailable_when_unsupported() {
        let mut state = state();
        state.has_sidetone = false;

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Sidetone: not available"));
        assert!(!rendered.contains("42/128"));
        assert!(!rendered.contains("Sidetone Level"));
    }

    // -- verbose mode ------------------------------------------------------

    #[test]
    fn verbose_mode_shows_extra_status_details() {
        let mut state = state();
        state.verbose_mode = true;
        state.sidetone_reported = true;

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Status — verbose"));
        assert!(rendered.contains("State: Medium"));
        assert!(rendered.contains("Mode: Normal"));
        assert!(rendered.contains("Sidetone: supported"));
        assert!(rendered.contains("Level: 42/128"));
        assert!(rendered.contains("Level source: read from device"));
        assert!(rendered.contains("Keys: default"));
    }

    #[test]
    fn verbose_mode_hides_the_extra_details_when_off() {
        let rendered = render(&state(), &KeyConfig::default());

        assert!(rendered.contains("Status"));
        assert!(!rendered.contains("Status — verbose"));
        assert!(!rendered.contains("Level source:"));
    }

    #[test]
    fn verbose_mode_reports_remembered_levels_and_custom_keys() {
        let mut state = state();
        state.verbose_mode = true;
        state.sidetone_reported = false;
        let keys = KeyConfig {
            dec1: ch('j'),
            ..KeyConfig::default()
        };

        let rendered = render(&state, &keys);

        assert!(rendered.contains("Level source: remembered by this app"));
        assert!(rendered.contains("Keys: customized"));
    }

    #[test]
    fn verbose_mode_shows_test_mode() {
        let mut state = state();
        state.verbose_mode = true;
        state.mode = Mode::Test;

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Mode: Test"));
    }

    #[test]
    fn verbose_mode_shows_battery_remaining_and_full_times() {
        let mut state = state();
        state.verbose_mode = true;
        state.time_to_empty_min = Some(144);
        state.time_to_full_min = Some(45);

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Remaining: 2h 24m left"));
        assert!(rendered.contains("Full in: 45m"));
    }

    #[test]
    fn verbose_mode_shows_only_available_battery_time() {
        let mut state = state();
        state.verbose_mode = true;
        state.time_to_empty_min = Some(144);

        let rendered = render(&state, &KeyConfig::default());
        assert!(rendered.contains("Remaining: 2h 24m left"));
        assert!(!rendered.contains("Full in:"));

        state.time_to_empty_min = None;
        state.time_to_full_min = Some(45);
        let rendered = render(&state, &KeyConfig::default());
        assert!(!rendered.contains("Remaining:"));
        assert!(rendered.contains("Full in: 45m"));
    }

    #[test]
    fn verbose_mode_omits_battery_time_when_unavailable() {
        let mut state = state();
        state.verbose_mode = true;

        let rendered = render(&state, &KeyConfig::default());

        assert!(!rendered.contains("Remaining:"));
        assert!(!rendered.contains("Full in:"));
    }

    #[test]
    fn verbose_mode_shows_chatmix_when_reported_and_omits_it_otherwise() {
        let mut state = state();
        state.verbose_mode = true;

        let rendered = render(&state, &KeyConfig::default());
        assert!(!rendered.contains("Chatmix:"));

        state.chatmix = Some(64);
        let rendered = render(&state, &KeyConfig::default());
        assert!(rendered.contains("Chatmix: 64/128"));
    }

    #[test]
    fn verbose_mode_renders_in_a_small_terminal() {
        let mut state = state();
        state.verbose_mode = true;

        let buffer = render_buffer(&state, &KeyConfig::default(), 40, 16);
        let rendered = buffer_to_string(&buffer);

        assert!(rendered.contains("Status — verbose"));
        assert_eq!(buffer.area().width, 40);
    }

    #[test]
    fn verbose_mode_shows_battery_voltage_only_when_present_and_verbose() {
        let mut state = state();
        state.battery_voltage_mv = Some(3650);

        let rendered = render(&state, &KeyConfig::default());
        assert!(!rendered.contains("Voltage:"));

        state.verbose_mode = true;
        let rendered = render(&state, &KeyConfig::default());
        assert!(rendered.contains("Voltage: 3650 mV"));

        state.battery_voltage_mv = None;
        let rendered = render(&state, &KeyConfig::default());
        assert!(!rendered.contains("Voltage:"));
    }

    #[test]
    fn verbose_mode_shows_capabilities_and_omits_an_empty_list() {
        let mut state = state();
        state.verbose_mode = true;

        let rendered = render(&state, &KeyConfig::default());
        assert!(!rendered.contains("Capabilities"));

        state.capabilities = vec![
            "sidetone".to_string(),
            "battery".to_string(),
            "chatmix".to_string(),
        ];
        let rendered = render(&state, &KeyConfig::default());
        assert!(rendered.contains("Capabilities (3): sidetone, battery, chatmix"));
    }

    #[test]
    fn verbose_mode_wraps_a_long_capability_list() {
        let mut state = state();
        state.verbose_mode = true;
        state.battery_voltage_mv = Some(3650);
        state.capabilities = [
            "sidetone",
            "battery",
            "notification sound",
            "lights",
            "inactive time",
            "chatmix",
            "voice prompts",
            "rotate to mute",
            "equalizer preset",
            "equalizer",
            "parametric equalizer",
            "microphone mute led brightness",
            "microphone volume",
            "volume limiter",
            "bluetooth when powered on",
            "bluetooth call volume",
            "microphone noise filter",
            "sidetone status",
            "anc",
            "anc startup mode",
            "anc button modes",
            "microphone attachment status",
            "microphone mute status",
            "headset volume",
            "light color",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();

        let rendered = render(&state, &KeyConfig::default());

        assert!(rendered.contains("Capabilities (25):"));
        assert!(rendered.contains("light color"));
        assert!(rendered.contains("Voltage: 3650 mV"));
        assert!(rendered.contains("Status — verbose"));
    }

    #[test]
    fn wrap_capabilities_keeps_every_line_within_width() {
        assert!(wrap_capabilities(&[], 40).is_empty());

        let capabilities: Vec<String> = [
            "sidetone",
            "microphone mute led brightness",
            "light color",
            &"x".repeat(100),
        ]
        .into_iter()
        .map(str::to_string)
        .collect();

        for width in [40, 20, 5, 1] {
            let lines = wrap_capabilities(&capabilities, width);
            assert!(!lines.is_empty(), "width {width}");
            for line in &lines {
                assert!(
                    line.chars().count() <= width,
                    "width {width}, line {line:?}"
                );
            }
            let joined: String = lines
                .iter()
                .map(|line| line.trim())
                .collect::<Vec<_>>()
                .join("")
                .replace(' ', "");
            assert!(joined.contains("sidetone"), "width {width}");
            assert!(joined.contains("lightcolor"), "width {width}");
            assert_eq!(joined.matches('x').count(), 100, "width {width}");
        }
    }

    #[test]
    fn verbose_mode_with_voltage_and_long_capabilities_is_stable_at_40x16() {
        let mut state = state();
        state.verbose_mode = true;
        state.battery_voltage_mv = Some(3650);
        state.chatmix = Some(64);
        state.capabilities = (0..40)
            .map(|index| format!("capability number {index} with a long name"))
            .collect();

        let buffer = render_buffer(&state, &KeyConfig::default(), 40, 16);
        let rendered = buffer_to_string(&buffer);

        assert_eq!(buffer.area().width, 40);
        assert!(rendered.contains("Status — verbose"));
        assert!(rendered.contains("Sidetone Level"));
        assert!(rendered.contains("←/A -1"));
    }

    #[test]
    fn renders_in_a_small_terminal() {
        for has_sidetone in [true, false] {
            let mut state = state();
            state.has_sidetone = has_sidetone;

            let buffer = render_buffer(&state, &KeyConfig::default(), 40, 16);
            let rendered = buffer_to_string(&buffer);

            assert!(rendered.contains("Headset TUI"));
            assert!(rendered.contains("Battery: 42%"));
        }
    }

    #[test]
    fn garbage_device_names_still_render() {
        let names = [
            String::new(),
            "  ".to_string(),
            "🎧 Ünïcödé 日本語 \"quoted\" — name".to_string(),
            "x".repeat(500),
        ];

        for name in names {
            let mut state = state();
            state.device_name = name;

            let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);
            let rendered = buffer_to_string(&buffer);

            assert!(rendered.contains("Battery: 42%"));
            assert!(rendered.contains("Headset TUI"));
            assert_eq!(buffer.area().width, WIDTH);
        }
    }

    pub(crate) fn eq_info(bands: u8) -> crate::equalizer::EqualizerInfo {
        crate::equalizer::EqualizerInfo::new(bands, 0.0, 0.5, -12.0, 12.0).unwrap()
    }

    pub(crate) fn eq_band(
        freq: u16,
        gain: f64,
        q: f64,
        kind: crate::equalizer::ParametricKind,
    ) -> crate::equalizer::ParametricBand {
        crate::equalizer::ParametricBand {
            freq,
            gain,
            q,
            kind,
        }
    }

    #[test]
    fn wide_footer_reserves_three_rows_and_trims_secondary_groups_on_short_terminals() {
        let wide = buffer_to_string(&render_buffer(&state(), &KeyConfig::default(), 200, 24));
        for expected in [
            "Sidetone   ↓/S -10 · ←/A -1 · →/D +1 · ↑/W +10 · F full · E none",
            "Presets    1-5: 0,32,64,96,128",
            "V verbose · C config · M device · P headset · ? help · Q quit",
        ] {
            assert!(wide.contains(expected), "{expected:?} missing:\n{wide}");
        }

        // Enough height for two footer rows: presets and verbose/headset go.
        let two_rows = buffer_to_string(&render_buffer(&state(), &KeyConfig::default(), 200, 13));
        assert!(
            two_rows.contains("Sidetone   ↓/S -10 · ←/A -1 · →/D +1 · ↑/W +10 · F full · E none"),
            "{two_rows}"
        );
        assert!(
            two_rows.contains("C config · M device · ? help · Q quit"),
            "{two_rows}"
        );
        assert!(!two_rows.contains("Presets"), "{two_rows}");
        assert!(!two_rows.contains("V verbose"), "{two_rows}");
        assert!(!two_rows.contains("P headset"), "{two_rows}");

        // Only one footer row left: keep core help/quit and the primary actions.
        let one_row = buffer_to_string(&render_buffer(&state(), &KeyConfig::default(), 200, 12));
        assert!(one_row.contains("? help"), "{one_row}");
        assert!(one_row.contains("Q quit"), "{one_row}");
        assert!(one_row.contains("←/A -1"), "{one_row}");
        assert!(!one_row.contains("Presets"), "{one_row}");
        assert!(!one_row.contains("V verbose"), "{one_row}");
    }

    #[test]
    fn tiny_terminals_still_render_the_computed_footer() {
        for (width, height) in [(40, 12), (60, 16)] {
            let buffer = render_buffer(&state(), &KeyConfig::default(), width, height);
            let rendered = buffer_to_string(&buffer);

            assert_eq!(buffer.area().width, width);
            assert_eq!(buffer.area().height, height);
            assert!(
                rendered.contains("Headset TUI"),
                "{width}x{height}:\n{rendered}"
            );
            assert!(
                rendered.contains("? help") && rendered.contains("Q quit"),
                "{width}x{height}:\n{rendered}"
            );
            assert!(
                !rendered.contains("Terminal too small"),
                "{width}x{height}:\n{rendered}"
            );
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= usize::from(width)),
                "{width}x{height}:\n{rendered}"
            );
        }
    }

    fn assert_too_small_text(rendered: &str, width: u16, height: u16) {
        assert!(
            compact_text(rendered).contains(&compact_text(TOO_SMALL_MESSAGE)),
            "{width}x{height}:\n{rendered}"
        );
        assert!(
            rendered
                .lines()
                .all(|line| line.chars().count() <= usize::from(width)),
            "{width}x{height}:\n{rendered}"
        );
    }

    fn assert_too_small(buffer: &Buffer, width: u16, height: u16) {
        assert_eq!(buffer.area().width, width);
        assert_eq!(buffer.area().height, height);
        assert_too_small_text(&buffer_to_string(buffer), width, height);
    }

    #[test]
    fn terminals_below_minimum_show_a_centered_hint_on_every_draw_path() {
        let state = state();
        let keys = KeyConfig::default();
        let editor = editor();
        let device =
            DeviceEditor::new("Test Device", vec!["lights".to_string()], None, None, false);
        let picker = DevicePicker::new(Vec::new(), None);

        for (width, height) in [(20, 5), (39, 9), (40, 11), (39, 12)] {
            assert_too_small(&render_buffer(&state, &keys, width, height), width, height);
            assert_too_small_text(
                &render_with_editor(&state, &keys, &editor, width, height),
                width,
                height,
            );
            assert_too_small_text(
                &render_with_device(&state, &device, width, height),
                width,
                height,
            );
            assert_too_small_text(
                &render_with_picker(&state, &picker, width, height),
                width,
                height,
            );
            assert_too_small_text(
                &render_with_help(&state, &keys, width, height),
                width,
                height,
            );
        }

        let buffer = render_buffer(&state, &keys, 20, 5);
        let rendered = buffer_to_string(&buffer);
        let (_, y) = find_text(&buffer, "Terminal").expect("message rendered");
        assert!(y > 0 && y < buffer.area().height - 1, "{rendered}");
    }

    #[test]
    fn minimum_size_renders_normal_screens_without_the_too_small_hint() {
        let state = state();
        let keys = KeyConfig::default();
        let editor = editor();
        let device =
            DeviceEditor::new("Test Device", vec!["lights".to_string()], None, None, false);
        let picker = DevicePicker::new(Vec::new(), None);

        let screens = [
            buffer_to_string(&render_buffer(&state, &keys, 40, 12)),
            render_with_editor(&state, &keys, &editor, 40, 12),
            render_with_device(&state, &device, 40, 12),
            render_with_picker(&state, &picker, 40, 12),
            render_with_help(&state, &keys, 40, 12),
        ];
        for rendered in screens {
            assert!(
                !rendered.contains(TOO_SMALL_MESSAGE),
                "minimum size should render the normal layout:\n{rendered}"
            );
        }
    }

    #[test]
    fn long_error_message_wraps_in_the_main_screen() {
        let mut state = state();
        state.last_error = Some(LONG_ERROR.to_string());

        let buffer = render_buffer(&state, &KeyConfig::default(), WIDTH, HEIGHT);
        let rendered = buffer_to_string(&buffer);

        assert_wrapped_text(&rendered, LONG_ERROR);
        assert_cell_style(&buffer, "headsetcontrol failed", theme().error());
        assert!(
            rendered
                .lines()
                .all(|line| line.chars().count() <= usize::from(WIDTH)),
            "{rendered}"
        );
    }
}
