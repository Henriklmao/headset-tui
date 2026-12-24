//! Light color picker palette, state and shared layout.
//!
//! The picker shows an 8-column by 5-row palette:
//! row 0 is grayscale, rows 1-4 are light, vivid, dark and deep variants of
//! red, orange, yellow, green, cyan, blue, violet and magenta. The layout
//! helper is shared by rendering and mouse hit testing so the grid geometry
//! cannot drift.

use crate::device_editor::LIGHT_COLOR_ERROR;
use crate::headset::Rgb;
use crossterm::event::KeyCode;
use ratatui::layout::Rect;

/// Number of palette rows (grayscale plus four hue brightness levels).
pub(crate) const PICKER_ROWS: usize = 5;
/// Number of palette columns (eight hues / grayscale steps).
pub(crate) const PICKER_COLS: usize = 8;

const PICKER_MODAL_MAX_WIDTH: u16 = 60;
const PICKER_MODAL_HEIGHT: u16 = 13;
const PICKER_GLYPH_WIDTH: u16 = 3;
const PICKER_GAP_WIDTH: u16 = 1;
const PICKER_GRID_WIDTH: u16 =
    1 + PICKER_COLS as u16 * PICKER_GLYPH_WIDTH + (PICKER_COLS as u16 - 1) * PICKER_GAP_WIDTH;

const GRAYSCALE: [Rgb; PICKER_COLS] = [
    Rgb::new(0x00, 0x00, 0x00),
    Rgb::new(0x24, 0x24, 0x24),
    Rgb::new(0x49, 0x49, 0x49),
    Rgb::new(0x6d, 0x6d, 0x6d),
    Rgb::new(0x92, 0x92, 0x92),
    Rgb::new(0xb6, 0xb6, 0xb6),
    Rgb::new(0xdb, 0xdb, 0xdb),
    Rgb::new(0xff, 0xff, 0xff),
];

const HUES: [Rgb; PICKER_COLS] = [
    Rgb::new(255, 0, 0),
    Rgb::new(255, 128, 0),
    Rgb::new(255, 255, 0),
    Rgb::new(0, 255, 0),
    Rgb::new(0, 255, 255),
    Rgb::new(0, 0, 255),
    Rgb::new(128, 0, 255),
    Rgb::new(255, 0, 255),
];

const fn mix_channel(value: u8, target: u8, target_percent: u16) -> u8 {
    ((value as u16 * (100 - target_percent) + target as u16 * target_percent + 50) / 100) as u8
}

const fn mix_color(color: Rgb, target: u8, target_percent: u16) -> Rgb {
    Rgb::new(
        mix_channel(color.r, target, target_percent),
        mix_channel(color.g, target, target_percent),
        mix_channel(color.b, target, target_percent),
    )
}

const fn build_palette() -> [Rgb; PICKER_ROWS * PICKER_COLS] {
    let mut palette = [Rgb::new(0, 0, 0); PICKER_ROWS * PICKER_COLS];
    let mut column = 0;
    while column < PICKER_COLS {
        palette[column] = GRAYSCALE[column];
        column += 1;
    }

    column = 0;
    while column < PICKER_COLS {
        let hue = HUES[column];
        palette[PICKER_COLS + column] = mix_color(hue, 255, 50);
        palette[2 * PICKER_COLS + column] = hue;
        palette[3 * PICKER_COLS + column] = mix_color(hue, 0, 35);
        palette[4 * PICKER_COLS + column] = mix_color(hue, 0, 65);
        column += 1;
    }
    palette
}

static LIGHT_COLOR_PALETTE: [Rgb; PICKER_ROWS * PICKER_COLS] = build_palette();

/// Palette color at `(row, column)`.
pub(crate) fn palette_color(row: usize, column: usize) -> Rgb {
    LIGHT_COLOR_PALETTE[row * PICKER_COLS + column]
}

