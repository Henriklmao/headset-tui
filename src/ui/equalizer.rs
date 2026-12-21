use crate::device_editor::{CustomEqEditor, DeviceEditor, ParametricEditor, ParametricField};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

fn format_eq_number(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        value.to_string()
    }
}

const EQ_BAND_PALETTE: [Color; 12] = [
    Color::Cyan,
    Color::LightGreen,
    Color::Yellow,
    Color::LightMagenta,
    Color::LightBlue,
    Color::LightCyan,
    Color::LightYellow,
    Color::Magenta,
    Color::Green,
    Color::LightRed,
    Color::Blue,
    Color::Red,
];

fn eq_band_color(index: usize) -> Color {
    EQ_BAND_PALETTE[index % EQ_BAND_PALETTE.len()]
}

fn parametric_field_color(field: ParametricField) -> Color {
    match field {
        ParametricField::Freq => Color::Cyan,
        ParametricField::Gain => Color::LightGreen,
        ParametricField::Q => Color::LightMagenta,
        ParametricField::Kind => Color::Yellow,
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
) -> (Vec<Line<'static>>, Vec<Line<'static>>) {
    let EqScale { min, max, baseline } = scale;
    let total = gains.len();
    let metrics = EqChartMetrics::new(inner_width, total, min, max, baseline);
    let mut chart_lines = Vec::with_capacity(rows);
    if total == 0 || rows == 0 {
        return (chart_lines, Vec::new());
    }

    let baseline_row = eq_value_row(baseline, min, max, rows);
    let axis_style = Style::default().fg(Color::DarkGray);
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
            let color = eq_band_color(index);
            let style = if index == selected {
                Style::default().fg(color).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(color)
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
            let color = eq_band_color(index);
            let style = if index == selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(color)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(color)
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
            let color = eq_band_color(index);
            let style = if index == selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(color)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(color)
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

pub(super) fn custom_equalizer_lines(
    inner: Rect,
    _editor: &DeviceEditor,
    custom: &CustomEqEditor,
    message: Option<&String>,
    message_lines: usize,
) -> Vec<Line<'static>> {
    let info = custom.info;
    let total = custom.bands.len();
    let selected = custom.selected().min(total.saturating_sub(1));
    let inner_width = usize::from(inner.width);
    let mut lines = Vec::new();
    let header = format!(
        "{} bands · step {} dB · range {}..{}",
        info.bands,
        format_eq_number(info.step),
        format_eq_number(info.min),
        format_eq_number(info.max)
    );
    let header = if header.chars().count() > inner_width {
        format!(
            "{} bands · {}..{} dB · step {}",
            info.bands,
            format_eq_number(info.min),
            format_eq_number(info.max),
            format_eq_number(info.step)
        )
    } else {
        header
    };
    lines.push(Line::from(Span::styled(
        header,
        Style::default().fg(Color::DarkGray),
    )));

    if total == 0 {
        lines.push(Line::from(Span::styled(
            "No equalizer bands",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        let color = eq_band_color(selected);
        let gain = custom.bands.get(selected).copied().unwrap_or(info.baseline);
        lines.push(Line::from(vec![
            Span::styled("Band ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                format!("{}/{}", selected + 1, total),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled("  ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                format!("{gain:+.1} dB"),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
        ]));
    }

    let metrics = EqChartMetrics::new(inner_width, total, info.min, info.max, info.baseline);
    let label_rows = if total == 0 { 0 } else { metrics.label_rows() };
    let fixed_lines = 2 + label_rows + 2 + message_lines;
    let chart_rows = usize::from(inner.height).saturating_sub(fixed_lines);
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
            );
            lines.extend(chart_lines);
            lines.extend(label_lines);
        } else if chart_rows >= 1 {
            let col_width = (inner_width.checked_div(total).unwrap_or(1)).clamp(1, 4);
            let mut spans = Vec::new();
            for index in 0..total {
                let color = eq_band_color(index);
                let style = if index == selected {
                    Style::default()
                        .fg(Color::Black)
                        .bg(color)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(color)
                };
                let label = center_eq_text(&(index + 1).to_string(), col_width);
                spans.push(Span::styled(label, style));
            }
            lines.push(Line::from(spans));
        }
    }

    if let Some(message) = message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(Color::Red),
        )));
    }
    lines.push(Line::from(Span::styled(
        "←/→ band • ↑/↓ gain • r/R reset",
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(Span::styled(
        "F2 apply • Esc discard",
        Style::default().fg(Color::DarkGray),
    )));
    lines
}

pub(super) fn parametric_equalizer_lines(
    inner: Rect,
    _editor: &DeviceEditor,
    param: &ParametricEditor,
    message: Option<&String>,
    message_lines: usize,
) -> Vec<Line<'static>> {
    let (min, max) = param
        .info
        .map_or((-12.0, 12.0), |info| (info.min, info.max));
    let baseline = param.info.map_or(0.0, |info| info.baseline);
    let inner_width = usize::from(inner.width);
    let total = param.bands.len();
    let selected = param.selected_band().min(total.saturating_sub(1));
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        format!(
            "{} bands · gain {}..{} dB",
            total,
            format_eq_number(min),
            format_eq_number(max)
        ),
        Style::default().fg(Color::DarkGray),
    )));

    if total == 0 {
        lines.push(Line::from(Span::styled(
            "No parametric bands",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        let metrics = EqChartMetrics::new(inner_width, total, min, max, baseline);
        // Header, field grid and footer are always visible; the chart,
        // labels and selected-band heading use the remaining rows.
        let fixed_lines = 1 + 2 + 2 + message_lines;
        let remaining = usize::from(inner.height).saturating_sub(fixed_lines);
        let chart_overhead = 1 + metrics.label_rows();
        let chart_rows = if remaining > chart_overhead {
            (remaining - chart_overhead).min(8)
        } else {
            0
        };
        let gains: Vec<f64> = param.bands.iter().map(|band| band.gain).collect();
        let freqs: Vec<u16> = param.bands.iter().map(|band| band.freq).collect();

        if chart_rows >= 3 {
            let (chart_lines, label_lines) = eq_chart_lines(
                &gains,
                Some(&freqs),
                selected,
                EqScale { min, max, baseline },
                inner_width,
                chart_rows,
            );
            lines.extend(chart_lines);
            lines.extend(label_lines);
        }

        if let Some(band) = param.bands.get(selected) {
            if remaining >= 1 {
                let color = eq_band_color(selected);
                lines.push(Line::from(vec![
                    Span::styled("Band ", Style::default().fg(Color::DarkGray)),
                    Span::styled(
                        format!("{}/{}", selected + 1, total),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(" · ", Style::default().fg(Color::DarkGray)),
                    Span::styled(band.kind.as_arg().to_string(), Style::default().fg(color)),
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
                    spans.push(parametric_field_cell(param, band, *field, widths[column]));
                }
                lines.push(Line::from(spans));
            }
        }
    }

    if let Some(message) = message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(Color::Red),
        )));
    }
    if param.is_editing() {
        lines.push(Line::from(Span::styled(
            "Numeric edit • digits . -",
            Style::default().fg(Color::DarkGray),
        )));
        lines.push(Line::from(Span::styled(
            "Enter confirm • Esc cancel input",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "↑/↓ band • ←/→ field • +/- adjust",
            Style::default().fg(Color::DarkGray),
        )));
        lines.push(Line::from(Span::styled(
            "a add • d del • F2 apply • Esc",
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines
}

fn parametric_field_cell(
    param: &ParametricEditor,
    band: &crate::equalizer::ParametricBand,
    field: ParametricField,
    width: usize,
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
        Style::default()
            .fg(Color::Black)
            .bg(parametric_field_color(field))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(parametric_field_color(field))
    };
    Span::styled(padded, style)
}
