use crate::device_editor::{
    CustomEqEditor, DeviceEditor, EqualizerHub, ParametricEditor, ParametricField, ProfileOverlay,
    ProfilePrompt,
};
use crate::equalizer::{ParametricBand, parametric_response};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::Theme;
use super::footer::FooterHint;
use super::modal::wrap_message;

fn format_eq_number(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        value.to_string()
    }
}

const CUSTOM_FOOTER_DETAILS: [&str; 7] = [
    "←/→ band",
    "↑/↓ gain",
    "PgUp/PgDn ±5",
    "Home/End",
    "Enter edit gain",
    "r/R reset",
    "F5/F6 profiles",
];

const EQ_FREQUENCY_MIN: f64 = 20.0;
const EQ_FREQUENCY_MAX: f64 = 20_000.0;
/// Minimum inner modal width (columns) for the Braille frequency response
/// curve. Narrower terminals fall back to the band bar chart or compact index
/// row, keeping 40-column layouts stable.
const RESPONSE_CHART_MIN_WIDTH: usize = 36;
/// Minimum plot height in rows; each Braille cell holds 4 vertical subcells.
const RESPONSE_CHART_MIN_ROWS: usize = 4;
/// Maximum plot height in rows for the response curve.
const RESPONSE_CHART_MAX_ROWS: usize = 8;

/// Braille dot bit masks indexed by horizontal subcell (left/right) and
/// vertical subcell (top to bottom) within one 2x4 cell.
const BRAILLE_DOTS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

const PARAMETRIC_FOOTER_DETAILS: [&str; 11] = [
    "←/→ band",
    "Tab/ShiftTab field",
    "↑/↓ adjust",
    "PgUp/PgDn coarse",
    "Home/End",
    "Enter edit/type",
    "Space type",
    "a add",
    "d del",
    "s sort",
    "F5/F6 profiles",
];

fn profile_prompt_lines(prompt: &ProfilePrompt, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    wrap_message(&prompt.text(), width)
        .into_iter()
        .map(|line| Line::from(Span::styled(line, theme.warning())))
        .collect()
}

/// Add the modified marker to an editor header, preferring `modified` when
/// it fits and falling back to a `*` suffix on narrow terminals.
fn equalizer_header(wide: String, narrow: Option<String>, dirty: bool, width: usize) -> String {
    let mut text = if wide.chars().count() > width {
        narrow.unwrap_or(wide)
    } else {
        wide
    };
    if dirty {
        let with_word = format!("{text} · modified");
        if with_word.chars().count() <= width {
            text = with_word;
        } else if format!("{text} *").chars().count() <= width {
            text = format!("{text} *");
        } else {
            let suffix = " *";
            let budget = width.saturating_sub(suffix.chars().count());
            text = format!("{}{suffix}", text.chars().take(budget).collect::<String>());
        }
    }
    text
}

/// Palette slot used for each parametric field, keeping field focus colors
/// aligned with the semantic band palette.
fn parametric_field_index(field: ParametricField) -> usize {
    match field {
        ParametricField::Freq => 0,
        ParametricField::Gain => 1,
        ParametricField::Q => 2,
        ParametricField::Kind => 3,
    }
}

struct EqChartMetrics {
    with_axis: bool,
    axis_label_width: usize,
    col_width: usize,
    bar_width: usize,
    left_pad: usize,
    show_labels: bool,
    show_gains: bool,
    show_units: bool,
}

impl EqChartMetrics {
    fn new(inner_width: usize, total: usize, min: f64, max: f64, baseline: f64) -> Self {
        let axis_label_width = [min, max, baseline]
            .iter()
            .map(|value| format_eq_number(*value).chars().count())
            .max()
            .unwrap_or(1)
            .max(3);
        let axis_width = axis_label_width + 2;
        let with_axis = inner_width >= 60;
        let usable_width = inner_width.saturating_sub(if with_axis { axis_width } else { 0 });
        let raw_col_width = usable_width.checked_div(total).unwrap_or(1);
        let col_width = raw_col_width.clamp(1, 12);
        let bar_width = match col_width {
            0..=3 => 1,
            4..=8 => 3,
            _ => 5,
        };
        let left_pad = usable_width.saturating_sub(col_width * total) / 2;
        let show_labels = col_width >= 2;
        let show_gains = col_width >= 5;
        let show_units = col_width >= 9;
        Self {
            with_axis,
            axis_label_width,
            col_width,
            bar_width,
            left_pad,
            show_labels,
            show_gains,
            show_units,
        }
    }

    fn label_rows(&self) -> usize {
        usize::from(self.show_labels) + usize::from(self.show_gains)
    }

    fn axis_gutter(&self, label: &str) -> String {
        format!("{label:>width$} │", width = self.axis_label_width)
    }
}

fn center_eq_text(text: &str, width: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= width {
        return chars[..width].iter().collect();
    }
    let left = (width - chars.len()) / 2;
    let right = width - chars.len() - left;
    format!("{}{}{}", " ".repeat(left), text, " ".repeat(right))
}

fn eq_value_row(value: f64, min: f64, max: f64, rows: usize) -> usize {
    if rows <= 1 || max <= min {
        return 0;
    }
    let ratio = ((max - value) / (max - min)).clamp(0.0, 1.0);
    (ratio * (rows - 1) as f64).round() as usize
}

/// Format a parametric band frequency so it fits `width` terminal columns.
///
/// Exact `Hz` is preferred; larger values fall back to an exact `kHz`
/// representation and `None` when even that does not fit.
pub(super) fn format_eq_frequency(freq: u16, width: usize) -> Option<String> {
    let exact = format!("{freq}Hz");
    if exact.chars().count() <= width {
        return Some(exact);
    }
    if freq < 1000 {
        return None;
    }

    let mut candidates = Vec::new();
    if freq.is_multiple_of(1000) {
        candidates.push(format!("{}kHz", freq / 1000));
    }
    let khz = f64::from(freq) / 1000.0;
    for precision in [1usize, 2] {
        let rounded = format!("{khz:.precision$}");
        let Ok(parsed) = rounded.parse::<f64>() else {
            continue;
        };
        if (parsed * 1000.0 - f64::from(freq)).abs() >= 0.5 {
            continue;
        }
        let trimmed = rounded
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string();
        candidates.push(format!("{trimmed}kHz"));
    }
    candidates
        .into_iter()
        .find(|candidate| candidate.chars().count() <= width)
}

#[derive(Debug, Clone, Copy)]
struct EqScale {
    min: f64,
    max: f64,
    baseline: f64,
}

/// Render the vertical side-by-side equalizer band chart and its label rows.
///
/// `freqs` is optional; the custom equalizer has no reported band frequencies,
/// while parametric bands label each column with its frequency when it fits.
fn eq_chart_lines(
    gains: &[f64],
    freqs: Option<&[u16]>,
    selected: usize,
    scale: EqScale,
    inner_width: usize,
    rows: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Vec<Line<'static>>) {
    let EqScale { min, max, baseline } = scale;
    let total = gains.len();
    let metrics = EqChartMetrics::new(inner_width, total, min, max, baseline);
    let mut chart_lines = Vec::with_capacity(rows);
    if total == 0 || rows == 0 {
        return (chart_lines, Vec::new());
    }

    let baseline_row = eq_value_row(baseline, min, max, rows);
    let axis_style = theme.axis();
    for row in 0..rows {
        let mut spans: Vec<Span<'static>> = Vec::new();
        if metrics.with_axis {
            let label = if row == 0 {
                format_eq_number(max)
            } else if row == rows - 1 {
                format_eq_number(min)
            } else if row == baseline_row {
                format_eq_number(baseline)
            } else {
                String::new()
            };
            spans.push(Span::styled(metrics.axis_gutter(&label), axis_style));
        }
        if metrics.left_pad > 0 {
            spans.push(Span::raw(" ".repeat(metrics.left_pad)));
        }
        for (index, gain) in gains.iter().enumerate() {
            let gain_row = eq_value_row(*gain, min, max, rows);
            let low = gain_row.min(baseline_row);
            let high = gain_row.max(baseline_row);
            let filled = gain_row != baseline_row && row >= low && row <= high;
            let mut cell = vec![' '; metrics.col_width];
            let bar_start = (metrics.col_width - metrics.bar_width) / 2;
            if filled {
                for cell_item in &mut cell[bar_start..bar_start + metrics.bar_width] {
                    *cell_item = '█';
                }
            } else if row == baseline_row {
                let center = bar_start + metrics.bar_width / 2;
                cell[center] = '│';
            }
            let style = if index == selected {
                // Chart cells contain spaces and block glyphs, so reversing
                // them would invert full and empty cells. Use bold on the
                // band color instead; text-only labels keep `selected()`.
                theme.band(index).add_modifier(Modifier::BOLD)
            } else {
                theme.band(index)
            };
            spans.push(Span::styled(cell.into_iter().collect::<String>(), style));
        }
        chart_lines.push(Line::from(spans));
    }

    let frequency_labels: Option<Vec<String>> = freqs
        .filter(|freqs| freqs.len() == total)
        .and_then(|freqs| {
            freqs
                .iter()
                .map(|freq| format_eq_frequency(*freq, metrics.col_width))
                .collect()
        });
    let band_labels: Vec<String> =
        frequency_labels.unwrap_or_else(|| (1..=total).map(|index| index.to_string()).collect());

    let mut label_lines = Vec::new();
    if metrics.show_labels {
        let mut spans = Vec::new();
        if metrics.with_axis {
            spans.push(Span::styled(metrics.axis_gutter(""), axis_style));
        }
        if metrics.left_pad > 0 {
            spans.push(Span::raw(" ".repeat(metrics.left_pad)));
        }
        for (index, label) in band_labels.iter().enumerate() {
            let style = if index == selected {
                theme.selected()
            } else {
                theme.band(index)
            };
            spans.push(Span::styled(
                center_eq_text(label, metrics.col_width),
                style,
            ));
        }
        label_lines.push(Line::from(spans));
    }
    if metrics.show_gains {
        let mut spans = Vec::new();
        if metrics.with_axis {
            spans.push(Span::styled(metrics.axis_gutter(""), axis_style));
        }
        if metrics.left_pad > 0 {
            spans.push(Span::raw(" ".repeat(metrics.left_pad)));
        }
        for (index, gain) in gains.iter().enumerate() {
            let style = if index == selected {
                theme.selected()
            } else {
                theme.band(index)
            };
            let text = if metrics.show_units {
                format!("{:+.1} dB", gain)
            } else {
                format!("{:+.1}", gain)
            };
            spans.push(Span::styled(
                center_eq_text(&text, metrics.col_width),
                style,
            ));
        }
        label_lines.push(Line::from(spans));
    }
    (chart_lines, label_lines)
}

fn response_axis_label_width(min: f64, max: f64, baseline: f64) -> usize {
    [min, max, baseline]
        .iter()
        .map(|value| format_eq_number(*value).chars().count())
        .max()
        .unwrap_or(1)
        .max(3)
}

/// Map a frequency to a plot column on the logarithmic 20 Hz–20 kHz axis.
fn frequency_to_column(freq: f64, plot_width: usize) -> usize {
    if plot_width <= 1 {
        return 0;
    }
    let freq = if freq.is_finite() {
        freq.clamp(EQ_FREQUENCY_MIN, EQ_FREQUENCY_MAX)
    } else {
        EQ_FREQUENCY_MIN
    };
    let ratio = (freq / EQ_FREQUENCY_MIN).log10() / (EQ_FREQUENCY_MAX / EQ_FREQUENCY_MIN).log10();
    let ratio = ratio.clamp(0.0, 1.0);
    ((ratio * (plot_width - 1) as f64).round() as usize).min(plot_width - 1)
}