fn squared_distance(left: Rgb, right: Rgb) -> u32 {
    let dr = u32::from(left.r.abs_diff(right.r));
    let dg = u32::from(left.g.abs_diff(right.g));
    let db = u32::from(left.b.abs_diff(right.b));
    dr * dr + dg * dg + db * db
}

/// Palette index closest to `color` using squared RGB distance.
///
/// Ties pick the first palette entry in row-major order.
fn nearest_palette_index(color: Rgb) -> usize {
    let mut best_index = 0;
    let mut best_distance = u32::MAX;
    for (index, candidate) in LIGHT_COLOR_PALETTE.iter().copied().enumerate() {
        let distance = squared_distance(color, candidate);
        if distance < best_distance {
            best_index = index;
            best_distance = distance;
        }
    }
    best_index
}

/// Contrasting text color for a swatch background.
pub(crate) fn contrast_color(color: Rgb) -> Rgb {
    let luminance = 299 * u32::from(color.r) + 587 * u32::from(color.g) + 114 * u32::from(color.b);
    if luminance >= 128_000 {
        Rgb::new(0, 0, 0)
    } else {
        Rgb::new(255, 255, 255)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PickerMode {
    Grid,
    Hex { buffer: String, fresh: bool },
}

/// Result of handling a picker key or mouse action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ColorPickerAction {
    Continue,
    Close,
    Apply(Rgb),
}

/// Keyboard state of the light color picker popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ColorPicker {
    original: Rgb,
    row: usize,
    col: usize,
    mode: PickerMode,
    error: Option<String>,
}

impl ColorPicker {
    /// Open the picker for `current`, highlighting the nearest palette color.
    pub(crate) fn new(current: Rgb) -> Self {
        let index = nearest_palette_index(current);
        Self {
            original: current,
            row: index / PICKER_COLS,
            col: index % PICKER_COLS,
            mode: PickerMode::Grid,
            error: None,
        }
    }

    pub(crate) fn row(&self) -> usize {
        self.row
    }

    pub(crate) fn col(&self) -> usize {
        self.col
    }

    pub(crate) fn highlighted_color(&self) -> Rgb {
        palette_color(self.row, self.col)
    }

    pub(crate) fn is_hex_mode(&self) -> bool {
        matches!(self.mode, PickerMode::Hex { .. })
    }

    /// Current hex input buffer (empty in grid mode).
    pub(crate) fn hex_buffer(&self) -> &str {
        match &self.mode {
            PickerMode::Hex { buffer, .. } => buffer,
            PickerMode::Grid => "",
        }
    }

    /// Live preview color when the hex buffer is a complete valid color.
    pub(crate) fn hex_preview(&self) -> Option<Rgb> {
        match &self.mode {
            PickerMode::Hex { buffer, .. } => Rgb::parse(buffer),
            PickerMode::Grid => None,
        }
    }

    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn apply(&mut self, color: Rgb) -> ColorPickerAction {
        self.error = None;
        if color == self.original {
            ColorPickerAction::Close
        } else {
            ColorPickerAction::Apply(color)
        }
    }

    fn apply_highlighted(&mut self) -> ColorPickerAction {
        let color = self.highlighted_color();
        self.apply(color)
    }

    fn toggle_mode(&mut self) {
        if self.is_hex_mode() {
            self.mode = PickerMode::Grid;
        } else {
            let prefill = self.highlighted_color().to_hex();
            self.mode = PickerMode::Hex {
                buffer: prefill,
                fresh: true,
            };
        }
        self.error = None;
    }

    fn handle_hex_char(&mut self, character: char) {
        if !character.is_ascii_hexdigit() {
            return;
        }
        let PickerMode::Hex { buffer, fresh } = &mut self.mode else {
            return;
        };
        let mut next = if *fresh {
            *fresh = false;
            String::new()
        } else {
            buffer.clone()
        };
        if next.len() < 6 {
            next.push(character.to_ascii_lowercase());
            *buffer = next;
            self.error = None;
        }
    }

