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
