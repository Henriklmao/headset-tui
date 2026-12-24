use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Clear},
};

use super::Theme;

/// Centered modal frame: clear region, bordered block and its inner area.
pub(super) struct ModalFrame {
    pub(super) rect: Rect,
    pub(super) block: Block<'static>,
    pub(super) inner: Rect,
}

impl ModalFrame {
    pub(super) fn new(
        area: Rect,
        max_width: u16,
        desired_height: u16,
        title: impl Into<Line<'static>>,
        theme: &Theme,
    ) -> Self {
        let width = area.width.saturating_sub(4).min(max_width);
        let height = desired_height.min(area.height);
        let x = area.x + area.width.saturating_sub(width) / 2;
        let y = area.y + area.height.saturating_sub(height) / 2;
        Self::from_rect(Rect::new(x, y, width, height), title, theme)
    }

    pub(super) fn from_rect(rect: Rect, title: impl Into<Line<'static>>, theme: &Theme) -> Self {
        let block = Block::default()
            .borders(Borders::ALL)
            .title(title)
            .border_style(theme.accent())
            .title_style(theme.heading());
        let inner = block.inner(rect);
        Self { rect, block, inner }
    }

    /// Clear and draw the modal block, returning its inner content area.
    pub(super) fn render(self, f: &mut Frame) -> Rect {
        f.render_widget(Clear, self.rect);
        f.render_widget(self.block, self.rect);
        self.inner
    }
}

/// Visible slice and boundary indicators for a scrollable list.
pub(super) struct ScrollWindow {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) show_up: bool,
    pub(super) show_down: bool,
    pub(super) draw_indicators: bool,
    hidden_above: usize,
    hidden_below: usize,
}

fn window_start(total: usize, selected: usize, content_height: usize) -> usize {
    let mut start = 0usize;
    if selected >= content_height {
        start = selected + 1 - content_height;
    }
    start = start.min(total.saturating_sub(content_height));
    if selected < start {
        start = selected;
    }
    start
}

impl ScrollWindow {
    pub(super) fn new(total: usize, selected: usize, height: usize) -> Self {
        if height == 0 {
            return Self {
                start: 0,
                end: 0,
                show_up: false,
                show_down: false,
                draw_indicators: false,
                hidden_above: 0,
                hidden_below: 0,
            };
        }
        let scrolling = total > height;
        if !scrolling {
            return Self {
                start: 0,
                end: total,
                show_up: false,
                show_down: false,
                draw_indicators: false,
                hidden_above: 0,
                hidden_below: 0,
            };
        }

        // Indicator rows only consume space when they are actually drawn, so
        // start from the one-indicator layout and grow/shrink to fit.
        let mut content_height = height.saturating_sub(1).max(1);
        for _ in 0..4 {
            let start = window_start(total, selected, content_height);
            let end = (start + content_height).min(total);
            let indicators = usize::from(start > 0) + usize::from(end < total);
            let next = height.saturating_sub(indicators).max(1);
            if next == content_height {
                break;
            }
            content_height = next;
        }

        let start = window_start(total, selected, content_height);
        let end = (start + content_height).min(total);
        let show_up = start > 0;
        let show_down = end < total;
        let draw_indicators = height >= 3 && (show_up || show_down);
        Self {
            start,
            end,
            show_up,
            show_down,
            draw_indicators,
            hidden_above: start,
            hidden_below: total.saturating_sub(end),
        }
    }

    /// Compact indicator for an explicit number of hidden rows above.
    pub(super) fn up_indicator_for(&self, hidden: usize, style: Style) -> Option<Line<'static>> {
        (self.draw_indicators && self.show_up && hidden > 0)
            .then(|| Line::from(Span::styled(format!("▲ {hidden}"), style)))
    }

    /// Compact indicator for an explicit number of hidden rows below.
    pub(super) fn down_indicator_for(&self, hidden: usize, style: Style) -> Option<Line<'static>> {
        (self.draw_indicators && self.show_down && hidden > 0)
            .then(|| Line::from(Span::styled(format!("▼ {hidden}"), style)))
    }

    /// Compact indicator for rows hidden above the visible slice.
    pub(super) fn up_indicator(&self, style: Style) -> Option<Line<'static>> {
        self.up_indicator_for(self.hidden_above, style)
    }

    /// Compact indicator for rows hidden below the visible slice.
    pub(super) fn down_indicator(&self, style: Style) -> Option<Line<'static>> {
        self.down_indicator_for(self.hidden_below, style)
    }
}