    fn handle_hex_backspace(&mut self) {
        if let PickerMode::Hex { buffer, fresh } = &mut self.mode {
            buffer.pop();
            *fresh = false;
        }
        self.error = None;
    }

    fn handle_hex_enter(&mut self) -> ColorPickerAction {
        let parsed = match &self.mode {
            PickerMode::Hex { buffer, .. } => Rgb::parse(buffer),
            PickerMode::Grid => return self.apply_highlighted(),
        };
        match parsed {
            Some(color) => self.apply(color),
            None => {
                self.error = Some(LIGHT_COLOR_ERROR.to_string());
                ColorPickerAction::Continue
            }
        }
    }

    /// Update the highlighted swatch on grid-mode mouse hover without
    /// applying it; hex mode ignores mouse events.
    pub(crate) fn hover_cell(&mut self, row: usize, col: usize) {
        if self.is_hex_mode() {
            return;
        }
        if row < PICKER_ROWS && col < PICKER_COLS {
            self.row = row;
            self.col = col;
        }
    }

    /// Select a grid palette cell and return the click apply action; hex mode
    /// ignores mouse events.
    pub(crate) fn click_cell(&mut self, row: usize, col: usize) -> ColorPickerAction {
        if self.is_hex_mode() || row >= PICKER_ROWS || col >= PICKER_COLS {
            return ColorPickerAction::Continue;
        }
        self.row = row;
        self.col = col;
        self.error = None;
        self.apply(palette_color(row, col))
    }

    fn move_selection(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Left => self.col = (self.col + PICKER_COLS - 1) % PICKER_COLS,
            KeyCode::Right => self.col = (self.col + 1) % PICKER_COLS,
            KeyCode::Up => self.row = (self.row + PICKER_ROWS - 1) % PICKER_ROWS,
            KeyCode::Down => self.row = (self.row + 1) % PICKER_ROWS,
            KeyCode::Home => {
                self.row = 0;
                self.col = 0;
            }
            KeyCode::End => {
                self.row = PICKER_ROWS - 1;
                self.col = PICKER_COLS - 1;
            }
            _ => return false,
        }
        true
    }

    /// Apply one key press to the picker. Shortcut modifiers are filtered by
    /// the caller before this runs.
    pub(crate) fn handle_key_code(&mut self, code: KeyCode) -> ColorPickerAction {
        match &mut self.mode {
            PickerMode::Grid => match code {
                KeyCode::Tab => {
                    self.toggle_mode();
                    ColorPickerAction::Continue
                }
                KeyCode::Esc => {
                    self.error = None;
                    ColorPickerAction::Close
                }
                KeyCode::Enter => self.apply_highlighted(),
                KeyCode::Char(' ') => self.apply_highlighted(),
                KeyCode::Left
                | KeyCode::Right
                | KeyCode::Up
                | KeyCode::Down
                | KeyCode::Home
                | KeyCode::End => {
                    self.move_selection(code);
                    self.error = None;
                    ColorPickerAction::Continue
                }
                _ => ColorPickerAction::Continue,
            },
            PickerMode::Hex { .. } => match code {
                KeyCode::Tab => {
                    self.toggle_mode();
                    ColorPickerAction::Continue
                }
                KeyCode::Esc => {
                    self.error = None;
                    ColorPickerAction::Close
                }
                KeyCode::Backspace => {
                    self.handle_hex_backspace();
                    ColorPickerAction::Continue
                }
                KeyCode::Enter => self.handle_hex_enter(),
                KeyCode::Char(character) => {
                    self.handle_hex_char(character);
                    ColorPickerAction::Continue
                }
                _ => ColorPickerAction::Continue,
            },
        }
    }
}

/// Shared modal and grid geometry for rendering and pointer hit testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ColorPickerLayout {
    pub(crate) modal: Rect,
    pub(crate) inner: Rect,
    pub(crate) preview_row: u16,
    pub(crate) grid_row: u16,
    pub(crate) error_row: u16,
    pub(crate) grid_pad: u16,
    pub(crate) grid_x: u16,
    pub(crate) grid_y: u16,
}