/// Build the frequency axis label row, keeping 20 Hz and 20 kHz anchored to
/// the edges and dropping interior marks whose labels would collide.
fn frequency_axis_labels(plot_width: usize) -> String {
    let markers: [(&str, f64, u8); 5] = [
        ("20 Hz", EQ_FREQUENCY_MIN, 0),
        ("20 kHz", EQ_FREQUENCY_MAX, 0),
        ("1 kHz", 1000.0, 1),
        ("10 kHz", 10_000.0, 2),
        ("100 Hz", 100.0, 3),
    ];
    let mut cells = vec![' '; plot_width];
    let mut placed: Vec<(usize, usize)> = Vec::new();
    let mut order: Vec<usize> = (0..markers.len()).collect();
    order.sort_by_key(|index| markers[*index].2);
    for index in order {
        let (label, freq, _) = markers[index];
        let len = label.chars().count();
        if len > plot_width {
            continue;
        }
        let is_edge = freq <= EQ_FREQUENCY_MIN || freq >= EQ_FREQUENCY_MAX;
        let preferred = if freq <= EQ_FREQUENCY_MIN {
            0
        } else if freq >= EQ_FREQUENCY_MAX {
            plot_width - len
        } else {
            let column = frequency_to_column(freq, plot_width);
            column
                .saturating_sub(len / 2)
                .min(plot_width.saturating_sub(len))
        };
        // Endpoint labels stay anchored; interior labels may shift at most half
        // their width left so the true log-frequency column remains inside or
        // adjacent to the label. Labels that still collide are dropped. Every
        // placed label keeps at least one blank column from its neighbor.
        let max_shift = if is_edge { 0 } else { len / 2 };
        let start = (0..=max_shift)
            .map(|shift| preferred.saturating_sub(shift))
            .find(|candidate| {
                let end = candidate + len;
                placed.iter().all(|(placed_start, placed_end)| {
                    end < *placed_start || *placed_end < *candidate
                })
            });
        let Some(start) = start else {
            continue;
        };
        let end = start + len;
        for (offset, character) in label.chars().enumerate() {
            cells[start + offset] = character;
        }
        placed.push((start, end));
    }
    cells.into_iter().collect()
}

/// Render the parametric frequency response as Braille cells.
///
/// Returns the plot rows, the frequency axis label row and the selected-band
/// marker row. The curve is styled with `theme.accent()`, axis labels with
/// `theme.axis()`, and the selected band marker and label with its band role.
fn response_chart_lines(
    bands: &[ParametricBand],
    selected: usize,
    scale: EqScale,
    inner_width: usize,
    rows: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Line<'static>, Line<'static>) {
    let EqScale { min, max, baseline } = scale;
    let axis_label_width = response_axis_label_width(min, max, baseline);
    let gutter_width = axis_label_width + 2;
    let plot_width = inner_width.saturating_sub(gutter_width);
    let rows = rows.max(1);
    let axis_style = theme.axis();
    let curve_style = theme.accent();

    let mut chart_lines = Vec::with_capacity(rows);
    if bands.is_empty() || plot_width == 0 || max <= min {
        return (
            chart_lines,
            Line::from(Span::styled(frequency_axis_labels(plot_width), axis_style)),
            Line::from(Span::styled(String::new(), axis_style)),
        );
    }

    let subcolumns = plot_width * 2;
    let samples: Vec<f64> = (0..subcolumns)
        .map(|subcolumn| {
            let t = if subcolumns <= 1 {
                0.0
            } else {
                subcolumn as f64 / (subcolumns - 1) as f64
            };
            EQ_FREQUENCY_MIN * (EQ_FREQUENCY_MAX / EQ_FREQUENCY_MIN).powf(t)
        })
        .collect();
    let response = parametric_response(bands, &samples);
    let subrows = rows * 4;
    let mut bits = vec![vec![0u8; plot_width]; rows];
    let to_subrow = |db: f64| -> Option<usize> {
        if !db.is_finite() || max <= min {
            return None;
        }
        let ratio = ((max - db) / (max - min)).clamp(0.0, 1.0);
        Some((ratio * (subrows - 1) as f64).round() as usize)
    };
    let mut previous: Option<usize> = None;
    for (subcolumn_index, value) in response.iter().enumerate() {
        let Some(subrow) = to_subrow(*value) else {
            previous = None;
            continue;
        };
        let column = subcolumn_index / 2;
        let subcolumn = subcolumn_index % 2;
        let from = previous.unwrap_or(subrow);
        let (low, high) = if from <= subrow {
            (from, subrow)
        } else {
            (subrow, from)
        };
        for y in low..=high {
            let row = y / 4;
            let dot_row = y % 4;
            if row < rows && column < plot_width {
                bits[row][column] |= BRAILLE_DOTS[subcolumn][dot_row];
            }
        }
        previous = Some(subrow);
    }

    let baseline_row = to_subrow(baseline)
        .map(|subrow| (subrow / 4).min(rows - 1))
        .unwrap_or_else(|| eq_value_row(baseline, min, max, rows));
    for (row, row_bits) in bits.iter().enumerate() {
        let label = if row == 0 {
            format_eq_number(max)
        } else if row == rows - 1 {
            format_eq_number(min)
        } else if row == baseline_row {
            format_eq_number(baseline)
        } else {
            String::new()
        };
        let gutter = format!("{label:>width$} │", width = axis_label_width);
        let plot: String = row_bits
            .iter()
            .map(|bits| {
                if *bits == 0 {
                    ' '
                } else {
                    char::from_u32(0x2800 + u32::from(*bits)).unwrap_or(' ')
                }
            })
            .collect();
        chart_lines.push(Line::from(vec![
            Span::styled(gutter, axis_style),
            Span::styled(plot, curve_style),
        ]));
    }

    let axis_gutter = format!("{:>width$} │", "", width = axis_label_width);
    let axis_line = Line::from(vec![
        Span::styled(axis_gutter.clone(), axis_style),
        Span::styled(frequency_axis_labels(plot_width), axis_style),
    ]);

    let selected = selected.min(bands.len().saturating_sub(1));
    let band = &bands[selected];
    let marker_column = frequency_to_column(f64::from(band.freq), plot_width);
    let marker_style = theme.band(selected).add_modifier(Modifier::BOLD);
    let band_style = theme.band(selected);
    let label = format!("{}/{} {}Hz", selected + 1, bands.len(), band.freq);
    let label_len = label.chars().count();
    let mut spans = vec![Span::styled(axis_gutter, axis_style)];
    if marker_column > label_len {
        spans.push(Span::raw(" ".repeat(marker_column - label_len - 1)));
        spans.push(Span::styled(label, band_style));
        spans.push(Span::raw(" "));
        spans.push(Span::styled("◆".to_string(), marker_style));
        spans.push(Span::raw(
            " ".repeat(plot_width.saturating_sub(marker_column + 1)),
        ));
    } else if marker_column + 2 + label_len <= plot_width {
        spans.push(Span::raw(" ".repeat(marker_column)));
        spans.push(Span::styled("◆".to_string(), marker_style));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(label, band_style));
        spans.push(Span::raw(
            " ".repeat(plot_width.saturating_sub(marker_column + 2 + label_len)),
        ));
    } else {
        spans.push(Span::raw(" ".repeat(marker_column)));
        spans.push(Span::styled("◆".to_string(), marker_style));
        spans.push(Span::raw(
            " ".repeat(plot_width.saturating_sub(marker_column + 1)),
        ));
    }
    let marker_line = Line::from(spans);
    (chart_lines, axis_line, marker_line)
}

fn compact_param_band_row(
    total: usize,
    selected: usize,
    inner_width: usize,
    theme: &Theme,
) -> Line<'static> {
    let col_width = (inner_width.checked_div(total).unwrap_or(1)).clamp(1, 4);
    let mut spans = Vec::new();
    for index in 0..total {
        let style = if index == selected {
            theme.selected()
        } else {
            theme.band(index)
        };
        let label = center_eq_text(&(index + 1).to_string(), col_width);
        spans.push(Span::styled(label, style));
    }
    Line::from(spans)
}

/// Note shown in the equalizer hub because the device cannot report its mode.
pub(super) const EQUALIZER_HUB_NOTE: &str = "HeadsetControl has no active-mode readback";

/// Whether the hub note is shown; a message/error replaces the note.
pub(super) fn equalizer_hub_shows_note(has_message: bool) -> bool {
    !has_message
}

/// Dynamic footer hints for the equalizer hub.
pub(super) fn hub_footer_hints() -> Vec<FooterHint> {
    vec![
        FooterHint::optional("↑/↓ select"),
        FooterHint::essential("Enter/Space choose"),
        FooterHint::essential("Esc back"),
    ]
}

fn editor_profile_footer_hints(
    prompt: Option<&ProfilePrompt>,
    overlay: Option<&ProfileOverlay>,
) -> Option<Vec<FooterHint>> {
    if let Some(prompt) = prompt {
        return Some(
            prompt
                .footer_hint()
                .split(" • ")
                .map(FooterHint::essential)
                .collect(),
        );
    }
    if let Some(overlay) = overlay {
        if overlay.delete_confirm().is_some() {
            return Some(vec![
                FooterHint::essential("Enter/y delete"),
                FooterHint::essential("Esc/n cancel"),
            ]);
        }
        return Some(vec![
            FooterHint::optional("↑/↓ select"),
            FooterHint::essential("Enter load"),
            FooterHint::essential("d delete"),
            FooterHint::essential("Esc close"),
        ]);
    }
    None
}

fn editor_footer_hints(
    editing: bool,
    details: &[&str],
    prompt: Option<&ProfilePrompt>,
    overlay: Option<&ProfileOverlay>,
) -> Vec<FooterHint> {
    if let Some(hints) = editor_profile_footer_hints(prompt, overlay) {
        return hints;
    }
    if editing {
        return vec![
            FooterHint::essential("Enter confirm"),
            FooterHint::essential("Esc cancel input"),
            FooterHint::optional("Numeric edit"),
            FooterHint::optional("digits . -"),
        ];
    }
    let mut hints = vec![
        FooterHint::essential("u undo"),
        FooterHint::essential("F2 apply"),
        FooterHint::essential("Esc back"),
    ];
    hints.extend(details.iter().map(|detail| FooterHint::optional(*detail)));
    hints
}

/// Dynamic footer hints for the custom equalizer editor.
pub(super) fn custom_footer_hints(custom: &CustomEqEditor) -> Vec<FooterHint> {
    editor_footer_hints(
        custom.is_editing(),
        &CUSTOM_FOOTER_DETAILS,
        custom.profile_prompt(),
        custom.profile_overlay(),
    )
}

/// Dynamic footer hints for the parametric equalizer editor.
pub(super) fn parametric_footer_hints(param: &ParametricEditor) -> Vec<FooterHint> {
    editor_footer_hints(
        param.is_editing(),
        &PARAMETRIC_FOOTER_DETAILS,
        param.profile_prompt(),
        param.profile_overlay(),
    )
}