/// Split `text` into lines of at most `width` terminal columns.
///
/// Explicit newlines are preserved, wrapping prefers whitespace boundaries,
/// and words wider than the available width are hard-split.
pub(super) fn wrap_message(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if text.is_empty() {
        return vec![String::new()];
    }

    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        wrap_paragraph(paragraph, width, &mut lines);
    }
    lines
}

fn wrap_paragraph(paragraph: &str, width: usize, lines: &mut Vec<String>) {
    if paragraph.is_empty() {
        lines.push(String::new());
        return;
    }
    let chars: Vec<char> = paragraph.chars().collect();
    if display_width(&chars) <= width {
        lines.push(paragraph.to_string());
        return;
    }

    let mut start = 0usize;
    while start < chars.len() {
        if display_width(&chars[start..]) <= width {
            lines.push(chars[start..].iter().collect());
            break;
        }
        let mut limit = start;
        let mut used = 0usize;
        while limit < chars.len() {
            let char_width = display_char_width(chars[limit]);
            if used + char_width > width && limit > start {
                break;
            }
            used += char_width;
            limit += 1;
            if used >= width {
                break;
            }
        }
        let search_end = (limit + 1).min(chars.len());
        let break_at = (start + 1..search_end).rev().find(|&index| {
            chars[index].is_whitespace() && chars[start..index].iter().any(|c| !c.is_whitespace())
        });
        if let Some(space) = break_at {
            let line: String = chars[start..space].iter().collect();
            lines.push(line.trim_end().to_string());
            start = space + 1;
            while start < chars.len() && chars[start].is_whitespace() {
                start += 1;
            }
            continue;
        }

        // Drop leading whitespace before an overlong word instead of emitting a
        // blank line made of indentation only.
        if let Some(offset) = chars[start..].iter().position(|c| !c.is_whitespace()) {
            if offset > 0 {
                start += offset;
                continue;
            }
        } else {
            let end = if limit == start {
                (start + 1).min(chars.len())
            } else {
                limit
            };
            lines.push(chars[start..end].iter().collect());
            start = end;
            continue;
        }

        let end = if limit == start {
            (start + 1).min(chars.len())
        } else {
            limit
        };
        lines.push(chars[start..end].iter().collect());
        start = end;
    }
}

fn display_char_width(character: char) -> usize {
    unicode_width::UnicodeWidthChar::width(character).unwrap_or(1)
}

fn display_width(chars: &[char]) -> usize {
    chars
        .iter()
        .map(|&character| display_char_width(character))
        .sum()
}

/// Fit `text` into `width` terminal columns, truncating and padding with
/// spaces based on display width rather than character count.
pub(super) fn fit_display_width(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let mut fitted = String::new();
    let mut used = 0usize;
    for character in text.chars() {
        let char_width = display_char_width(character);
        if used + char_width > width {
            break;
        }
        fitted.push(character);
        used += char_width;
    }
    if used < width {
        fitted.push_str(&" ".repeat(width - used));
    }
    fitted
}