impl ColorPickerLayout {
    pub(crate) fn new(area: Rect) -> Self {
        let width = area.width.saturating_sub(4).min(PICKER_MODAL_MAX_WIDTH);
        let height = PICKER_MODAL_HEIGHT.min(area.height);
        let x = area.x + area.width.saturating_sub(width) / 2;
        let y = area.y + area.height.saturating_sub(height) / 2;
        let modal = Rect::new(x, y, width, height);
        let inner = if width >= 2 && height >= 2 {
            Rect::new(x + 1, y + 1, width - 2, height - 2)
        } else {
            Rect::new(x, y, 0, 0)
        };
        let extra_rows = inner.height.saturating_sub(7);
        let top_padding = u16::from(extra_rows >= 2);
        let preview_row = if inner.height == 0 { 0 } else { top_padding };
        let mid_gap = u16::from(extra_rows >= 4);
        let grid_row = preview_row.saturating_add(1).saturating_add(mid_gap);
        let error_row = inner.height.saturating_sub(1);
        let grid_pad = inner.width.saturating_sub(PICKER_GRID_WIDTH) / 2;
        let grid_x = inner.x.saturating_add(grid_pad);
        let grid_y = inner.y.saturating_add(grid_row);
        Self {
            modal,
            inner,
            preview_row,
            grid_row,
            error_row,
            grid_pad,
            grid_x,
            grid_y,
        }
    }