pub(super) fn equalizer_hub_lines(
    inner: Rect,
    editor: &DeviceEditor,
    hub: &EqualizerHub,
    message_lines: &[Line<'static>],
    theme: &Theme,
) -> Vec<Line<'static>> {
    let inner_width = usize::from(inner.width);
    let max_rows = usize::from(inner.height);
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled("Equalizer", theme.heading())));
    let active = editor.active_equalizer_mode();
    if hub.modes().is_empty() {
        lines.push(Line::from(Span::styled(
            "No equalizer modes available",
            theme.muted(),
        )));
    } else {
        for (index, mode) in hub.modes().iter().enumerate() {
            let marker = if *mode == active { "*" } else { " " };
            let text = format!(
                "{marker} {}: {}",
                mode.label(),
                editor.equalizer_mode_detail(*mode)
            );
            let truncated: String = text.chars().take(inner_width).collect();
            let padded = format!("{truncated:<width$}", width = inner_width);
            let style = if index == hub.selected() {
                theme.selected()
            } else {
                Style::default()
            };
            lines.push(Line::from(Span::styled(padded, style)));
        }
    }

    let profile_count = editor.profile_count();
    if profile_count > 0 {
        lines.push(Line::from(Span::styled(
            format!("Saved profiles: {profile_count}"),
            theme.muted(),
        )));
    }

    let available_rows = max_rows.saturating_sub(lines.len());

    // Messages take priority over the note.
    let rendered_messages: Vec<Line<'static>> =
        message_lines.iter().take(available_rows).cloned().collect();
    let remaining_rows = available_rows.saturating_sub(rendered_messages.len());
    let note_lines = wrap_message(EQUALIZER_HUB_NOTE, inner_width);
    let muted = theme.muted();
    let rendered_note: Vec<Line<'static>> = if equalizer_hub_shows_note(!message_lines.is_empty())
        && note_lines.len() <= remaining_rows
    {
        note_lines
            .into_iter()
            .map(|line| Line::from(Span::styled(line, muted)))
            .collect()
    } else {
        Vec::new()
    };

    lines.extend(rendered_messages);
    lines.extend(rendered_note);
    lines
}

pub(super) fn custom_equalizer_lines(
    inner: Rect,
    _editor: &DeviceEditor,
    custom: &CustomEqEditor,
    message_lines: &[Line<'static>],
    theme: &Theme,
) -> Vec<Line<'static>> {
    let info = custom.info;
    let total = custom.bands.len();
    let selected = custom.selected().min(total.saturating_sub(1));
    let inner_width = usize::from(inner.width);
    let mut lines = Vec::new();
    let header = equalizer_header(
        format!(
            "{} bands · step {} dB · range {}..{}",
            info.bands,
            format_eq_number(info.step),
            format_eq_number(info.min),
            format_eq_number(info.max)
        ),
        Some(format!(
            "{} bands · {}..{} dB · step {}",
            info.bands,
            format_eq_number(info.min),
            format_eq_number(info.max),
            format_eq_number(info.step)
        )),
        custom.is_dirty(),
        inner_width,
    );
    lines.push(Line::from(Span::styled(header, theme.muted())));

    if total == 0 {
        lines.push(Line::from(Span::styled(
            "No equalizer bands",
            theme.muted(),
        )));
    } else {
        let gain = custom.bands.get(selected).copied().unwrap_or(info.baseline);
        let gain_text = if custom.is_editing() {
            format!("[{}_]", custom.edit_buffer().unwrap_or(""))
        } else {
            format!("{gain:+.1} dB")
        };
        lines.push(Line::from(vec![
            Span::styled("Band ", theme.muted()),
            Span::styled(format!("{}/{}", selected + 1, total), theme.selected()),
            Span::styled("  ", theme.muted()),
            Span::styled(gain_text, theme.selected()),
        ]));
    }

    let prompt = custom.profile_prompt();
    let prompt_lines = prompt
        .map(|prompt| profile_prompt_lines(prompt, inner_width, theme))
        .unwrap_or_default();
    let prompt_rows = prompt_lines.len();
    let extra_rows = message_lines.len() + prompt_rows;
    let metrics = EqChartMetrics::new(inner_width, total, info.min, info.max, info.baseline);
    let label_rows = if total == 0 { 0 } else { metrics.label_rows() };
    let fixed_lines = 2 + extra_rows;
    let available_rows = usize::from(inner.height).saturating_sub(fixed_lines);
    let chart_rows = available_rows.saturating_sub(label_rows);
    lines.extend(prompt_lines);
    if total > 0 {
        if chart_rows >= 3 {
            let (chart_lines, label_lines) = eq_chart_lines(
                &custom.bands,
                None,
                selected,
                EqScale {
                    min: info.min,
                    max: info.max,
                    baseline: info.baseline,
                },
                inner_width,
                chart_rows,
                theme,
            );
            lines.extend(chart_lines);
            lines.extend(label_lines);
        } else if available_rows >= 1 {
            let col_width = (inner_width.checked_div(total).unwrap_or(1)).clamp(1, 4);
            let mut spans = Vec::new();
            for index in 0..total {
                let style = if index == selected {
                    theme.selected()
                } else {
                    theme.band(index)
                };
                let label = center_eq_text(&(index + 1).to_string(), col_width);
                spans.push(Span::styled(label, style));
            }
            lines.push(Line::from(spans));
        }
    }

    lines.extend(message_lines.iter().cloned());
    lines
}

pub(super) fn parametric_equalizer_lines(
    inner: Rect,
    _editor: &DeviceEditor,
    param: &ParametricEditor,
    message_lines: &[Line<'static>],
    theme: &Theme,
) -> Vec<Line<'static>> {
    let (min, max) = param
        .info
        .map_or((-12.0, 12.0), |info| (info.min, info.max));
    let baseline = param.info.map_or(0.0, |info| info.baseline);
    let inner_width = usize::from(inner.width);
    let total = param.bands.len();
    let selected = param.selected_band().min(total.saturating_sub(1));
    let prompt = param.profile_prompt();
    let prompt_lines = prompt
        .map(|prompt| profile_prompt_lines(prompt, inner_width, theme))
        .unwrap_or_default();
    let prompt_rows = prompt_lines.len();
    let extra_rows = message_lines.len() + prompt_rows;
    let mut lines = Vec::new();
    let header = equalizer_header(
        format!(
            "{} bands · gain {}..{} dB",
            total,
            format_eq_number(min),
            format_eq_number(max)
        ),
        None,
        param.is_dirty(),
        inner_width,
    );
    lines.push(Line::from(Span::styled(header, theme.muted())));
    lines.extend(prompt_lines);

    if total == 0 {
        lines.push(Line::from(Span::styled(
            "No parametric bands",
            theme.muted(),
        )));
    } else {
        // Header, field grid and messages are always visible; the chart,
        // labels and selected-band heading use the remaining rows.
        let fixed_lines = 1 + 2 + extra_rows;
        let remaining = usize::from(inner.height).saturating_sub(fixed_lines);
        let scale = EqScale { min, max, baseline };
        let show_response =
            inner_width >= RESPONSE_CHART_MIN_WIDTH && remaining >= RESPONSE_CHART_MIN_ROWS + 3;
        if show_response {
            let chart_rows = (remaining - 3).min(RESPONSE_CHART_MAX_ROWS);
            let (chart_lines, axis_line, marker_line) = response_chart_lines(
                &param.bands,
                selected,
                scale,
                inner_width,
                chart_rows,
                theme,
            );
            lines.extend(chart_lines);
            lines.push(axis_line);
            lines.push(marker_line);
        } else {
            let metrics = EqChartMetrics::new(inner_width, total, min, max, baseline);
            let chart_overhead = 1 + metrics.label_rows();
            let chart_rows = if remaining > chart_overhead {
                (remaining - chart_overhead).min(8)
            } else {
                0
            };
            if chart_rows >= 3 {
                let gains: Vec<f64> = param.bands.iter().map(|band| band.gain).collect();
                let freqs: Vec<u16> = param.bands.iter().map(|band| band.freq).collect();
                let (chart_lines, label_lines) = eq_chart_lines(
                    &gains,
                    Some(&freqs),
                    selected,
                    scale,
                    inner_width,
                    chart_rows,
                    theme,
                );
                lines.extend(chart_lines);
                lines.extend(label_lines);
            } else if remaining >= 2 {
                lines.push(compact_param_band_row(total, selected, inner_width, theme));
            }
        }

        if let Some(band) = param.bands.get(selected) {
            if remaining >= 1 {
                lines.push(Line::from(vec![
                    Span::styled("Band ", theme.muted()),
                    Span::styled(format!("{}/{}", selected + 1, total), theme.selected()),
                    Span::styled(" · ", theme.muted()),
                    Span::styled(band.kind.as_arg().to_string(), theme.band(selected)),
                ]));
            }

            let half = inner_width / 2;
            let widths = [half, inner_width.saturating_sub(half)];
            let rows = [
                [ParametricField::Freq, ParametricField::Gain],
                [ParametricField::Q, ParametricField::Kind],
            ];
            for fields in rows {
                let mut spans = Vec::new();
                for (column, field) in fields.iter().enumerate() {
                    spans.push(parametric_field_cell(
                        param,
                        band,
                        *field,
                        widths[column],
                        theme,
                    ));
                }
                lines.push(Line::from(spans));
            }
        }
    }

    lines.extend(message_lines.iter().cloned());
    lines
}