/// Append `text` wrapped to `width`, styled with `style`.
pub(super) fn push_wrapped(lines: &mut Vec<Line<'static>>, text: &str, width: usize, style: Style) {
    for line in wrap_message(text, width) {
        lines.push(Line::from(Span::styled(line, style)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_message_prefers_word_boundaries_and_splits_long_words() {
        assert_eq!(
            wrap_message("alpha beta gamma", 11),
            vec!["alpha beta".to_string(), "gamma".to_string()]
        );
        assert_eq!(
            wrap_message("abcdefghij", 4),
            vec!["abcd".to_string(), "efgh".to_string(), "ij".to_string()]
        );
        assert_eq!(wrap_message("short", 10), vec!["short".to_string()]);
        assert_eq!(wrap_message("", 10), vec![String::new()]);
    }

    #[test]
    fn wrap_message_honors_explicit_newlines() {
        assert_eq!(
            wrap_message("first line\nsecond line", 40),
            vec!["first line".to_string(), "second line".to_string()]
        );
        assert_eq!(
            wrap_message("first\n\nthird", 40),
            vec!["first".to_string(), String::new(), "third".to_string()]
        );
        assert_eq!(
            wrap_message("alpha\nbeta gamma", 8),
            vec!["alpha".to_string(), "beta".to_string(), "gamma".to_string()]
        );
    }

    #[test]
    fn wrap_message_skips_leading_whitespace_before_an_overlong_word() {
        assert_eq!(
            wrap_message("   abcdefghij", 4),
            vec!["abcd".to_string(), "efgh".to_string(), "ij".to_string()]
        );
        assert_eq!(
            wrap_message("     abcdef", 4),
            vec!["abcd".to_string(), "ef".to_string()]
        );
        assert_eq!(wrap_message("   ab", 4), vec!["ab".to_string()]);
        assert!(
            wrap_message("   abcdefghij", 4)
                .iter()
                .all(|line| !line.trim().is_empty())
        );
    }

    #[test]
    fn wrap_message_counts_wide_characters_by_display_width() {
        assert_eq!(
            wrap_message("低音增强", 4),
            vec!["低音".to_string(), "增强".to_string()]
        );
        assert_eq!(
            wrap_message("低音增强", 6),
            vec!["低音增".to_string(), "强".to_string()]
        );
        for line in wrap_message("低音增强超长名称测试", 7) {
            assert!(
                unicode_width::UnicodeWidthStr::width(line.as_str()) <= 7,
                "{line:?}"
            );
        }
    }

    #[test]
    fn fit_display_width_truncates_and_pads_using_columns() {
        assert_eq!(fit_display_width("Bass", 6), "Bass  ");
        let fitted = fit_display_width("低音增强", 5);
        assert_eq!(fitted, "低音 ");
        assert_eq!(unicode_width::UnicodeWidthStr::width(fitted.as_str()), 5);
        assert_eq!(fit_display_width("abcdef", 4), "abcd");
        assert_eq!(fit_display_width("低音", 0), "");
    }

    #[test]
    fn scroll_window_uses_the_row_of_hidden_empty_indicator() {
        let end = ScrollWindow::new(20, 19, 5);
        assert!(end.show_up);
        assert!(!end.show_down);
        assert!(end.draw_indicators);
        assert_eq!(end.end - end.start, 4);

        let start = ScrollWindow::new(20, 0, 5);
        assert!(!start.show_up);
        assert!(start.show_down);
        assert_eq!(start.end - start.start, 4);

        let empty = ScrollWindow::new(20, 0, 0);
        assert_eq!(empty.end - empty.start, 0);
        assert!(!empty.draw_indicators);
    }

    #[test]
    fn scroll_window_compact_indicators_only_show_hidden_directions() {
        let style = Style::default();
        let end = ScrollWindow::new(20, 19, 5);
        assert_eq!(
            end.up_indicator(style)
                .map(|line| line.to_string())
                .as_deref(),
            Some("▲ 16")
        );
        assert!(end.down_indicator(style).is_none());

        let start = ScrollWindow::new(20, 0, 5);
        assert!(start.up_indicator(style).is_none());
        assert_eq!(
            start
                .down_indicator(style)
                .map(|line| line.to_string())
                .as_deref(),
            Some("▼ 16")
        );

        let middle = ScrollWindow::new(20, 10, 5);
        assert_eq!(
            middle
                .up_indicator(style)
                .map(|line| line.to_string())
                .as_deref(),
            Some("▲ 8")
        );
        assert_eq!(
            middle
                .down_indicator(style)
                .map(|line| line.to_string())
                .as_deref(),
            Some("▼ 9")
        );

        let fits = ScrollWindow::new(4, 1, 5);
        assert!(fits.up_indicator(style).is_none());
        assert!(fits.down_indicator(style).is_none());

        assert!(middle.up_indicator_for(0, style).is_none());
        assert!(middle.down_indicator_for(0, style).is_none());
        assert_eq!(
            middle
                .up_indicator_for(7, style)
                .map(|line| line.to_string())
                .as_deref(),
            Some("▲ 7")
        );
        assert_eq!(
            middle
                .down_indicator_for(4, style)
                .map(|line| line.to_string())
                .as_deref(),
            Some("▼ 4")
        );
    }

    #[test]
    fn scroll_window_keeps_selection_at_top_without_a_phantom_up_indicator() {
        let style = Style::default();
        for height in [3, 4, 5, 6] {
            for selected in 0..=height - 2 {
                let window = ScrollWindow::new(40, selected, height);
                assert_eq!(window.start, 0, "height {height}, selected {selected}");
                assert!(!window.show_up, "height {height}, selected {selected}");
                assert!(window.up_indicator(style).is_none());
                assert!(window.show_down, "height {height}, selected {selected}");
                assert_eq!(window.end - window.start, height - 1);
            }
        }

        let height = 5;
        let window = ScrollWindow::new(40, height - 1, height);
        assert!(window.start > 0);
        assert!(window.show_up);
        assert_eq!(
            window
                .up_indicator(style)
                .map(|line| line.to_string())
                .as_deref(),
            Some("▲ 2")
        );
    }
}