    /// Palette `(row, column)` under terminal cell `(column, row)`.
    ///
    /// Degenerate layouts with an empty inner area and pointers outside the
    /// unwrapped inner rect are rejected before grid math.
    pub(crate) fn cell_at(&self, column: u16, row: u16) -> Option<(usize, usize)> {
        if self.inner.width == 0 || self.inner.height == 0 {
            return None;
        }
        if column < self.inner.left()
            || column >= self.inner.right()
            || row < self.inner.top()
            || row >= self.inner.bottom()
        {
            return None;
        }
        let grid_bottom = self.grid_y.saturating_add(PICKER_ROWS as u16);
        if row < self.grid_y || row >= grid_bottom {
            return None;
        }
        let cells_start = self.grid_x.saturating_add(1);
        if column < cells_start {
            return None;
        }
        let offset = column - cells_start;
        let cells_width = PICKER_GRID_WIDTH.saturating_sub(1);
        if offset >= cells_width {
            return None;
        }
        let grid_row = usize::from(row - self.grid_y);
        let column_step = PICKER_GLYPH_WIDTH + PICKER_GAP_WIDTH;
        let grid_col = (usize::from(offset) / usize::from(column_step)).min(PICKER_COLS - 1);
        Some((grid_row, grid_col))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_picker(current: Rgb) -> ColorPicker {
        ColorPicker::new(current)
    }

    #[test]
    fn palette_has_expected_grayscale_and_hue_rows() {
        assert_eq!(PICKER_ROWS, 5);
        assert_eq!(PICKER_COLS, 8);
        assert_eq!(
            GRAYSCALE,
            [
                Rgb::new(0x00, 0x00, 0x00),
                Rgb::new(0x24, 0x24, 0x24),
                Rgb::new(0x49, 0x49, 0x49),
                Rgb::new(0x6d, 0x6d, 0x6d),
                Rgb::new(0x92, 0x92, 0x92),
                Rgb::new(0xb6, 0xb6, 0xb6),
                Rgb::new(0xdb, 0xdb, 0xdb),
                Rgb::new(0xff, 0xff, 0xff),
            ]
        );
        for (column, hue) in HUES.iter().enumerate() {
            assert_eq!(palette_color(2, column), *hue);
            let light = palette_color(1, column);
            let dark = palette_color(3, column);
            let deep = palette_color(4, column);
            assert_eq!(light, mix_color(*hue, 255, 50));
            assert_eq!(dark, mix_color(*hue, 0, 35));
            assert_eq!(deep, mix_color(*hue, 0, 65));
        }
        assert_eq!(palette_color(0, 0), Rgb::new(0, 0, 0));
        assert_eq!(palette_color(0, 7), Rgb::new(255, 255, 255));
        assert_eq!(palette_color(1, 0), Rgb::new(255, 128, 128));
        assert_eq!(palette_color(1, 5), Rgb::new(128, 128, 255));
        assert_eq!(palette_color(3, 5), Rgb::new(0, 0, 166));
        assert_eq!(palette_color(4, 5), Rgb::new(0, 0, 89));
        assert_eq!(palette_color(4, 0), Rgb::new(89, 0, 0));
    }

    #[test]
    fn nearest_palette_matches_exact_approximate_and_custom_colors() {
        assert_eq!(
            nearest_palette_index(Rgb::new(255, 255, 255)),
            7,
            "white is the last grayscale entry"
        );
        assert_eq!(nearest_palette_index(Rgb::new(0, 0, 0)), 0);
        assert_eq!(nearest_palette_index(Rgb::new(0, 0, 255)), 2 * 8 + 5);
        assert_eq!(nearest_palette_index(Rgb::new(254, 0, 0)), 2 * 8);
        assert_eq!(nearest_palette_index(Rgb::new(250, 250, 250)), 7);
        assert_eq!(nearest_palette_index(Rgb::new(0x1a, 0x2b, 0x3c)), 1);
        assert_eq!(nearest_palette_index(Rgb::new(10, 10, 10)), 0);
        assert_eq!(nearest_palette_index(Rgb::new(0x20, 0x20, 0x20)), 1);
        // Ties pick the earlier row-major entry.
        let midpoint = Rgb::new(0x12, 0x12, 0x12);
        assert_eq!(nearest_palette_index(midpoint), 0);
    }

    #[test]
    fn arrow_navigation_wraps_and_home_end_jump_to_corners() {
        let mut picker = make_picker(Rgb::new(255, 255, 255));
        assert_eq!((picker.row(), picker.col()), (0, 7));

        assert_eq!(
            picker.handle_key_code(KeyCode::Right),
            ColorPickerAction::Continue
        );
        assert_eq!((picker.row(), picker.col()), (0, 0));
        assert_eq!(
            picker.handle_key_code(KeyCode::Left),
            ColorPickerAction::Continue
        );
        assert_eq!((picker.row(), picker.col()), (0, 7));
        assert_eq!(
            picker.handle_key_code(KeyCode::Down),
            ColorPickerAction::Continue
        );
        assert_eq!((picker.row(), picker.col()), (1, 7));
        assert_eq!(
            picker.handle_key_code(KeyCode::Up),
            ColorPickerAction::Continue
        );
        assert_eq!((picker.row(), picker.col()), (0, 7));
        assert_eq!(
            picker.handle_key_code(KeyCode::Up),
            ColorPickerAction::Continue
        );
        assert_eq!((picker.row(), picker.col()), (4, 7));
        assert_eq!(
            picker.handle_key_code(KeyCode::End),
            ColorPickerAction::Continue
        );
        assert_eq!((picker.row(), picker.col()), (4, 7));
        assert_eq!(
            picker.handle_key_code(KeyCode::Home),
            ColorPickerAction::Continue
        );
        assert_eq!((picker.row(), picker.col()), (0, 0));
    }

    #[test]
    fn enter_and_space_apply_highlighted_color_and_close_on_unchanged() {
        let mut picker = make_picker(Rgb::new(255, 255, 255));
        assert_eq!(
            picker.handle_key_code(KeyCode::Enter),
            ColorPickerAction::Close
        );

        let mut picker = make_picker(Rgb::new(0, 0, 0));
        picker.handle_key_code(KeyCode::Right);
        assert_eq!(
            picker.handle_key_code(KeyCode::Char(' ')),
            ColorPickerAction::Apply(palette_color(0, 1))
        );

        let mut picker = make_picker(Rgb::new(0, 0, 0));
        picker.handle_key_code(KeyCode::Right);
        assert_eq!(
            picker.handle_key_code(KeyCode::Enter),
            ColorPickerAction::Apply(palette_color(0, 1))
        );

        let mut picker = make_picker(Rgb::new(255, 255, 255));
        assert_eq!(
            picker.handle_key_code(KeyCode::Esc),
            ColorPickerAction::Close
        );
    }

    #[test]
    fn grid_mode_ignores_other_typing_and_keys() {
        let mut picker = make_picker(Rgb::new(255, 255, 255));
        for code in [
            KeyCode::Char('1'),
            KeyCode::Char('a'),
            KeyCode::Char('#'),
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::F(5),
            KeyCode::PageDown,
        ] {
            assert_eq!(
                picker.handle_key_code(code),
                ColorPickerAction::Continue,
                "{code:?}"
            );
            assert_eq!((picker.row(), picker.col()), (0, 7), "{code:?}");
            assert!(!picker.is_hex_mode());
        }
    }

    #[test]
    fn tab_toggles_modes_and_prefills_current_preview_hex() {
        let mut picker = make_picker(Rgb::new(0, 0, 255));
        assert_eq!(
            picker.handle_key_code(KeyCode::Tab),
            ColorPickerAction::Continue
        );
        assert!(picker.is_hex_mode());
        assert_eq!(picker.hex_buffer(), "0000ff");
        assert_eq!(picker.hex_preview(), Some(Rgb::new(0, 0, 255)));

        assert_eq!(
            picker.handle_key_code(KeyCode::Tab),
            ColorPickerAction::Continue
        );
        assert!(!picker.is_hex_mode());
        assert_eq!(picker.hex_buffer(), "");
        assert_eq!(picker.hex_preview(), None);
    }

    #[test]
    fn hex_mode_replaces_prefill_and_ignores_hash_and_non_hex_input() {
        let mut picker = make_picker(Rgb::new(0, 0, 255));
        picker.handle_key_code(KeyCode::Tab);

        for character in ['#', 'g', 'Z', ' '] {
            picker.handle_key_code(KeyCode::Char(character));
            assert_eq!(picker.hex_buffer(), "0000ff", "{character:?}");
        }
        picker.handle_key_code(KeyCode::Char('1'));
        assert_eq!(picker.hex_buffer(), "1");
        for character in ['A', '2', 'b', '3', 'C'] {
            picker.handle_key_code(KeyCode::Char(character));
        }
        assert_eq!(picker.hex_buffer(), "1a2b3c");
        assert_eq!(picker.hex_preview(), Some(Rgb::new(0x1a, 0x2b, 0x3c)));
        assert_eq!(
            picker.handle_key_code(KeyCode::Enter),
            ColorPickerAction::Apply(Rgb::new(0x1a, 0x2b, 0x3c))
        );
    }

    #[test]
    fn hex_mode_backspace_edits_and_clears_live_preview() {
        let mut picker = make_picker(Rgb::new(255, 255, 255));
        picker.handle_key_code(KeyCode::Tab);
        assert_eq!(picker.hex_buffer(), "ffffff");
        picker.handle_key_code(KeyCode::Backspace);
        assert_eq!(picker.hex_buffer(), "fffff");
        assert_eq!(picker.hex_preview(), None);
        picker.handle_key_code(KeyCode::Backspace);
        assert_eq!(picker.hex_buffer(), "ffff");
        for character in ['0', '0'] {
            picker.handle_key_code(KeyCode::Char(character));
        }
        assert_eq!(picker.hex_buffer(), "ffff00");
        assert_eq!(picker.hex_preview(), Some(Rgb::new(255, 255, 0)));
    }

    #[test]
    fn incomplete_hex_enter_shows_error_and_stays_open_until_valid() {
        let mut picker = make_picker(Rgb::new(255, 255, 255));
        picker.handle_key_code(KeyCode::Tab);
        for character in ['f', 'f', 'f'] {
            picker.handle_key_code(KeyCode::Char(character));
        }
        assert_eq!(
            picker.handle_key_code(KeyCode::Enter),
            ColorPickerAction::Continue
        );
        assert_eq!(picker.error(), Some(LIGHT_COLOR_ERROR));
        assert!(picker.is_hex_mode());
        assert_eq!(picker.hex_buffer(), "fff");
        assert_eq!(picker.hex_preview(), None);

        for character in ['0', '0', '0'] {
            picker.handle_key_code(KeyCode::Char(character));
        }
        assert_eq!(picker.error(), None);
        assert_eq!(picker.hex_buffer(), "fff000");
        assert_eq!(
            picker.handle_key_code(KeyCode::Enter),
            ColorPickerAction::Apply(Rgb::new(0xff, 0xf0, 0x00))
        );
    }

    #[test]
    fn empty_hex_enter_is_rejected_and_esc_clears_error() {
        let mut picker = make_picker(Rgb::new(0, 0, 0));
        picker.handle_key_code(KeyCode::Tab);
        for _ in 0..6 {
            picker.handle_key_code(KeyCode::Backspace);
        }
        assert_eq!(picker.hex_buffer(), "");
        assert_eq!(
            picker.handle_key_code(KeyCode::Enter),
            ColorPickerAction::Continue
        );
        assert_eq!(picker.error(), Some(LIGHT_COLOR_ERROR));
        assert_eq!(
            picker.handle_key_code(KeyCode::Esc),
            ColorPickerAction::Close
        );
        assert_eq!(picker.error(), None);
    }

    #[test]
    fn contrast_color_picks_black_for_light_and_white_for_dark() {
        assert_eq!(contrast_color(Rgb::new(255, 255, 255)), Rgb::new(0, 0, 0));
        assert_eq!(contrast_color(Rgb::new(255, 255, 0)), Rgb::new(0, 0, 0));
        assert_eq!(contrast_color(Rgb::new(0, 0, 0)), Rgb::new(255, 255, 255));
        assert_eq!(contrast_color(Rgb::new(0, 0, 255)), Rgb::new(255, 255, 255));
    }

    #[test]
    fn hover_and_click_cells_update_and_ignore_out_of_bounds() {
        let mut picker = make_picker(Rgb::new(255, 255, 255));
        picker.hover_cell(2, 0);
        assert_eq!((picker.row(), picker.col()), (2, 0));
        assert_eq!(picker.highlighted_color(), Rgb::new(255, 0, 0));
        picker.hover_cell(99, 99);
        assert_eq!((picker.row(), picker.col()), (2, 0));

        assert_eq!(
            picker.click_cell(2, 0),
            ColorPickerAction::Apply(Rgb::new(255, 0, 0))
        );
        assert_eq!((picker.row(), picker.col()), (2, 0));

        let mut unchanged = make_picker(Rgb::new(255, 255, 255));
        assert_eq!(unchanged.click_cell(0, 7), ColorPickerAction::Close);
        assert_eq!(unchanged.click_cell(99, 0), ColorPickerAction::Continue);
    }

    #[test]
    fn hover_and_click_ignore_hex_mode_buffers() {
        let mut picker = make_picker(Rgb::new(255, 255, 255));
        picker.handle_key_code(KeyCode::Tab);
        for character in ['1', '2', '3'] {
            picker.handle_key_code(KeyCode::Char(character));
        }
        assert_eq!((picker.row(), picker.col()), (0, 7));
        picker.hover_cell(2, 0);
        assert_eq!(
            picker.click_cell(2, 0),
            ColorPickerAction::Continue,
            "hex mode must not apply a palette cell"
        );
        assert_eq!((picker.row(), picker.col()), (0, 7));
        assert!(picker.is_hex_mode());
        assert_eq!(picker.hex_buffer(), "123");
        assert_eq!(picker.hex_preview(), None);
        assert_eq!(picker.error(), None);
    }

    #[test]
    fn layout_cell_at_maps_grid_slots_and_ignores_gutter_padding_and_error() {
        let layout = ColorPickerLayout::new(Rect::new(0, 0, 40, 9));
        assert_eq!(layout.grid_x, 4);
        assert_eq!(layout.grid_y, 2);
        assert_eq!(layout.cell_at(0, 2), None);
        assert_eq!(layout.cell_at(4, 2), None, "gutter is not a swatch");
        assert_eq!(layout.cell_at(5, 2), Some((0, 0)));
        assert_eq!(
            layout.cell_at(8, 2),
            Some((0, 0)),
            "gap belongs to the previous slot"
        );
        assert_eq!(layout.cell_at(9, 2), Some((0, 1)));
        assert_eq!(layout.cell_at(35, 2), Some((0, 7)));
        assert_eq!(layout.cell_at(36, 2), None, "right padding is not a swatch");
        assert_eq!(layout.cell_at(5, 6), Some((4, 0)));
        assert_eq!(layout.cell_at(5, 7), None, "error row is not a swatch");
        assert_eq!(layout.cell_at(5, 8), None, "error row is not a swatch");
        assert_eq!(layout.cell_at(5, 1), None, "preview row is not a swatch");

        let tall = ColorPickerLayout::new(Rect::new(0, 0, 120, 21));
        let hit = tall.cell_at(tall.grid_x + 1 + 4 + 2, tall.grid_y + 3);
        assert_eq!(hit, Some((3, 1)));
    }

    #[test]
    fn layout_fits_40x12_and_grows_when_space_permits() {
        let compact = ColorPickerLayout::new(Rect::new(0, 0, 40, 9));
        assert_eq!(compact.modal, Rect::new(2, 0, 36, 9));
        assert_eq!(compact.inner, Rect::new(3, 1, 34, 7));
        assert_eq!(compact.preview_row, 0);
        assert_eq!(compact.grid_row, 1);
        assert_eq!(compact.error_row, 6);
        assert_eq!(compact.grid_pad, 1);

        let tall = ColorPickerLayout::new(Rect::new(0, 0, 120, 21));
        assert_eq!(tall.modal, Rect::new(30, 4, 60, 13));
        assert_eq!(tall.inner, Rect::new(31, 5, 58, 11));
        assert_eq!(tall.preview_row, 1);
        assert_eq!(tall.grid_row, 3);
        assert_eq!(tall.error_row, 10);
        assert_eq!(tall.grid_pad, 13);
    }
    #[test]
    fn cell_at_rejects_degenerate_and_outside_inner_coordinates() {
        let empty = ColorPickerLayout::new(Rect::new(0, 0, 0, 0));
        for row in 0..8 {
            for column in 0..40 {
                assert_eq!(empty.cell_at(column, row), None, "{column},{row}");
            }
        }
        let zero_width = ColorPickerLayout::new(Rect::new(0, 0, 0, 12));
        assert_eq!(zero_width.inner.width, 0);
        assert_eq!(zero_width.inner.height, 0);
        assert_eq!(zero_width.cell_at(1, 1), None);

        let layout = ColorPickerLayout::new(Rect::new(0, 0, 40, 12));
        assert_eq!(
            layout.cell_at(layout.grid_x + 1, layout.grid_y),
            Some((0, 0))
        );
        for (column, row) in [
            (layout.inner.left().saturating_sub(1), layout.grid_y),
            (layout.inner.right(), layout.grid_y),
            (layout.grid_x + 1, layout.inner.top().saturating_sub(1)),
            (layout.grid_x + 1, layout.inner.bottom()),
            (layout.modal.left(), layout.grid_y),
            (layout.grid_x, layout.grid_y),
        ] {
            assert_eq!(
                layout.cell_at(column, row),
                None,
                "outside inner or on gutter: {column},{row}"
            );
        }
    }
}