fn parametric_field_cell(
    param: &ParametricEditor,
    band: &ParametricBand,
    field: ParametricField,
    width: usize,
    theme: &Theme,
) -> Span<'static> {
    let selected = field == param.selected_field();
    let label = match field {
        ParametricField::Freq => "Freq",
        ParametricField::Gain => "Gain",
        ParametricField::Q => "Q",
        ParametricField::Kind => "Type",
    };
    let value = if selected && param.is_editing() && field != ParametricField::Kind {
        format!("[{}_]", param.edit_buffer().unwrap_or(""))
    } else {
        match field {
            ParametricField::Freq => format!("{} Hz", band.freq),
            ParametricField::Gain => format!("{:+.1} dB", band.gain),
            ParametricField::Q => format!("{:.2}", band.q),
            ParametricField::Kind => band.kind.as_arg().to_string(),
        }
    };
    let text = format!("{label}: {value}");
    let truncated: String = text.chars().take(width).collect();
    let padded = format!("{truncated:<width$}");
    let style = if selected {
        theme.selected()
    } else {
        theme.band(parametric_field_index(field))
    };
    Span::styled(padded, style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_editor::DeviceView;
    use crate::ui::tests::{
        HEIGHT, LONG_ERROR, WIDTH, assert_cell_style, assert_wrapped_text, buffer_to_string,
        cell_has_style, eq_band, eq_info, find_text, key, render_with_device,
        render_with_device_buffer, state, theme,
    };
    use crossterm::event::KeyCode;
    use ratatui::style::Modifier;

    fn is_braille(character: char) -> bool {
        ('\u{2800}'..='\u{28FF}').contains(&character)
    }

    fn has_braille(text: &str) -> bool {
        text.chars().any(is_braille)
    }

    fn line_text(line: &Line<'_>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    fn parametric_editor_with_bands(bands: Vec<crate::equalizer::ParametricBand>) -> DeviceEditor {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_info = Some(eq_info(bands.len() as u8));
        editor.parametric_equalizer = Some(bands);
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Enter));
        editor
    }

    fn custom_editor_with_curve(
        bands: Vec<f64>,
        info: Option<crate::equalizer::EqualizerInfo>,
    ) -> DeviceEditor {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["equalizer".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_info = info;
        editor.equalizer_curve = Some(bands);
        editor.equalizer_mode = Some(crate::equalizer::EqualizerMode::Custom);
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Enter));
        editor
    }

    fn hub_editor(mode: Option<crate::equalizer::EqualizerMode>) -> DeviceEditor {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec![
                "equalizer preset".to_string(),
                "equalizer".to_string(),
                "parametric equalizer".to_string(),
            ],
            None,
            None,
            false,
        );
        editor.equalizer_presets = vec!["flat".to_string(), "bass".to_string()];
        editor.equalizer_presets_count = Some(2);
        editor.equalizer_info = Some(eq_info(3));
        editor.equalizer_curve = Some(vec![0.0; 3]);
        editor.parametric_equalizer = Some(vec![
            eq_band(1000, 0.0, 1.0, crate::equalizer::ParametricKind::Peaking),
            eq_band(2000, 1.0, 1.0, crate::equalizer::ParametricKind::Peaking),
            eq_band(4000, 2.0, 1.0, crate::equalizer::ParametricKind::Peaking),
        ]);
        editor.equalizer_mode = mode;
        editor.handle_key(key(KeyCode::Enter));
        editor
    }

    #[test]
    fn equalizer_hub_renders_modes_active_marker_and_readback_note() {
        let mut editor = hub_editor(Some(crate::equalizer::EqualizerMode::Custom));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        for expected in [
            "Equalizer",
            "* Custom: 3 bands",
            "  Preset: flat (1/2)",
            "  Parametric: 3 bands",
            "HeadsetControl has no active-mode readback",
            "↑/↓ select • Enter/Space choose • Esc back",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        editor.equalizer_mode = Some(crate::equalizer::EqualizerMode::Parametric);
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("* Parametric: 3 bands"), "{rendered}");
        assert!(!rendered.contains("* Custom:"), "{rendered}");

        // The active marker is independent of the hub selection.
        editor.equalizer_mode = Some(crate::equalizer::EqualizerMode::Preset);
        let buffer = render_with_device_buffer(&state(), &editor, WIDTH, HEIGHT);
        let rendered = buffer_to_string(&buffer);
        assert!(rendered.contains("* Preset: flat (1/2)"), "{rendered}");
        assert_cell_style(&buffer, "Custom: 3 bands", theme().selected());
        assert_cell_style(
            &buffer,
            "* Preset: flat (1/2)",
            ratatui::style::Style::default(),
        );
    }

    #[test]
    fn equalizer_hub_marks_supported_active_mode_for_single_mode_devices() {
        for (capability, cached, expected_label, expected_marker) in [
            ("equalizer", None, "custom (3 bands)", "* Custom: 3 bands"),
            (
                "equalizer",
                Some(crate::equalizer::EqualizerMode::Preset),
                "custom (3 bands)",
                "* Custom: 3 bands",
            ),
            (
                "parametric equalizer",
                None,
                "parametric (3 bands)",
                "* Parametric: 3 bands",
            ),
            (
                "parametric equalizer",
                Some(crate::equalizer::EqualizerMode::Custom),
                "parametric (3 bands)",
                "* Parametric: 3 bands",
            ),
            (
                "equalizer preset",
                Some(crate::equalizer::EqualizerMode::Custom),
                "preset · Preset 1 (1/1)",
                "* Preset: Preset 1 (1/1)",
            ),
        ] {
            let mut editor = DeviceEditor::new(
                "Test Device",
                vec![capability.to_string()],
                None,
                None,
                false,
            );
            editor.equalizer_info = Some(eq_info(3));
            if capability == "parametric equalizer" {
                editor.parametric_equalizer = Some(vec![
                    eq_band(100, 0.0, 1.0, crate::equalizer::ParametricKind::Peaking),
                    eq_band(1000, 0.0, 1.0, crate::equalizer::ParametricKind::Peaking),
                    eq_band(8000, 0.0, 1.0, crate::equalizer::ParametricKind::Peaking),
                ]);
            }
            editor.equalizer_mode = cached;
            assert_eq!(
                editor.equalizer_label(),
                expected_label,
                "{capability} {cached:?}"
            );
            editor.handle_key(key(KeyCode::Enter));
            let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
            assert!(
                rendered.contains(expected_marker),
                "{capability} {cached:?} missing {expected_marker:?} in:\n{rendered}"
            );
            assert_eq!(
                rendered.matches('*').count(),
                1,
                "{capability} {cached:?} should mark exactly one active mode:\n{rendered}"
            );
        }
    }

    #[test]
    fn equalizer_hub_fits_40x12_and_wraps_long_errors() {
        let mut editor = hub_editor(Some(crate::equalizer::EqualizerMode::Custom));
        let rendered = render_with_device(&state(), &editor, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        let compact = crate::ui::tests::compact_text(&rendered);
        for expected in ["↑/↓ select", "Enter/Space choose", "Esc back"] {
            assert!(
                compact.contains(&crate::ui::tests::compact_text(expected)),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(
            compact.contains(&crate::ui::tests::compact_text(
                "HeadsetControl has no active-mode readback"
            )),
            "{rendered}"
        );
        assert!(rendered.contains("* Custom: 3 bands"), "{rendered}");

        editor.message = Some("write failed".to_string());
        let rendered = render_with_device(&state(), &editor, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        assert!(rendered.contains("write failed"), "{rendered}");
        let compact = crate::ui::tests::compact_text(&rendered);
        for expected in ["↑/↓ select", "Enter/Space choose", "Esc back"] {
            assert!(
                compact.contains(&crate::ui::tests::compact_text(expected)),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(
            !compact.contains(&crate::ui::tests::compact_text(
                "HeadsetControl has no active-mode readback"
            )),
            "{rendered}"
        );

        editor.message = Some(LONG_ERROR.to_string());
        let rendered = render_with_device(&state(), &editor, 40, 24);
        assert_wrapped_text(&rendered, LONG_ERROR);
        assert!(
            rendered.contains("Esc back") || rendered.contains("Esc"),
            "{rendered}"
        );
    }

    #[test]
    fn equalizer_hub_shows_saved_profile_count_for_the_active_device() {
        let mut editor = hub_editor(Some(crate::equalizer::EqualizerMode::Custom));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(!rendered.contains("Saved profiles"), "{rendered}");

        let mut profiles = crate::eq_profiles::EqProfiles::default();
        profiles.insert(
            "unknown",
            "Bass".to_string(),
            crate::eq_profiles::EqProfile::Custom(vec![0.0; 3]),
        );
        profiles.insert(
            "unknown",
            "Vocal".to_string(),
            crate::eq_profiles::EqProfile::Custom(vec![0.0; 3]),
        );
        profiles.insert(
            "f00b:a00c",
            "Other".to_string(),
            crate::eq_profiles::EqProfile::Custom(vec![0.0; 3]),
        );
        editor.set_profiles("unknown", profiles);
        assert_eq!(editor.profile_count(), 2);

        let buffer = render_with_device_buffer(&state(), &editor, WIDTH, HEIGHT);
        let rendered = buffer_to_string(&buffer);
        assert!(rendered.contains("Saved profiles: 2"), "{rendered}");
        assert!(!rendered.contains("Other"), "{rendered}");
        assert_cell_style(&buffer, "Saved profiles: 2", theme().muted());

        for (width, height) in [(40u16, 12u16), (40, 16)] {
            let rendered = render_with_device(&state(), &editor, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height}:\n{rendered}"
            );
            assert!(rendered.contains("Saved profiles: 2"), "{rendered}");
            assert!(rendered.contains("* Custom: 3 bands"), "{rendered}");
            let compact = crate::ui::tests::compact_text(&rendered);
            for expected in ["↑/↓ select", "Enter/Space choose", "Esc back"] {
                assert!(
                    compact.contains(&crate::ui::tests::compact_text(expected)),
                    "{width}x{height} missing {expected:?}:\n{rendered}"
                );
            }
            if height == 16 {
                assert!(
                    crate::ui::tests::compact_text(&rendered).contains(
                        &crate::ui::tests::compact_text(
                            "HeadsetControl has no active-mode readback"
                        )
                    ),
                    "{rendered}"
                );
            }
        }
    }

    #[test]
    fn equalizer_hub_message_hides_note_without_extra_blank_rows() {
        fn modal_height(buffer: &ratatui::buffer::Buffer) -> u16 {
            let (x, top) = find_text(buffer, "┌ Device controls").expect("modal top border");
            let bottom = (top..buffer.area().height)
                .find(|&y| buffer[(x, y)].symbol() == "└")
                .expect("modal bottom border");
            bottom - top + 1
        }

        let mut editor = hub_editor(Some(crate::equalizer::EqualizerMode::Custom));
        let without_message = render_with_device_buffer(&state(), &editor, 40, 24);
        let without_text = buffer_to_string(&without_message);
        assert_eq!(modal_height(&without_message), 11, "{without_text}");
        assert!(
            crate::ui::tests::compact_text(&without_text)
                .contains(&crate::ui::tests::compact_text(EQUALIZER_HUB_NOTE)),
            "{without_text}"
        );

        editor.message = Some("write failed".to_string());
        let with_message = render_with_device_buffer(&state(), &editor, 40, 24);
        let with_text = buffer_to_string(&with_message);
        assert_eq!(
            modal_height(&with_message),
            10,
            "message hidden note rows must not inflate modal height:\n{with_text}"
        );
        assert!(with_text.contains("write failed"), "{with_text}");
        assert!(
            !crate::ui::tests::compact_text(&with_text)
                .contains(&crate::ui::tests::compact_text(EQUALIZER_HUB_NOTE)),
            "{with_text}"
        );
    }

    #[test]
    fn equalizer_editor_headers_mark_modified_drafts() {
        let info = crate::equalizer::EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        let mut custom = custom_editor_with_curve(vec![0.0, 0.0, 0.0], Some(info));
        let clean = render_with_device(&state(), &custom, WIDTH, HEIGHT);
        assert!(!clean.contains("modified"), "{clean}");
        assert!(!clean.contains(" *"), "{clean}");

        custom.handle_key(key(KeyCode::Up));
        let dirty = render_with_device(&state(), &custom, WIDTH, HEIGHT);
        assert!(dirty.contains(" · modified"), "{dirty}");
        let narrow = render_with_device(&state(), &custom, 40, 16);
        assert!(narrow.contains(" *"), "{narrow}");
        assert!(!narrow.contains("modified"), "{narrow}");
        assert!(
            narrow.lines().all(|line| line.chars().count() <= 40),
            "{narrow}"
        );
        custom.handle_key(key(KeyCode::Char('u')));
        let undone = render_with_device(&state(), &custom, WIDTH, HEIGHT);
        assert!(!undone.contains("modified"), "{undone}");
        assert!(!undone.contains(" *"), "{undone}");

        let mut param = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        param.equalizer_info = Some(info);
        param.handle_key(key(KeyCode::Enter));
        param.handle_key(key(KeyCode::Enter));
        let clean = render_with_device(&state(), &param, WIDTH, HEIGHT);
        assert!(!clean.contains("modified"), "{clean}");
        assert!(!clean.contains(" *"), "{clean}");

        param.handle_key(key(KeyCode::Tab));
        param.handle_key(key(KeyCode::Up));
        let dirty = render_with_device(&state(), &param, WIDTH, HEIGHT);
        assert!(
            dirty.contains("1 bands · gain -12..12 dB · modified"),
            "{dirty}"
        );
        let narrow = render_with_device(&state(), &param, 40, 16);
        assert!(narrow.contains(" *"), "{narrow}");
        assert!(!narrow.contains("modified"), "{narrow}");
        assert!(
            narrow.lines().all(|line| line.chars().count() <= 40),
            "{narrow}"
        );
        param.handle_key(key(KeyCode::Char('u')));
        let undone = render_with_device(&state(), &param, WIDTH, HEIGHT);
        assert!(!undone.contains("modified"), "{undone}");
        assert!(!undone.contains(" *"), "{undone}");
    }

    #[test]
    fn custom_equalizer_editor_renders_header_bars_and_values() {
        let info = crate::equalizer::EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        let mut editor = custom_editor_with_curve(vec![0.0, 2.0, -2.0], Some(info));
        editor.handle_key(key(KeyCode::Up));
        editor.handle_key(key(KeyCode::Left));
        editor.handle_key(key(KeyCode::Down));

        let buffer = render_with_device_buffer(&state(), &editor, WIDTH, HEIGHT);
        let rendered = buffer_to_string(&buffer);
        for expected in [
            "3 bands · step 0.5 dB · range -12..12",
            "Band 3/3",
            "+0.5 dB",
            "+2.0 dB",
            "-2.5 dB",
            "F2 apply",
            "Esc back",
            "█",
            "│",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        // All bands are drawn side by side with their gain labels on one row.
        let width = buffer.area().width as usize;
        let rows: Vec<String> = buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        assert!(
            rows.iter().any(|row| row.contains("+0.5 dB")
                && row.contains("+2.0 dB")
                && row.contains("-2.5 dB")),
            "gain labels should share one row:\n{rendered}"
        );

        // Unselected bands keep their band role colors while the selected
        // chart body stays bold in its band color without reverse video so
        // block glyphs are not inverted.
        let theme = theme();
        let selected_bar_style = theme.band(2).add_modifier(Modifier::BOLD);
        let mut selected_bar = false;
        let mut band0_bar = false;
        let mut band1_bar = false;
        let mut reversed_bar = false;
        for cell in buffer.content() {
            if !matches!(cell.symbol(), "█" | "│") {
                continue;
            }
            reversed_bar |= cell.modifier.contains(Modifier::REVERSED);
            selected_bar |= cell_has_style(cell, selected_bar_style);
            band0_bar |= cell_has_style(cell, theme.band(0));
            band1_bar |= cell_has_style(cell, theme.band(1));
        }
        assert!(
            selected_bar,
            "selected band bar should be bold in its band color"
        );
        assert!(!reversed_bar, "chart body cells must not use reverse video");
        assert!(
            band0_bar && band1_bar,
            "unselected bands should use band roles"
        );
        assert_ne!(theme.band(0), theme.band(1));

        assert_cell_style(&buffer, "3/3", theme.selected());
        assert_cell_style(&buffer, "-2.5 dB", theme.selected());
    }

    #[test]
    fn custom_equalizer_editor_keeps_bands_side_by_side_in_small_terminal() {
        let info = crate::equalizer::EqualizerInfo::new(10, 0.0, 0.5, -12.0, 12.0).unwrap();
        let curve: Vec<f64> = (0..10).map(|index| index as f64).collect();
        let mut editor = custom_editor_with_curve(curve, Some(info));
        // Wrap left to the last band.
        editor.handle_key(key(KeyCode::Left));

        let buffer = render_with_device_buffer(&state(), &editor, 40, 16);
        let rendered = buffer_to_string(&buffer);
        for expected in [
            "10 bands · -12..12 dB · step 0.5",
            "Band 10/10  +9.0 dB",
            "█",
            "F2 apply",
            "Esc back",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("▲ "));
        let width = buffer.area().width as usize;
        let rows: Vec<String> = buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        assert!(
            rows.iter()
                .any(|row| row.contains('1') && row.contains('2') && row.contains("10")),
            "band labels should share one row:\n{rendered}"
        );

        let narrow = render_with_device(&state(), &editor, 40, 16);
        assert!(narrow.contains("10 bands"), "{narrow}");
        assert!(narrow.contains("Band 10/10"), "{narrow}");
        assert!(narrow.contains("F2 apply"), "{narrow}");

        let tiny = render_with_device(&state(), &editor, 40, 12);
        assert!(tiny.contains("Band 10/10"), "{tiny}");
        assert!(tiny.contains("F2 apply"), "{tiny}");
    }

    #[test]
    fn custom_equalizer_editor_shows_validation_errors_in_the_subview() {
        let mut editor = custom_editor_with_curve(vec![0.0, 0.0, 0.0], Some(eq_info(3)));
        if let DeviceView::EqualizerCurve(custom) = editor.view_mut() {
            custom.bands[1] = f64::NAN;
        }
        editor.handle_key(key(KeyCode::F(2)));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("finite"), "{rendered}");
        assert!(rendered.contains("F2 apply"), "{rendered}");
    }

    #[test]
    fn equalizer_subviews_show_write_errors_in_a_small_terminal() {
        let info = eq_info(3);
        let mut custom = custom_editor_with_curve(vec![0.0, 0.0, 0.0], Some(info));
        custom.message = Some("write failed".to_string());
        let rendered = render_with_device(&state(), &custom, 40, 16);
        assert!(rendered.contains("write failed"), "{rendered}");
        assert!(rendered.contains("F2 apply"), "{rendered}");

        let mut param = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        param.equalizer_info = Some(info);
        param.handle_key(key(KeyCode::Enter));
        param.handle_key(key(KeyCode::Enter));
        param.message = Some("write failed".to_string());
        let rendered = render_with_device(&state(), &param, 40, 16);
        assert!(rendered.contains("write failed"), "{rendered}");
        assert!(rendered.contains("F2 apply"), "{rendered}");
    }

    #[test]
    fn equalizer_subviews_wrap_long_errors() {
        let info = eq_info(3);
        let mut custom = custom_editor_with_curve(vec![0.0, 0.0, 0.0], Some(info));
        custom.message = Some(LONG_ERROR.to_string());
        let rendered = render_with_device(&state(), &custom, WIDTH, HEIGHT);
        assert_wrapped_text(&rendered, LONG_ERROR);
        assert!(rendered.contains("F2 apply"), "{rendered}");

        let mut param = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        param.equalizer_info = Some(info);
        param.handle_key(key(KeyCode::Enter));
        param.handle_key(key(KeyCode::Enter));
        param.message = Some(LONG_ERROR.to_string());
        let rendered = render_with_device(&state(), &param, WIDTH, HEIGHT);
        assert_wrapped_text(&rendered, LONG_ERROR);
        assert!(rendered.contains("F2 apply"), "{rendered}");
    }

    #[test]
    fn parametric_editor_renders_fields_highlight_and_numeric_edit() {
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_info = Some(eq_info(3));
        editor.parametric_equalizer = Some(vec![
            eq_band(100, 2.0, 1.5, crate::equalizer::ParametricKind::LowShelf),
            eq_band(1000, 0.0, 1.0, crate::equalizer::ParametricKind::Peaking),
        ]);
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Enter));

        let buffer = render_with_device_buffer(&state(), &editor, WIDTH, HEIGHT);
        let rendered = buffer_to_string(&buffer);
        for expected in [
            "2 bands · gain -12..12 dB",
            "Band 1/2 · lowshelf",
            "20 Hz",
            "100 Hz",
            "1 kHz",
            "10 kHz",
            "20 kHz",
            "1/2 100Hz ◆",
            "◆",
            "Freq: 100 Hz",
            "Gain: +2.0 dB",
            "Q: 1.50",
            "Type: lowshelf",
            "F2 apply",
            "a add • d del • s sort",
            "Esc",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("peaking"), "{rendered}");

        // The selected field uses reverse-video bold styling while the other
        // field on the same row keeps its semantic band palette color.
        let theme = theme();
        let width = buffer.area().width as usize;
        let field_row = buffer
            .content()
            .chunks(width)
            .find(|row| {
                let text: String = row.iter().map(|cell| cell.symbol()).collect();
                text.contains("Freq: 100 Hz")
            })
            .expect("field row");
        assert!(
            field_row
                .iter()
                .any(|cell| cell_has_style(cell, theme.selected())),
            "selected field should be reversed+bold"
        );
        assert!(
            field_row
                .iter()
                .any(|cell| cell_has_style(cell, theme.band(1))),
            "unselected field should keep its band role color"
        );

        // The wide chart uses Braille cells for the computed response curve,
        // a readable frequency axis, and a selected-band marker.
        let rows: Vec<String> = buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        assert!(
            rows.iter().any(|row| {
                row.contains("20 Hz")
                    && row.contains("100 Hz")
                    && row.contains("1 kHz")
                    && row.contains("10 kHz")
                    && row.contains("20 kHz")
            }),
            "frequency labels should share one axis row:\n{rendered}"
        );
        assert!(
            has_braille(&rendered),
            "expected Braille curve:\n{rendered}"
        );
        let mut saw_curve = false;
        for cell in buffer.content() {
            if cell.symbol().chars().any(is_braille) {
                saw_curve = true;
                assert!(
                    cell_has_style(cell, theme.accent()),
                    "curve cell should use accent role: {cell:?}"
                );
                assert!(
                    !cell.modifier.contains(Modifier::REVERSED),
                    "curve cells must not use reverse video"
                );
            }
        }
        assert!(saw_curve, "expected styled Braille cells");
        assert_cell_style(&buffer, "◆", theme.band(0).add_modifier(Modifier::BOLD));
        assert_cell_style(&buffer, "1/2 100Hz", theme.band(0));
        assert_cell_style(&buffer, "20 Hz", theme.axis());
        assert_cell_style(&buffer, "1/2 ·", theme.selected());

        // Selecting another band swaps the detail fields below the chart.
        editor.handle_key(key(KeyCode::Right));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        for expected in [
            "Band 2/2 · peaking",
            "Freq: 1000 Hz",
            "Gain: +0.0 dB",
            "Q: 1.00",
            "Type: peaking",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        editor.handle_key(key(KeyCode::Left));

        // Move to gain, start numeric input and type a negative decimal.
        editor.handle_key(key(KeyCode::Tab));
        editor.handle_key(key(KeyCode::Enter));
        for character in ['-', '1', '.', '5'] {
            editor.handle_key(key(KeyCode::Char(character)));
        }
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        for expected in [
            "Gain: [-1.5_]",
            "Numeric edit",
            "Enter confirm",
            "Esc cancel input",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Gain: -1.5 dB"), "{rendered}");
    }

    #[test]
    fn parametric_editor_shows_validation_errors_and_side_by_side_bands_narrow() {
        let mut bad = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        bad.parametric_equalizer = Some(vec![eq_band(
            10,
            0.0,
            1.0,
            crate::equalizer::ParametricKind::Peaking,
        )]);
        bad.handle_key(key(KeyCode::Enter));
        bad.handle_key(key(KeyCode::Enter));
        bad.handle_key(key(KeyCode::F(2)));
        let rendered = render_with_device(&state(), &bad, WIDTH, HEIGHT);
        assert!(rendered.contains("frequency"), "{rendered}");

        let bands: Vec<_> = (0..10)
            .map(|index| {
                eq_band(
                    1000 + index as u16 * 100,
                    index as f64,
                    1.0,
                    crate::equalizer::ParametricKind::Peaking,
                )
            })
            .collect();
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_info = Some(eq_info(10));
        editor.parametric_equalizer = Some(bands);
        editor.handle_key(key(KeyCode::Enter));
        editor.handle_key(key(KeyCode::Enter));
        // Wrap left to the last band.
        editor.handle_key(key(KeyCode::Left));

        let buffer = render_with_device_buffer(&state(), &editor, 40, 16);
        let rendered = buffer_to_string(&buffer);
        for expected in [
            "Band 10/10 · peaking",
            "Freq: 1900 Hz",
            "Gain: +9.0 dB",
            "Q: 1.00",
            "Type: peaking",
            "F2 apply",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(!rendered.contains("▲ "));
        let width = buffer.area().width as usize;
        let rows: Vec<String> = buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        assert!(
            rows.iter()
                .any(|row| row.contains('█') && row.chars().filter(|c| *c == '█').count() >= 2),
            "expected side-by-side colored bars:\n{rendered}"
        );
        assert!(
            rows.iter()
                .any(|row| row.contains('1') && row.contains('2') && row.contains("10")),
            "band labels should share one row:\n{rendered}"
        );
        assert!(!has_braille(&rendered), "{rendered}");

        let wide = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(has_braille(&wide), "{wide}");
        for expected in [
            "20 Hz",
            "100 Hz",
            "1 kHz",
            "10 kHz",
            "20 kHz",
            "Band 10/10 · peaking",
            "10/10 1900Hz",
            "◆",
        ] {
            assert!(wide.contains(expected), "missing {expected:?}:\n{wide}");
        }
    }

    #[test]
    fn eq_chart_uses_semantic_band_and_selection_roles() {
        let theme = theme();
        let scale = EqScale {
            min: -12.0,
            max: 12.0,
            baseline: 0.0,
        };
        let (chart, labels) = eq_chart_lines(&[6.0, -6.0], None, 0, scale, 80, 6, &theme);

        let chart_styles: Vec<_> = chart
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.style)
            .collect();
        let selected_chart_style = theme.band(0).add_modifier(Modifier::BOLD);
        assert!(chart_styles.contains(&selected_chart_style));
        assert!(chart_styles.contains(&theme.band(1)));
        assert!(!chart_styles.contains(&theme.selected()));
        assert!(!chart_styles.contains(&theme.band(0)));
        assert!(
            chart
                .iter()
                .flat_map(|line| line.spans.iter())
                .all(|span| !span.style.add_modifier.contains(Modifier::REVERSED))
        );

        let label_styles: Vec<_> = labels
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.style)
            .collect();
        assert!(label_styles.contains(&theme.selected()));
        assert!(label_styles.contains(&theme.band(1)));
        for row in &labels {
            assert!(
                row.spans.iter().any(|span| span.style == theme.selected()),
                "selected band label and gain spans should use selected(): {row:?}"
            );
        }

        let no_color = Theme::no_color();
        let (chart, labels) = eq_chart_lines(&[6.0, -6.0], None, 0, scale, 80, 6, &no_color);
        let mut saw_chart_bold = false;
        for span in chart.iter().flat_map(|line| line.spans.iter()) {
            assert_eq!(span.style.fg, None, "{span:?}");
            assert_eq!(span.style.bg, None, "{span:?}");
            assert!(
                !span.style.add_modifier.contains(Modifier::REVERSED),
                "chart body must not be reversed: {span:?}"
            );
            saw_chart_bold |= span.style.add_modifier.contains(Modifier::BOLD);
        }
        assert!(saw_chart_bold);

        let mut saw_selected_modifier = false;
        for span in labels.iter().flat_map(|line| line.spans.iter()) {
            assert_eq!(span.style.fg, None, "{span:?}");
            assert_eq!(span.style.bg, None, "{span:?}");
            saw_selected_modifier |= span
                .style
                .add_modifier
                .contains(Modifier::REVERSED | Modifier::BOLD);
        }
        assert!(saw_selected_modifier);
    }

    #[test]
    fn custom_compact_band_row_keeps_reversed_text_selection() {
        let editor = custom_editor_with_curve(vec![0.0, 1.0, 2.0], Some(eq_info(3)));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom equalizer view");
        };
        let theme = theme();
        let lines = custom_equalizer_lines(Rect::new(0, 0, 20, 6), &editor, custom, &[], &theme);
        let compact = lines
            .iter()
            .find(|line| {
                if line.spans.len() != 3 {
                    return false;
                }
                let text: String = line
                    .spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect();
                text.contains('1') && text.contains('2') && text.contains('3')
            })
            .expect("compact band index row");
        assert_eq!(compact.spans.len(), 3);
        assert_eq!(compact.spans[0].style, theme.selected());
        assert_eq!(compact.spans[1].style, theme.band(1));
        assert_eq!(compact.spans[2].style, theme.band(2));
    }

    #[test]
    fn format_eq_frequency_prefers_exact_hz_and_falls_back_to_khz() {
        assert_eq!(format_eq_frequency(100, 6).as_deref(), Some("100Hz"));
        assert_eq!(format_eq_frequency(1000, 7).as_deref(), Some("1000Hz"));
        assert_eq!(format_eq_frequency(1000, 5).as_deref(), Some("1kHz"));
        assert_eq!(format_eq_frequency(20000, 6).as_deref(), Some("20kHz"));
        assert_eq!(format_eq_frequency(1250, 6).as_deref(), Some("1250Hz"));
        assert_eq!(format_eq_frequency(1250, 5), None);
        assert_eq!(format_eq_frequency(20, 3), None);
    }

    #[test]
    fn custom_editor_gain_numeric_input_renders_buffer_and_cancel() {
        let mut editor = custom_editor_with_curve(vec![1.5, 0.0, -1.0], Some(eq_info(3)));
        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        for expected in [
            "Band 1/3  [1.5_]",
            "Numeric edit",
            "Enter confirm",
            "Esc cancel input",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }

        editor.handle_key(key(KeyCode::Char('x')));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Invalid character 'x'"), "{rendered}");
        assert!(rendered.contains("Band 1/3  [1.5_]"), "{rendered}");

        editor.handle_key(key(KeyCode::Backspace));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Band 1/3  [1._]"), "{rendered}");
        editor.handle_key(key(KeyCode::Backspace));
        editor.handle_key(key(KeyCode::Backspace));
        editor.handle_key(key(KeyCode::Char('-')));
        editor.handle_key(key(KeyCode::Char('2')));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Band 1/3  [-2_]"), "{rendered}");
        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Band 1/3  -2.0 dB"), "{rendered}");
        assert!(rendered.contains("modified"), "{rendered}");
        assert!(!rendered.contains("Numeric edit"), "{rendered}");
        assert!(!rendered.contains("Unsaved changes"), "{rendered}");

        // Cancel a fresh input on the original value: no dirty marker, no warning.
        editor.handle_key(key(KeyCode::Char('u')));
        editor.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Band 1/3  [1.5_]"), "{rendered}");
        editor.handle_key(key(KeyCode::Esc));
        let rendered = render_with_device(&state(), &editor, WIDTH, HEIGHT);
        assert!(rendered.contains("Band 1/3  +1.5 dB"), "{rendered}");
        assert!(!rendered.contains("modified"), "{rendered}");
        assert!(!rendered.contains("Unsaved changes"), "{rendered}");
    }

    #[test]
    fn equalizer_editor_footers_fit_40x12() {
        let custom = custom_editor_with_curve(vec![0.0; 3], Some(eq_info(3)));
        let rendered = render_with_device(&state(), &custom, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        let compact = crate::ui::tests::compact_text(&rendered);
        for hint in [
            "u undo • F2 apply • Esc back",
            "←/→ band",
            "↑/↓ gain",
            "PgUp/PgDn ±5",
            "Home/End",
        ] {
            assert!(
                compact.contains(&crate::ui::tests::compact_text(hint)),
                "missing {hint:?} in:\n{rendered}"
            );
        }
        assert!(rendered.contains("Band 1/3"), "{rendered}");
        assert!(rendered.contains("F2 apply"), "{rendered}");
        assert!(rendered.contains("Esc back"), "{rendered}");

        let wide = render_with_device(&state(), &custom, WIDTH, HEIGHT);
        let compact = crate::ui::tests::compact_text(&wide);
        for hint in [
            "u undo • F2 apply • Esc back",
            "←/→ band",
            "↑/↓ gain",
            "PgUp/PgDn ±5",
            "Home/End",
            "Enter edit gain",
            "r/R reset",
        ] {
            assert!(
                compact.contains(&crate::ui::tests::compact_text(hint)),
                "missing {hint:?} in:\n{wide}"
            );
        }

        let mut param = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        param.equalizer_info = Some(eq_info(3));
        param.handle_key(key(KeyCode::Enter));
        param.handle_key(key(KeyCode::Enter));
        let rendered = render_with_device(&state(), &param, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        let compact = crate::ui::tests::compact_text(&rendered);
        for hint in [
            "u undo • F2 apply • Esc back",
            "←/→ band",
            "Tab/ShiftTab field",
            "↑/↓ adjust",
            "PgUp/PgDn coarse",
        ] {
            assert!(
                compact.contains(&crate::ui::tests::compact_text(hint)),
                "missing {hint:?} in:\n{rendered}"
            );
        }
        assert!(rendered.contains("Band 1/1"), "{rendered}");
        assert!(rendered.contains("F2 apply"), "{rendered}");
        assert!(rendered.contains("Esc back"), "{rendered}");
    }

    #[test]
    fn equalizer_editor_warnings_keep_essential_footer_visible_at_40x12() {
        let mut custom = custom_editor_with_curve(vec![0.0; 3], Some(eq_info(3)));
        custom.handle_key(key(KeyCode::Up));
        custom.handle_key(key(KeyCode::Esc));
        assert_eq!(
            custom.message.as_deref(),
            Some(crate::device_editor::UNSAVED_CHANGES_WARNING)
        );
        let rendered = render_with_device(&state(), &custom, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        let compact = crate::ui::tests::compact_text(&rendered);
        assert!(
            compact.contains(&crate::ui::tests::compact_text(
                crate::device_editor::UNSAVED_CHANGES_WARNING
            )),
            "{rendered}"
        );
        assert!(
            compact.contains(&crate::ui::tests::compact_text(
                "u undo • F2 apply • Esc back"
            )),
            "{rendered}"
        );
        assert!(rendered.contains("Esc back"), "{rendered}");

        // A 3+ line backend error still leaves the essential footer visible.
        custom.message = Some(LONG_ERROR.to_string());
        let rendered = render_with_device(&state(), &custom, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        let compact = crate::ui::tests::compact_text(&rendered);
        assert!(
            compact.contains(&crate::ui::tests::compact_text(LONG_ERROR)),
            "{rendered}"
        );
        assert!(
            compact.contains(&crate::ui::tests::compact_text(
                "u undo • F2 apply • Esc back"
            )),
            "{rendered}"
        );

        let mut param = DeviceEditor::new(
            "Test Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        param.equalizer_info = Some(eq_info(3));
        param.handle_key(key(KeyCode::Enter));
        param.handle_key(key(KeyCode::Enter));
        param.handle_key(key(KeyCode::Tab));
        param.handle_key(key(KeyCode::Up));
        param.handle_key(key(KeyCode::Esc));
        assert_eq!(
            param.message.as_deref(),
            Some(crate::device_editor::UNSAVED_CHANGES_WARNING)
        );
        let rendered = render_with_device(&state(), &param, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        let compact = crate::ui::tests::compact_text(&rendered);
        assert!(
            compact.contains(&crate::ui::tests::compact_text(
                crate::device_editor::UNSAVED_CHANGES_WARNING
            )),
            "{rendered}"
        );
        assert!(
            compact.contains(&crate::ui::tests::compact_text(
                "u undo • F2 apply • Esc back"
            )),
            "{rendered}"
        );
        assert!(rendered.contains("Esc back"), "{rendered}");
        assert!(rendered.contains("Band 1/1"), "{rendered}");
        assert!(rendered.contains("Freq:"), "{rendered}");
    }

    #[test]
    fn parametric_editor_keeps_chart_for_small_band_counts_at_40x16() {
        for count in 1..=6u16 {
            let bands: Vec<_> = (0..count)
                .map(|index| {
                    eq_band(
                        100 * (index + 1),
                        8.0,
                        1.0,
                        crate::equalizer::ParametricKind::Peaking,
                    )
                })
                .collect();
            let mut editor = DeviceEditor::new(
                "Test Device",
                vec!["parametric equalizer".to_string()],
                None,
                None,
                false,
            );
            editor.equalizer_info = Some(eq_info(count as u8));
            editor.parametric_equalizer = Some(bands);
            editor.handle_key(key(KeyCode::Enter));
            editor.handle_key(key(KeyCode::Enter));
            let rendered = render_with_device(&state(), &editor, 40, 16);
            assert_eq!(rendered.lines().count(), 16, "count {count}");
            assert!(
                rendered.lines().all(|line| line.chars().count() <= 40),
                "count {count}:\n{rendered}"
            );
            assert!(rendered.contains("100Hz"), "count {count}:\n{rendered}");
            assert!(rendered.contains("█"), "count {count}:\n{rendered}");
            assert!(
                rendered.contains("u undo • F2 apply • Esc back"),
                "count {count}:\n{rendered}"
            );
        }
    }

    #[test]
    fn parametric_response_chart_wide_and_medium_widths_show_axis_and_marker() {
        let bands = vec![
            eq_band(100, 2.0, 0.707, crate::equalizer::ParametricKind::LowShelf),
            eq_band(1000, 6.0, 1.5, crate::equalizer::ParametricKind::Peaking),
            eq_band(8000, -3.0, 1.0, crate::equalizer::ParametricKind::HighShelf),
        ];
        let mut editor = parametric_editor_with_bands(bands);
        editor.handle_key(key(KeyCode::Right));

        for (width, height) in [(120u16, 24u16), (100, 24)] {
            let buffer = render_with_device_buffer(&state(), &editor, width, height);
            let rendered = buffer_to_string(&buffer);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(has_braille(&rendered), "{width}x{height}:\n{rendered}");
            for expected in [
                "20 Hz",
                "100 Hz",
                "1 kHz",
                "10 kHz",
                "20 kHz",
                "◆",
                "2/3 1000Hz ◆",
                "Band 2/3 · peaking",
                "Freq: 1000 Hz",
                "Gain: +6.0 dB",
                "Q: 1.50",
                "Type: peaking",
                "u undo • F2 apply • Esc back",
                "a add • d del • s sort",
            ] {
                assert!(
                    rendered.contains(expected),
                    "{width}x{height} missing {expected:?}:\n{rendered}"
                );
            }
            if width == 120 {
                let theme = theme();
                assert_cell_style(&buffer, "◆", theme.band(1).add_modifier(Modifier::BOLD));
                assert_cell_style(&buffer, "2/3 1000Hz", theme.band(1));
                assert_cell_style(&buffer, "20 Hz", theme.axis());
                assert_cell_style(&buffer, "2/3 ·", theme.selected());
                let mut saw_curve = false;
                for cell in buffer.content() {
                    if cell.symbol().chars().any(is_braille) {
                        saw_curve = true;
                        assert!(
                            cell_has_style(cell, theme.accent()),
                            "curve cell should use accent role: {cell:?}"
                        );
                        assert!(!cell.modifier.contains(Modifier::REVERSED));
                    }
                }
                assert!(saw_curve);
            }
        }

        // At 42 columns the modal inner width is 36, still enough for the
        // curve, but interior frequency labels are reduced to avoid overlap.
        let buffer = render_with_device_buffer(&state(), &editor, 42, 24);
        let rendered = buffer_to_string(&buffer);
        assert_eq!(rendered.lines().count(), 24);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 42),
            "{rendered}"
        );
        assert!(has_braille(&rendered), "{rendered}");
        for expected in [
            "20 Hz",
            "1 kHz",
            "20 kHz",
            "◆",
            "2/3 1000Hz ◆",
            "Band 2/3 · peaking",
            "Freq: 1000 Hz",
            "u undo • F2 apply • Esc back",
        ] {
            assert!(
                rendered.contains(expected),
                "42x24 missing {expected:?}:\n{rendered}"
            );
        }
        assert!(!rendered.contains("100 Hz"), "{rendered}");
        assert!(!rendered.contains("10 kHz"), "{rendered}");
    }

    #[test]
    fn parametric_response_chart_falls_back_on_small_terminals() {
        let bands = vec![
            eq_band(100, 8.0, 0.7, crate::equalizer::ParametricKind::LowShelf),
            eq_band(1000, -8.0, 1.0, crate::equalizer::ParametricKind::Peaking),
            eq_band(8000, 8.0, 1.0, crate::equalizer::ParametricKind::HighShelf),
        ];
        let editor = parametric_editor_with_bands(bands);

        let buffer = render_with_device_buffer(&state(), &editor, 40, 16);
        let rendered = buffer_to_string(&buffer);
        assert_eq!(rendered.lines().count(), 16);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        assert!(!has_braille(&rendered), "{rendered}");
        assert!(rendered.contains("█"), "{rendered}");
        for expected in [
            "100Hz",
            "1000Hz",
            "8000Hz",
            "Band 1/3 · lowshelf",
            "Freq: 100 Hz",
            "Gain: +8.0 dB",
            "u undo • F2 apply • Esc back",
        ] {
            assert!(
                rendered.contains(expected),
                "40x16 missing {expected:?}:\n{rendered}"
            );
        }
        let width = buffer.area().width as usize;
        let theme = theme();
        let mut selected_bar = false;
        for cell in buffer.content() {
            if matches!(cell.symbol(), "█" | "│") && !cell_has_style(cell, theme.axis()) {
                selected_bar |= cell_has_style(cell, theme.band(0).add_modifier(Modifier::BOLD));
            }
        }
        assert!(selected_bar);
        assert_cell_style(&buffer, "100Hz", theme.selected());

        let buffer = render_with_device_buffer(&state(), &editor, 40, 12);
        let rendered = buffer_to_string(&buffer);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        assert!(!has_braille(&rendered), "{rendered}");
        assert!(!rendered.contains('█'), "{rendered}");
        for expected in [
            "Band 1/3 · lowshelf",
            "Freq: 100 Hz",
            "Gain: +8.0 dB",
            "Q: 0.70",
            "Type: lowshelf",
            "u undo • F2 apply • Esc back",
            "Esc back",
        ] {
            assert!(
                rendered.contains(expected),
                "40x12 missing {expected:?}:\n{rendered}"
            );
        }
        let rows: Vec<String> = buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        assert!(
            rows.iter().any(|row| {
                let tokens: Vec<&str> = row
                    .split_whitespace()
                    .filter(|token| token.chars().all(|character| character.is_ascii_digit()))
                    .collect();
                tokens == ["1", "2", "3"]
            }),
            "expected compact band index row:\n{rendered}"
        );
    }

    #[test]
    fn parametric_editor_wraps_long_errors_at_40x12() {
        let mut editor = parametric_editor_with_bands(vec![eq_band(
            1000,
            0.0,
            1.0,
            crate::equalizer::ParametricKind::Peaking,
        )]);
        editor.message = Some(LONG_ERROR.to_string());
        let rendered = render_with_device(&state(), &editor, 40, 12);
        assert_eq!(rendered.lines().count(), 12);
        assert!(
            rendered.lines().all(|line| line.chars().count() <= 40),
            "{rendered}"
        );
        assert_wrapped_text(&rendered, LONG_ERROR);
        assert!(rendered.contains("Freq: 1000 Hz"), "{rendered}");
    }

    #[test]
    fn response_chart_uses_semantic_roles_and_no_color_keeps_glyph_cues() {
        let bands = [
            eq_band(100, 2.0, 0.707, crate::equalizer::ParametricKind::LowShelf),
            eq_band(1000, 6.0, 1.5, crate::equalizer::ParametricKind::Peaking),
        ];
        let scale = EqScale {
            min: -12.0,
            max: 12.0,
            baseline: 0.0,
        };
        let line_width = |line: &Line<'_>| -> usize {
            line.spans
                .iter()
                .map(|span| span.content.chars().count())
                .sum()
        };

        let theme = theme();
        let (chart, axis, marker) = response_chart_lines(&bands, 1, scale, 76, 5, &theme);
        assert_eq!(chart.len(), 5);
        assert!(chart.iter().any(|line| {
            line.spans
                .iter()
                .any(|span| span.content.chars().any(is_braille))
        }));
        for line in &chart {
            assert_eq!(line_width(line), 76);
            assert!(line.spans.iter().any(|span| span.style == theme.accent()));
            assert!(
                line.spans
                    .iter()
                    .all(|span| !span.style.add_modifier.contains(Modifier::REVERSED))
            );
        }
        assert_eq!(line_width(&axis), 76);
        assert!(axis.spans.iter().any(|span| span.style == theme.axis()));
        assert_eq!(line_width(&marker), 76);
        let marker_span = marker
            .spans
            .iter()
            .find(|span| span.content.contains('◆'))
            .expect("selected marker glyph");
        assert_eq!(
            marker_span.style,
            theme.band(1).add_modifier(Modifier::BOLD)
        );
        assert!(marker.spans.iter().any(|span| span.style == theme.band(1)));
        assert!(line_text(&marker).contains("2/2 1000Hz ◆"));
        assert!(
            marker
                .spans
                .iter()
                .any(|span| span.content.as_ref() == "2/2 1000Hz" && span.style == theme.band(1))
        );
        assert!(
            !marker
                .spans
                .iter()
                .any(|span| span.content.starts_with(' ') && span.style == theme.band(1))
        );

        // Right placement keeps the marker first, followed by one plain space
        // and the bare band label.
        let right_bands = [eq_band(
            100,
            0.0,
            1.0,
            crate::equalizer::ParametricKind::Peaking,
        )];
        let (_, _, right_marker) = response_chart_lines(&right_bands, 0, scale, 36, 4, &theme);
        assert_eq!(line_width(&right_marker), 36);
        assert!(line_text(&right_marker).contains("◆ 1/1 100Hz"));
        assert!(
            right_marker
                .spans
                .iter()
                .any(|span| span.content.as_ref() == "1/1 100Hz" && span.style == theme.band(0))
        );

        // When neither side has room for marker + space + label, only the
        // marker is drawn.
        let (_, _, omitted_marker) = response_chart_lines(&right_bands, 0, scale, 10, 4, &theme);
        let omitted = line_text(&omitted_marker);
        assert_eq!(line_width(&omitted_marker), 10);
        assert!(omitted.contains('◆'), "{omitted:?}");
        assert!(!omitted.contains("1/1"), "{omitted:?}");
        assert!(!omitted.contains("100Hz"), "{omitted:?}");

        let no_color = Theme::no_color();
        let (chart, axis, marker) = response_chart_lines(&bands, 1, scale, 76, 5, &no_color);
        assert!(
            chart
                .iter()
                .chain(std::iter::once(&axis))
                .chain(std::iter::once(&marker))
                .flat_map(|line| line.spans.iter())
                .all(|span| span.style.fg.is_none() && span.style.bg.is_none())
        );
        assert!(
            chart
                .iter()
                .flat_map(|line| line.spans.iter())
                .any(|span| span.content.chars().any(is_braille))
        );
        assert!(
            marker.spans.iter().any(|span| span.content.contains('◆')
                && span.style.add_modifier.contains(Modifier::BOLD))
        );
        assert!(
            axis.spans
                .iter()
                .any(|span| span.style.add_modifier.contains(Modifier::DIM))
        );
    }

    #[test]
    fn frequency_axis_mapping_and_label_reduction() {
        assert_eq!(frequency_to_column(20.0, 71), 0);
        assert_eq!(frequency_to_column(20_000.0, 71), 70);
        assert_eq!(frequency_to_column(1000.0, 71), 40);
        assert_eq!(frequency_to_column(0.0, 71), 0);
        assert_eq!(frequency_to_column(f64::NAN, 71), 0);
        assert_eq!(frequency_to_column(1.0e9, 71), 70);
        assert_eq!(frequency_to_column(1000.0, 0), 0);

        let wide = frequency_axis_labels(71);
        assert_eq!(wide.chars().count(), 71);
        for label in ["20 Hz", "100 Hz", "1 kHz", "10 kHz", "20 kHz"] {
            assert!(wide.contains(label), "missing {label:?} in {wide:?}");
        }
        for (label, freq) in [
            ("20 Hz", 20.0),
            ("100 Hz", 100.0),
            ("1 kHz", 1000.0),
            ("10 kHz", 10_000.0),
            ("20 kHz", 20_000.0),
        ] {
            let start = wide.find(label).unwrap();
            let column = frequency_to_column(freq, 71);
            assert!(
                (start..start + label.len()).contains(&column),
                "{label:?} at {start}..{} should contain column {column} in {wide:?}",
                start + label.len()
            );
        }

        let medium = frequency_axis_labels(39);
        assert_eq!(medium.chars().count(), 39);
        for label in ["20 Hz", "100 Hz", "1 kHz", "20 kHz"] {
            assert!(medium.contains(label), "missing {label:?} in {medium:?}");
        }
        // 10 kHz cannot shift far enough to clear 20 kHz while staying within
        // half its label width of the true log column, so it is omitted.
        assert!(!medium.contains("10 kHz"), "{medium:?}");

        let narrow = frequency_axis_labels(31);
        assert_eq!(narrow.chars().count(), 31);
        for label in ["20 Hz", "1 kHz", "20 kHz"] {
            assert!(narrow.contains(label), "missing {label:?} in {narrow:?}");
        }
        assert!(!narrow.contains("100 Hz"), "{narrow:?}");
        assert!(!narrow.contains("10 kHz"), "{narrow:?}");

        let tiny = frequency_axis_labels(10);
        assert_eq!(tiny.chars().count(), 10);
        assert!(tiny.contains("20 Hz"), "{tiny:?}");
        assert!(!tiny.contains("20 kHz"), "{tiny:?}");
        assert!(!tiny.contains("Hz20"), "{tiny:?}");

        let tiny_with_room = frequency_axis_labels(12);
        assert_eq!(tiny_with_room.chars().count(), 12);
        assert!(tiny_with_room.contains("20 Hz"), "{tiny_with_room:?}");
        assert!(tiny_with_room.contains("20 kHz"), "{tiny_with_room:?}");
        assert!(
            !tiny_with_room.contains("20 Hz20 kHz"),
            "{tiny_with_room:?}"
        );

        assert_eq!(frequency_axis_labels(3).chars().count(), 3);
    }

    #[test]
    fn response_chart_baseline_label_aligns_on_asymmetric_range() {
        let bands = [eq_band(
            1000,
            0.0,
            1.0,
            crate::equalizer::ParametricKind::Peaking,
        )];
        let scale = EqScale {
            min: -12.0,
            max: 2.0,
            baseline: 0.0,
        };
        let theme = theme();
        let (chart, _, _) = response_chart_lines(&bands, 0, scale, 40, 12, &theme);
        let rows: Vec<String> = chart.iter().map(line_text).collect();
        // Baseline 0 maps to subrow round((2 / 14) * (12 * 4 - 1)) = 7, so its
        // label belongs on row 1 with the flat 0 dB curve, not row 2 as the
        // old row-only rounding produced.
        let baseline_rows: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter_map(|(row, text)| text.contains("  0 │").then_some(row))
            .collect();
        assert_eq!(baseline_rows, vec![1], "{rows:#?}");
        assert!(
            rows[1].chars().any(is_braille),
            "0 dB curve should share baseline row:\n{rows:#?}"
        );
    }

    #[test]
    fn parametric_response_marker_aligns_with_selected_frequency() {
        let bands = vec![
            eq_band(100, 8.0, 1.0, crate::equalizer::ParametricKind::Peaking),
            eq_band(1000, -8.0, 1.0, crate::equalizer::ParametricKind::Peaking),
            eq_band(10_000, 8.0, 1.0, crate::equalizer::ParametricKind::Peaking),
        ];
        let mut editor = parametric_editor_with_bands(bands);
        let inner_x = 22usize;
        let gutter_width = 5usize;
        let plot_width = 76 - gutter_width;
        for (index, (freq, label)) in [
            (100.0, "1/3 100Hz ◆"),
            (1000.0, "2/3 1000Hz ◆"),
            (10_000.0, "3/3 10000Hz ◆"),
        ]
        .into_iter()
        .enumerate()
        {
            if index > 0 {
                editor.handle_key(key(KeyCode::Right));
            }
            let buffer = render_with_device_buffer(&state(), &editor, 120, 24);
            let rendered = buffer_to_string(&buffer);
            let (marker_x, _) = find_text(&buffer, "◆").expect("selected marker");
            let expected_x = inner_x + gutter_width + frequency_to_column(freq, plot_width);
            assert_eq!(
                marker_x as usize, expected_x,
                "marker for {freq} Hz misaligned:\n{rendered}"
            );
            assert!(
                rendered.contains(label),
                "missing {label:?} for {freq} Hz:\n{rendered}"
            );
        }
    }

    #[test]
    fn equalizer_editors_wide_footer_shows_profile_shortcuts() {
        let custom = custom_editor_with_curve(vec![0.0; 3], Some(eq_info(3)));
        for (width, height) in [(120u16, 24u16), (200, 24)] {
            let rendered = render_with_device(&state(), &custom, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(
                rendered.contains("F5/F6 profiles"),
                "{width}x{height} missing profile shortcut hint:\n{rendered}"
            );
            assert!(
                rendered.contains("F5") && rendered.contains("F6"),
                "{rendered}"
            );
        }

        let param = parametric_editor_with_bands(vec![eq_band(
            1000,
            0.0,
            1.0,
            crate::equalizer::ParametricKind::Peaking,
        )]);
        for (width, height) in [(120u16, 24u16), (200, 24)] {
            let rendered = render_with_device(&state(), &param, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(
                rendered.contains("F5/F6 profiles"),
                "{width}x{height} missing profile shortcut hint:\n{rendered}"
            );
            assert!(
                rendered.contains("F5") && rendered.contains("F6"),
                "{rendered}"
            );
        }
    }

    #[test]
    fn equalizer_editors_render_profile_save_prompt_within_40x12() {
        let mut profiles = crate::eq_profiles::EqProfiles::default();
        profiles.insert(
            "unknown",
            "Bass".to_string(),
            crate::eq_profiles::EqProfile::Custom(vec![0.0; 3]),
        );
        let mut custom = custom_editor_with_curve(vec![0.0; 3], Some(eq_info(3)));
        custom.set_profiles("unknown", profiles);
        custom.handle_key(key(KeyCode::F(5)));
        for character in "Bass".chars() {
            custom.handle_key(key(KeyCode::Char(character)));
        }
        for (width, height) in [(40u16, 12u16), (40, 16), (120, 24)] {
            let rendered = render_with_device(&state(), &custom, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(
                rendered.contains("Profile name: [Bass_]"),
                "{width}x{height}:\n{rendered}"
            );
            assert!(
                crate::ui::tests::compact_text(&rendered)
                    .contains(&crate::ui::tests::compact_text("Enter save • Esc cancel")),
                "{width}x{height}:\n{rendered}"
            );
        }

        custom.handle_key(key(KeyCode::Enter));
        for (width, height) in [(40u16, 12u16), (40, 16), (120, 24)] {
            let rendered = render_with_device(&state(), &custom, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(
                rendered.contains("Overwrite profile \"Bass\"?"),
                "{width}x{height}:\n{rendered}"
            );
            assert!(
                crate::ui::tests::compact_text(&rendered).contains(
                    &crate::ui::tests::compact_text("Enter/y overwrite • Esc/n cancel")
                ),
                "{width}x{height}:\n{rendered}"
            );
        }

        let mut param = parametric_editor_with_bands(vec![eq_band(
            1000,
            0.0,
            1.0,
            crate::equalizer::ParametricKind::Peaking,
        )]);
        param.handle_key(key(KeyCode::F(5)));
        for character in "Vocal".chars() {
            param.handle_key(key(KeyCode::Char(character)));
        }
        for (width, height) in [(40u16, 12u16), (40, 16)] {
            let rendered = render_with_device(&state(), &param, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height}:\n{rendered}"
            );
            assert!(rendered.contains("Profile name: [Vocal_]"), "{rendered}");
            assert!(rendered.contains("Enter save"), "{rendered}");
            assert!(rendered.contains("Band 1/1"), "{rendered}");
        }
    }

    #[test]
    fn equalizer_views_style_profile_success_messages_with_success_role() {
        let mut custom = custom_editor_with_curve(vec![0.0; 3], Some(eq_info(3)));
        custom.message = Some("Saved profile \"Bass\"".to_string());
        let buffer = render_with_device_buffer(&state(), &custom, WIDTH, HEIGHT);
        assert_cell_style(&buffer, "Saved profile", theme().success());

        custom.message = Some("Could not save profile \"Bass\": disk full".to_string());
        let buffer = render_with_device_buffer(&state(), &custom, WIDTH, HEIGHT);
        assert_cell_style(&buffer, "Could not save", theme().error());

        let mut param = parametric_editor_with_bands(vec![eq_band(
            1000,
            0.0,
            1.0,
            crate::equalizer::ParametricKind::Peaking,
        )]);
        param.message = Some("Loaded profile \"Vocal\"".to_string());
        let buffer = render_with_device_buffer(&state(), &param, WIDTH, HEIGHT);
        assert_cell_style(&buffer, "Loaded profile", theme().success());

        let mut hub = hub_editor(Some(crate::equalizer::EqualizerMode::Custom));
        hub.message = Some("Deleted profile \"Bass\"".to_string());
        let buffer = render_with_device_buffer(&state(), &hub, WIDTH, HEIGHT);
        assert_cell_style(&buffer, "Deleted profile", theme().success());
    }

    #[test]
    fn equalizer_editor_handles_wide_unicode_profile_name_prompt_and_confirm() {
        let wide_name = "低音增强超长名称测试一二";
        let mut profiles = crate::eq_profiles::EqProfiles::default();
        profiles.insert(
            "unknown",
            wide_name.to_string(),
            crate::eq_profiles::EqProfile::Custom(vec![0.0; 3]),
        );
        let mut custom = custom_editor_with_curve(vec![0.0; 3], Some(eq_info(3)));
        custom.set_profiles("unknown", profiles);
        custom.handle_key(key(KeyCode::F(5)));
        for character in wide_name.chars() {
            custom.handle_key(key(KeyCode::Char(character)));
        }
        for (width, height) in [(40u16, 12u16), (40, 16)] {
            let rendered = render_with_device(&state(), &custom, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(rendered.contains("Profile name:"), "{rendered}");
            assert!(rendered.contains("低"), "{rendered}");
            let compact = crate::ui::tests::compact_text(&rendered);
            assert!(
                compact.contains(&crate::ui::tests::compact_text("Enter save • Esc cancel")),
                "{rendered}"
            );
        }

        custom.handle_key(key(KeyCode::Enter));
        for (width, height) in [(40u16, 12u16), (40, 16)] {
            let rendered = render_with_device(&state(), &custom, width, height);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(rendered.contains("Overwrite profile"), "{rendered}");
            assert!(rendered.contains("低"), "{rendered}");
            let compact = crate::ui::tests::compact_text(&rendered);
            assert!(
                compact.contains(&crate::ui::tests::compact_text(
                    "Enter/y overwrite • Esc/n cancel"
                )),
                "{rendered}"
            );
        }
    }

    #[test]
    fn parametric_response_chart_falls_back_on_short_wide_terminals() {
        let bands = vec![
            eq_band(100, 8.0, 0.7, crate::equalizer::ParametricKind::LowShelf),
            eq_band(1000, -8.0, 1.0, crate::equalizer::ParametricKind::Peaking),
            eq_band(8000, 8.0, 1.0, crate::equalizer::ParametricKind::HighShelf),
        ];
        let editor = parametric_editor_with_bands(bands);
        for (width, height) in [(120u16, 14u16), (100, 12)] {
            let buffer = render_with_device_buffer(&state(), &editor, width, height);
            let rendered = buffer_to_string(&buffer);
            assert_eq!(rendered.lines().count(), height as usize);
            assert!(
                rendered
                    .lines()
                    .all(|line| line.chars().count() <= width as usize),
                "{width}x{height} overflow:\n{rendered}"
            );
            assert!(
                !has_braille(&rendered),
                "{width}x{height} should fall back without a curve:\n{rendered}"
            );
            for expected in [
                "Band 1/3 · lowshelf",
                "Freq: 100 Hz",
                "Gain: +8.0 dB",
                "u undo • F2 apply • Esc back",
            ] {
                assert!(
                    rendered.contains(expected),
                    "{width}x{height} missing {expected:?}:\n{rendered}"
                );
            }
            if width == 120 {
                assert!(rendered.contains("█"), "{rendered}");
                assert!(rendered.contains("100Hz"), "{rendered}");
            } else {
                assert!(!rendered.contains("100Hz"), "{rendered}");
                let rows: Vec<String> = buffer
                    .content()
                    .chunks(width as usize)
                    .map(|row| row.iter().map(|cell| cell.symbol()).collect())
                    .collect();
                assert!(
                    rows.iter().any(|row| {
                        let tokens: Vec<&str> = row
                            .split_whitespace()
                            .filter(|token| {
                                token.chars().all(|character| character.is_ascii_digit())
                            })
                            .collect();
                        tokens == ["1", "2", "3"]
                    }),
                    "expected compact band index row:\n{rendered}"
                );
            }
        }
    }
}
