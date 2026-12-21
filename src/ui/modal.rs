use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Clear},
};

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
    ) -> Self {
        let width = area.width.saturating_sub(4).min(max_width);
        let height = desired_height.min(area.height);
        let x = area.x + area.width.saturating_sub(width) / 2;
        let y = area.y + area.height.saturating_sub(height) / 2;
        let rect = Rect::new(x, y, width, height);
        let block = Block::default()
            .borders(Borders::ALL)
            .title(title)
            .border_style(Style::default().fg(Color::Cyan));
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
}

impl ScrollWindow {
    pub(super) fn new(total: usize, selected: usize, height: usize) -> Self {
        let scrolling = total > height;
        let content_height = if scrolling {
            height.saturating_sub(2).max(1)
        } else {
            total.max(1)
        };

        let mut start = 0usize;
        if scrolling && selected >= content_height {
            start = selected + 1 - content_height;
        }
        if scrolling {
            start = start.min(total.saturating_sub(content_height));
        }
        if scrolling && selected < start {
            start = selected;
        }
        let end = (start + content_height).min(total);
        let show_up = scrolling && start > 0;
        let show_down = scrolling && end < total;
        let draw_indicators = scrolling && height >= 3;
        Self {
            start,
            end,
            show_up,
            show_down,
            draw_indicators,
        }
    }
}

/// Split `text` into lines of at most `width` terminal columns.
pub(super) fn wrap_message(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if text.is_empty() {
        return vec![String::new()];
    }
    text.chars()
        .collect::<Vec<_>>()
        .chunks(width)
        .map(|chunk| chunk.iter().collect())
        .collect()
}

/// Greedily pack footer hints into lines no wider than `width`.
pub(super) fn footer_lines(hints: &[String], width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for hint in hints {
        if current.is_empty() {
            current.push_str(hint);
        } else if current.chars().count() + 1 + hint.chars().count() <= width {
            current.push(' ');
            current.push_str(hint);
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(hint);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}
