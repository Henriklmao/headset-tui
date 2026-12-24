use super::modal::wrap_message;
use crate::app::UiState;
use crate::config::{KeyConfig, format_presets};
use crate::headset::SIDETONE_MAX;
use crate::keybinding::{KeyBinding, SpecialKey};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::Theme;

/// Maximum number of footer rows the main layout reserves.
pub(super) const MAX_FOOTER_LINES: usize = 4;

/// Footer layout switches to the full three-row layout around this width.
///
/// The footer area loses one column on each side to the screen margin, so
/// 108 columns here correspond to a terminal about 110 columns wide.
const WIDE_MIN_WIDTH: usize = 108;

const HEADING_WIDTH: usize = 11;

/// Priority/group of a footer action.
///
/// Trimming drops groups from the highest variant value down: extra groups
/// first, core help/quit last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FooterGroup {
    Core,
    Primary,
    Secondary,
    Extra,
}

/// A single action with its compact key pair and readable label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FooterAction {
    /// Compact key pair such as `←/A`, or `F` when there is no fixed arrow.
    pub(super) keys: String,
    /// Readable action label such as `-1`, `full` or `help`.
    pub(super) label: &'static str,
    /// Trimming priority for height-constrained layouts.
    pub(super) group: FooterGroup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FooterSpanKind {
    Key,
    Label,
    Separator,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FooterSpan {
    pub(super) text: String,
    pub(super) kind: FooterSpanKind,
}

impl FooterSpan {
    fn new(text: impl Into<String>, kind: FooterSpanKind) -> Self {
        Self {
            text: text.into(),
            kind,
        }
    }

    fn width(&self) -> usize {
        self.text.chars().count()
    }
}

/// Styled footer content. Kept separate from ratatui types so the semantic
/// theme can map key/label/separator roles without rewriting the builder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct FooterLine {
    pub(super) spans: Vec<FooterSpan>,
}

impl FooterLine {
    fn from_spans(spans: Vec<FooterSpan>) -> Self {
        Self { spans }
    }

    pub(super) fn width(&self) -> usize {
        self.spans.iter().map(FooterSpan::width).sum()
    }

    #[cfg(test)]
    pub(super) fn text(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
    }

    fn to_line(&self, theme: &Theme) -> Line<'static> {
        Line::from(
            self.spans
                .iter()
                .map(|span| {
                    let style = match span.kind {
                        FooterSpanKind::Key => theme.key(),
                        FooterSpanKind::Label => theme.muted(),
                        FooterSpanKind::Separator => theme.separator(),
                    };
                    Span::styled(span.text.clone(), style)
                })
                .collect::<Vec<_>>(),
        )
    }
}

#[derive(Debug, Clone)]
struct FooterActions {
    sidetone: Vec<FooterAction>,
    app: Vec<FooterAction>,
    preset_values: String,
}

impl FooterActions {
    fn collect(state: &UiState, keys: &KeyConfig) -> Self {
        let presets = state.presets.map(|value| value.min(SIDETONE_MAX));
        Self {
            sidetone: vec![
                action_with_arrow(
                    "↓",
                    KeyBinding::Special(SpecialKey::Down),
                    keys.dec10,
                    "-10",
                    FooterGroup::Secondary,
                ),
                action_with_arrow(
                    "←",
                    KeyBinding::Special(SpecialKey::Left),
                    keys.dec1,
                    "-1",
                    FooterGroup::Primary,
                ),
                action_with_arrow(
                    "→",
                    KeyBinding::Special(SpecialKey::Right),
                    keys.inc1,
                    "+1",
                    FooterGroup::Primary,
                ),
                action_with_arrow(
                    "↑",
                    KeyBinding::Special(SpecialKey::Up),
                    keys.inc10,
                    "+10",
                    FooterGroup::Secondary,
                ),
                action(keys.full, "full", FooterGroup::Secondary),
                action(keys.none, "none", FooterGroup::Secondary),
            ],
            app: vec![
                action(keys.verbose, "verbose", FooterGroup::Extra),
                action(keys.config, "config", FooterGroup::Primary),
                action(keys.device, "device", FooterGroup::Primary),
                action(keys.device_select, "headset", FooterGroup::Extra),
                action(keys.help, "help", FooterGroup::Core),
                action(keys.quit, "quit", FooterGroup::Core),
            ],
            preset_values: format_presets(&presets),
        }
    }

    fn core_app(&self) -> Vec<&FooterAction> {
        self.app
            .iter()
            .filter(|action| matches!(action.group, FooterGroup::Core | FooterGroup::Primary))
            .collect()
    }

    fn help_quit(&self) -> Vec<&FooterAction> {
        self.app
            .iter()
            .filter(|action| action.group == FooterGroup::Core)
            .collect()
    }

    fn primary_actions(&self) -> Vec<&FooterAction> {
        let mut actions = Vec::new();
        for action in self
            .sidetone
            .iter()
            .chain(self.app.iter())
            .filter(|action| action.group == FooterGroup::Primary)
        {
            actions.push(action);
        }
        actions
    }

    fn secondary_actions(&self) -> Vec<&FooterAction> {
        self.sidetone
            .iter()
            .filter(|action| action.group == FooterGroup::Secondary)
            .collect()
    }
}

fn key_label(binding: KeyBinding) -> String {
    binding.to_string().to_uppercase()
}

fn action_with_arrow(
    arrow: &str,
    arrow_binding: KeyBinding,
    configured: KeyBinding,
    label: &'static str,
    group: FooterGroup,
) -> FooterAction {
    let arrow = arrow.to_string();
    let configured = configured.normalised();
    let configured_label = key_label(configured);
    let keys = if configured == arrow_binding.normalised() || configured_label == arrow {
        arrow
    } else {
        format!("{arrow}/{configured_label}")
    };
    FooterAction { keys, label, group }
}

fn action(binding: KeyBinding, label: &'static str, group: FooterGroup) -> FooterAction {
    FooterAction {
        keys: key_label(binding),
        label,
        group,
    }
}

fn action_spans(action: &FooterAction) -> Vec<FooterSpan> {
    vec![
        FooterSpan::new(action.keys.clone(), FooterSpanKind::Key),
        FooterSpan::new(format!(" {}", action.label), FooterSpanKind::Label),
    ]
}

fn separator_span(separator: &str) -> FooterSpan {
    FooterSpan::new(separator, FooterSpanKind::Separator)
}

fn line_from_actions(actions: &[&FooterAction], separator: &str) -> FooterLine {
    let mut spans = Vec::new();
    for (index, action) in actions.iter().enumerate() {
        if index > 0 {
            spans.push(separator_span(separator));
        }
        spans.extend(action_spans(action));
    }
    FooterLine::from_spans(spans)
}

fn sidetone_line(actions: &FooterActions, separator: &str) -> FooterLine {
    let actions: Vec<&FooterAction> = actions.sidetone.iter().collect();
    let mut spans = vec![FooterSpan::new(
        format!("{:<width$}", "Sidetone", width = HEADING_WIDTH),
        FooterSpanKind::Label,
    )];
    for (index, action) in actions.iter().enumerate() {
        if index > 0 {
            spans.push(separator_span(separator));
        }
        spans.extend(action_spans(action));
    }
    FooterLine::from_spans(spans)
}

fn presets_line(actions: &FooterActions) -> FooterLine {
    FooterLine::from_spans(vec![
        FooterSpan::new(
            format!("{:<width$}", "Presets", width = HEADING_WIDTH),
            FooterSpanKind::Label,
        ),
        FooterSpan::new("1-5:", FooterSpanKind::Key),
        FooterSpan::new(format!(" {}", actions.preset_values), FooterSpanKind::Label),
    ])
}

fn wide_lines(actions: &FooterActions) -> Vec<FooterLine> {
    let app: Vec<&FooterAction> = actions.app.iter().collect();
    vec![
        sidetone_line(actions, " · "),
        presets_line(actions),
        line_from_actions(&app, " · "),
    ]
}

fn medium_lines(actions: &FooterActions) -> Vec<FooterLine> {
    let app = actions.core_app();
    vec![
        sidetone_line(actions, " · "),
        line_from_actions(&app, " · "),
    ]
}

fn narrow_lines(actions: &FooterActions) -> Vec<FooterLine> {
    let sidetone: Vec<&FooterAction> = actions.sidetone.iter().take(4).collect();
    let help_quit = actions.help_quit();
    vec![
        line_from_actions(&sidetone, "  "),
        line_from_actions(&help_quit, "  "),
    ]
}

fn pack_actions(actions: &[&FooterAction], separator: &str, width: usize) -> Vec<FooterLine> {
    let mut lines: Vec<FooterLine> = Vec::new();
    let mut current: Option<FooterLine> = None;

    for action in actions {
        let next = line_from_actions(std::slice::from_ref(action), separator);
        let next_width = next.width();

        if let Some(line) = current.as_mut() {
            let separator_width = separator.chars().count();
            if line.width() + separator_width + next_width <= width {
                line.spans.push(separator_span(separator));
                line.spans.extend(next.spans);
                continue;
            }
            lines.push(current.take().expect("line is present"));
        }

        current = Some(if next_width <= width {
            next
        } else {
            truncate_line(next, width)
        });
    }

    if let Some(line) = current {
        lines.push(line);
    }

    lines
}

fn truncate_line(mut line: FooterLine, width: usize) -> FooterLine {
    let mut remaining = width;
    line.spans.retain_mut(|span| {
        if remaining == 0 {
            return false;
        }
        let span_width = span.width();
        if span_width > remaining {
            span.text = span.text.chars().take(remaining).collect();
            remaining = 0;
            true
        } else {
            remaining -= span_width;
            true
        }
    });
    line
}

fn fits(lines: &[FooterLine], width: usize) -> bool {
    lines.iter().all(|line| line.width() <= width)
}

fn compact_height_lines(actions: &FooterActions, width: usize) -> Vec<FooterLine> {
    // When height leaves room for only one row, keep the highest-priority
    // actions that fit: help/quit first, then primary, then secondary.
    let mut selected: Vec<&FooterAction> = actions.help_quit();
    let current = line_from_actions(&selected, "  ");
    if current.width() > width {
        return vec![truncate_line(current, width)];
    }

    for action in actions
        .primary_actions()
        .into_iter()
        .chain(actions.secondary_actions())
    {
        let mut candidate = selected.clone();
        candidate.push(action);
        if line_from_actions(&candidate, "  ").width() <= width {
            selected.push(action);
        } else {
            break;
        }
    }

    // Display selected actions in their canonical visual order (sidetone
    // first, then app actions) rather than priority order.
    let ordered: Vec<&FooterAction> = actions
        .sidetone
        .iter()
        .chain(actions.app.iter())
        .filter(|action| selected.contains(action))
        .collect();
    let line = line_from_actions(&ordered, "  ");
    if line.width() <= width {
        vec![line]
    } else {
        vec![current]
    }
}

/// Build the footer rows for `width` and at most `max_lines` rows.
///
/// Width picks the stage (wide, medium, narrow, very narrow). Height limits
/// the row count, dropping presets, verbose/headset and lower-priority groups
/// before help/quit.
pub(super) fn build_footer_lines(
    state: &UiState,
    keys: &KeyConfig,
    width: usize,
    max_lines: usize,
) -> Vec<FooterLine> {
    if max_lines == 0 || width == 0 {
        return Vec::new();
    }

    let actions = FooterActions::collect(state, keys);

    let wide = wide_lines(&actions);
    let medium = medium_lines(&actions);
    let narrow = narrow_lines(&actions);
    let very_narrow = pack_actions(&actions.help_quit(), "  ", width);

    let medium_fits = fits(&medium, width);
    let mut lines = if width >= WIDE_MIN_WIDTH && fits(&wide, width) {
        wide
    } else if medium_fits {
        medium.clone()
    } else if fits(&narrow, width) {
        narrow
    } else {
        very_narrow
    };

    if lines.len() <= max_lines {
        return lines;
    }

    // First height trimming step: drop presets and verbose/headset, keeping
    // the remaining core actions on two rows.
    if max_lines >= 2 && medium_fits {
        lines = medium;
    }
    if lines.len() <= max_lines {
        return lines;
    }

    if max_lines == 1 {
        lines = compact_height_lines(&actions, width);
    }

    lines.into_iter().take(max_lines).collect()
}

/// One prioritized dynamic footer hint used while a modal or popup is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FooterHint {
    pub(super) text: String,
    pub(super) essential: bool,
}

impl FooterHint {
    pub(super) fn essential(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            essential: true,
        }
    }

    pub(super) fn optional(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            essential: false,
        }
    }
}

impl FooterLine {
    fn from_muted_text(text: String) -> Self {
        Self::from_spans(vec![FooterSpan::new(text, FooterSpanKind::Label)])
    }
}

fn pack_footer_hints(
    hints: &[&FooterHint],
    width: usize,
    max_lines: usize,
) -> Option<Vec<FooterLine>> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for hint in hints {
        let wrapped: Vec<String> = wrap_message(hint.text.trim(), width)
            .into_iter()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect();
        if wrapped.is_empty() {
            continue;
        }
        if wrapped.len() == 1 {
            let text = &wrapped[0];
            if current.is_empty() {
                current.push_str(text);
            } else {
                let candidate = format!("{current} • {text}");
                if candidate.chars().count() <= width {
                    current = candidate;
                } else {
                    lines.push(std::mem::take(&mut current));
                    current.push_str(text);
                }
            }
            continue;
        }

        // A hint longer than a row wraps via word wrapping on its own clean
        // rows; no separator is inserted inside it, and its final row stays
        // open for a following hint.
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        let last_index = wrapped.len() - 1;
        for (index, line) in wrapped.into_iter().enumerate() {
            if index == last_index {
                current = line;
            } else {
                lines.push(line);
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.len() > max_lines {
        return None;
    }
    Some(lines.into_iter().map(FooterLine::from_muted_text).collect())
}

/// Build centered dynamic footer rows from prioritized hints within
/// `max_lines` rows and `width` columns.
///
/// All hints are rendered in order when they fit. Otherwise optional hints are
/// dropped from the end first so essential Enter/Esc-style hints stay visible.
pub(super) fn build_dynamic_footer_lines(
    hints: &[FooterHint],
    width: usize,
    max_lines: usize,
) -> Vec<FooterLine> {
    if width == 0 || max_lines == 0 || hints.is_empty() {
        return Vec::new();
    }

    let mut selected: Vec<&FooterHint> = hints.iter().collect();
    loop {
        if let Some(lines) = pack_footer_hints(&selected, width, max_lines) {
            return lines;
        }
        if let Some(position) = selected.iter().rposition(|hint| !hint.essential) {
            selected.remove(position);
            continue;
        }
        let mut lines = pack_footer_hints(&selected, width, usize::MAX).unwrap_or_default();
        lines.truncate(max_lines);
        return lines;
    }
}

/// Draw the precomputed footer rows centered below the main screen.
pub(super) fn draw_footer(f: &mut Frame, area: Rect, lines: &[FooterLine], theme: &Theme) {
    let text: Vec<Line> = lines.iter().map(|line| line.to_line(theme)).collect();
    let footer = Paragraph::new(text).alignment(Alignment::Center);
    f.render_widget(footer, area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{
        HEIGHT, WIDE_WIDTH, assert_cell_style, buffer_to_string, ch, custom_keys, render,
        render_buffer, state, theme,
    };

    const WIDE: usize = WIDE_WIDTH as usize;

    fn line_texts(lines: &[FooterLine]) -> Vec<String> {
        lines.iter().map(FooterLine::text).collect()
    }

    fn footer_lines_at(state: &UiState, keys: &KeyConfig, width: usize) -> Vec<FooterLine> {
        build_footer_lines(state, keys, width, MAX_FOOTER_LINES)
    }

    fn all_actions(state: &UiState, keys: &KeyConfig) -> Vec<FooterAction> {
        let actions = FooterActions::collect(state, keys);
        actions.sidetone.into_iter().chain(actions.app).collect()
    }

    fn assert_unique_action_tokens(actions: &[FooterAction]) {
        for action in actions {
            let tokens: Vec<&str> = action.keys.split('/').collect();
            let mut deduped = tokens.clone();
            deduped.sort_unstable();
            deduped.dedup();
            assert_eq!(
                tokens.len(),
                deduped.len(),
                "duplicate key token in action {:?}",
                action
            );
            assert_eq!(
                action.keys.matches(action.label).count(),
                0,
                "label repeated in keys: {action:?}"
            );
        }
    }

    #[test]
    fn wide_footer_groups_actions_with_compact_key_pairs() {
        let lines = line_texts(&footer_lines_at(&state(), &KeyConfig::default(), WIDE));
        let rendered = lines.join("\n");

        for expected in [
            "Sidetone   ↓/S -10 · ←/A -1 · →/D +1 · ↑/W +10 · F full · E none",
            "Presets    1-5: 0,32,64,96,128",
            "V verbose · C config · M device · P headset · ? help · Q quit",
        ] {
            assert!(
                rendered.contains(expected),
                "{expected:?} missing:\n{rendered}"
            );
        }

        // The old key-source split (WASD row plus fixed-arrow row) is gone.
        for stale in [
            "[A] Dec-1",
            "[S] Dec-10",
            "Dec-1",
            "Dec-10",
            "←/h/-",
            "→/l/+",
            "[P] Select headset",
        ] {
            assert!(
                !rendered.contains(stale),
                "{stale:?} should be gone:\n{rendered}"
            );
        }

        let order = ["↓/S -10", "←/A -1", "→/D +1", "↑/W +10", "F full", "E none"];
        let mut previous = 0;
        for token in order {
            let position = rendered.find(token).expect("token present");
            assert!(
                position >= previous,
                "{token:?} out of order in:\n{rendered}"
            );
            previous = position;
        }
        assert_unique_action_tokens(&all_actions(&state(), &KeyConfig::default()));
    }

    #[test]
    fn footer_deduplicates_fixed_synonyms_and_configured_keys() {
        let keys = KeyConfig {
            dec10: ch('j'),
            ..KeyConfig::default()
        };
        let state = state();
        let actions = all_actions(&state, &keys);
        assert_unique_action_tokens(&actions);
        assert!(
            actions
                .iter()
                .any(|action| action.keys == "↓/J" && action.label == "-10"),
            "{actions:?}"
        );

        let rendered = line_texts(&footer_lines_at(&state, &keys, WIDE)).join("\n");
        assert!(rendered.contains("↓/J -10"), "{rendered}");
        assert!(!rendered.contains("↓/J/J"), "{rendered}");

        // Binding directly to the fixed arrow shows the arrow once.
        let arrow_keys = KeyConfig {
            dec1: KeyBinding::Special(SpecialKey::Left),
            ..KeyConfig::default()
        };
        let actions = all_actions(&state, &arrow_keys);
        assert_unique_action_tokens(&actions);
        let rendered = line_texts(&footer_lines_at(&state, &arrow_keys, WIDE)).join("\n");
        assert!(rendered.contains("Sidetone   ↓/S -10 · ← -1"), "{rendered}");
        assert!(!rendered.contains("←/←"), "{rendered}");
        assert!(!rendered.contains("←/LEFT"), "{rendered}");
    }

    #[test]
    fn footer_follows_rebound_keys_and_uppercases_them() {
        let mut keys = custom_keys();
        keys.dec1 = ch('z');
        let state = state();
        let rendered = line_texts(&footer_lines_at(&state, &keys, WIDE)).join("\n");

        for expected in [
            "↓/K -10",
            "←/Z -1",
            "→/L +1",
            "↑/I +10",
            "O full",
            "U none",
            "H verbose",
            "Y config",
            "M device",
            "S headset",
            "? help",
            "X quit",
        ] {
            assert!(
                rendered.contains(expected),
                "{expected:?} missing:\n{rendered}"
            );
        }

        for stale in ["←/A", "↓/S", "→/D", "↑/W", "Q quit"] {
            assert!(!rendered.contains(stale), "{stale:?} should be gone");
        }
        assert_unique_action_tokens(&all_actions(&state, &keys));
    }

    #[test]
    fn footer_shows_a_rebound_help_key_and_select_key() {
        let keys = KeyConfig {
            help: ch('g'),
            device_select: ch('s'),
            ..KeyConfig::default()
        };
        let rendered = render(&state(), &keys);

        assert!(rendered.contains("G help"), "{rendered}");
        assert!(rendered.contains("S headset"), "{rendered}");
        assert!(!rendered.contains("? help"), "{rendered}");
        assert!(!rendered.contains("P headset"), "{rendered}");
    }

    #[test]
    fn footer_presets_follow_config_and_clamp_to_max() {
        let mut state = state();
        state.presets = [200, 129, 128, 0, 255];
        let lines = line_texts(&footer_lines_at(&state, &KeyConfig::default(), WIDE)).join("\n");

        assert!(
            lines.contains("Presets    1-5: 128,128,128,0,128"),
            "{lines}"
        );
    }

    #[test]
    fn footer_stages_trim_by_width_and_keep_every_line_within_bounds() {
        let state = state();
        let keys = KeyConfig::default();
        let mut observed: Vec<(usize, Vec<String>)> = Vec::new();

        for width in [40, 60, 80, 100, 200] {
            let lines = footer_lines_at(&state, &keys, width);
            let texts = line_texts(&lines);
            assert!(!texts.is_empty(), "width {width}");
            for (line, text) in lines.iter().zip(&texts) {
                assert!(
                    line.width() <= width,
                    "width {width}: line {text:?} is {} columns",
                    line.width()
                );
                assert_eq!(
                    line.width(),
                    text.chars().count(),
                    "width {width}: {text:?}"
                );
            }
            observed.push((width, texts));
            assert_unique_action_tokens(&all_actions(&state, &keys));
        }

        let narrow_40 = observed[0].1.join("\n");
        let narrow_60 = observed[1].1.join("\n");
        let medium_80 = observed[2].1.join("\n");
        let medium_100 = observed[3].1.join("\n");
        let wide_200 = observed[4].1.join("\n");

        for narrow in [&narrow_40, &narrow_60] {
            assert!(
                narrow.contains("↓/S -10  ←/A -1  →/D +1  ↑/W +10"),
                "{narrow}"
            );
            assert!(narrow.contains("? help  Q quit"), "{narrow}");
            for dropped in [
                "Presets", "verbose", "headset", "full", "none", "config", "device",
            ] {
                assert!(
                    !narrow.contains(dropped),
                    "{dropped:?} should be trimmed:\n{narrow}"
                );
            }
        }

        for medium in [&medium_80, &medium_100] {
            assert!(medium.contains("Sidetone   ↓/S -10"), "{medium}");
            assert!(medium.contains("F full"), "{medium}");
            assert!(medium.contains("E none"), "{medium}");
            assert!(
                medium.contains("C config · M device · ? help · Q quit"),
                "{medium}"
            );
            for dropped in ["Presets", "verbose", "headset"] {
                assert!(
                    !medium.contains(dropped),
                    "{dropped:?} should be trimmed:\n{medium}"
                );
            }
        }

        assert!(
            wide_200.contains("Presets    1-5: 0,32,64,96,128"),
            "{wide_200}"
        );
        assert!(wide_200.contains("V verbose"), "{wide_200}");
        assert!(wide_200.contains("P headset"), "{wide_200}");
        assert_eq!(observed[4].1.len(), 3);
    }

    #[test]
    fn footer_falls_back_to_help_and_quit_when_very_narrow() {
        for width in [32, 24, 14] {
            let lines = footer_lines_at(&state(), &KeyConfig::default(), width);
            let texts = line_texts(&lines);
            assert!(!texts.is_empty(), "width {width}");
            for line in &lines {
                assert!(line.width() <= width, "width {width}: {:?}", line.text());
            }
            let joined = texts.join("\n");
            assert!(joined.contains("? help"), "width {width}: {joined}");
            assert!(joined.contains("Q quit"), "width {width}: {joined}");
            assert!(!joined.contains("Sidetone"), "width {width}: {joined}");
        }

        let narrow = line_texts(&footer_lines_at(&state(), &KeyConfig::default(), 14)).join("\n");
        assert_eq!(narrow, "? help  Q quit");
    }

    #[test]
    fn footer_renders_without_clipping_at_each_width() {
        for width in [40, 60, 80, 100, 200] {
            let buffer = render_buffer(&state(), &KeyConfig::default(), width, HEIGHT);
            let rendered = buffer_to_string(&buffer);
            let footer_width = usize::from(width) - 2;
            let lines = footer_lines_at(&state(), &KeyConfig::default(), footer_width);

            for line in &lines {
                let text = line.text();
                assert!(
                    rendered.contains(&text),
                    "width {width}: footer line {text:?} clipped from:\n{rendered}"
                );
            }
        }
    }

    #[test]
    fn footer_height_limit_drops_secondary_groups_first() {
        let state = state();
        let keys = KeyConfig::default();

        let two = line_texts(&build_footer_lines(&state, &keys, WIDE, 2)).join("\n");
        assert!(two.contains("Sidetone   ↓/S -10"), "{two}");
        assert!(
            two.contains("C config · M device · ? help · Q quit"),
            "{two}"
        );
        for dropped in ["Presets", "verbose", "headset"] {
            assert!(
                !two.contains(dropped),
                "{dropped:?} should be dropped:\n{two}"
            );
        }

        let one = line_texts(&build_footer_lines(&state, &keys, WIDE, 1));
        assert_eq!(one.len(), 1);
        assert!(one[0].contains("? help"), "{one:?}");
        assert!(one[0].contains("Q quit"), "{one:?}");
        assert!(one[0].contains("←/A -1"), "{one:?}");

        let very_narrow_one = line_texts(&build_footer_lines(&state, &keys, 14, 1));
        assert_eq!(very_narrow_one, vec!["? help  Q quit".to_string()]);
    }

    #[test]
    fn footer_styles_use_semantic_theme_roles() {
        let lines = footer_lines_at(&state(), &KeyConfig::default(), WIDE);
        let line = &lines[0];
        let separator_span = line
            .spans
            .iter()
            .find(|span| span.kind == FooterSpanKind::Separator)
            .expect("separator span");

        let theme = theme();
        assert_eq!(separator_span.text, " · ");
        assert_ne!(theme.muted(), theme.separator());
        assert_eq!(theme.key().fg, theme.accent().fg);
        assert!(
            theme
                .key()
                .add_modifier
                .contains(ratatui::style::Modifier::BOLD)
        );

        let buffer = render_buffer(&state(), &KeyConfig::default(), WIDE_WIDTH, HEIGHT);
        assert_cell_style(&buffer, "↓/S", theme.key());
        assert_cell_style(&buffer, "Sidetone   ↓/S", theme.muted());
        assert_cell_style(&buffer, "·", theme.separator());
    }
    #[test]
    fn dynamic_footer_packs_hints_and_keeps_essential_ones() {
        let hints = vec![
            FooterHint::essential("Enter/Space: choose light color"),
            FooterHint::optional("↑/↓/Tab select"),
            FooterHint::optional("PgUp/PgDn page"),
            FooterHint::essential("Esc close"),
        ];
        let lines = build_dynamic_footer_lines(&hints, 38, 2);
        let texts: Vec<String> = lines.iter().map(FooterLine::text).collect();
        for line in &lines {
            assert!(line.width() <= 38, "{line:?}");
        }
        let joined = texts.join(" ");
        assert!(
            joined.contains("Enter/Space: choose light color"),
            "{texts:?}"
        );
        assert!(joined.contains("Esc close"), "{texts:?}");
        assert!(texts.len() <= 2, "{texts:?}");

        let optional_only = vec![
            FooterHint::essential("Enter apply"),
            FooterHint::essential("Esc cancel"),
            FooterHint::optional("a long optional detail that would not fit beside the essentials"),
        ];
        let lines = build_dynamic_footer_lines(&optional_only, 30, 1);
        let joined: String = lines.iter().map(FooterLine::text).collect();
        assert!(joined.contains("Enter apply"), "{joined}");
        assert!(joined.contains("Esc cancel"), "{joined}");
        assert!(!joined.contains("optional"), "{joined}");
        assert!(lines.iter().all(|line| line.width() <= 30));
    }

    #[test]
    fn dynamic_footer_wraps_long_hints_without_mid_hint_bullets() {
        let long =
            "headsetcontrol failed to write the requested setting because the device disconnected";
        let hints = vec![FooterHint::essential(long)];
        let lines = build_dynamic_footer_lines(&hints, 24, 10);
        let texts: Vec<String> = lines.iter().map(FooterLine::text).collect();
        assert!(texts.len() > 1, "{texts:?}");
        assert!(
            texts.iter().all(|line| !line.contains('•')),
            "a single wrapped hint must not contain separators: {texts:?}"
        );
        assert!(
            texts
                .iter()
                .all(|line| line.chars().count() <= 24 && !line.starts_with('•')),
            "{texts:?}"
        );
        assert_eq!(texts.join(" "), long, "word breaks should be preserved");
    }

    #[test]
    fn dynamic_footer_preserves_essentials_at_40_column_widths() {
        let hints = vec![
            FooterHint::essential("Enter/Space: choose light color"),
            FooterHint::optional("↑/↓/Tab select"),
            FooterHint::optional("PgUp/PgDn page"),
            FooterHint::essential("Esc close"),
        ];
        for max_lines in [3usize, 4] {
            let lines = build_dynamic_footer_lines(&hints, 38, max_lines);
            let texts: Vec<String> = lines.iter().map(FooterLine::text).collect();
            let joined = texts.join(" ");
            assert!(texts.len() <= max_lines, "{texts:?}");
            assert!(
                joined.contains("Enter/Space: choose light color"),
                "{texts:?}"
            );
            assert!(joined.contains("Esc close"), "{texts:?}");
            assert!(
                texts.iter().all(|line| line.chars().count() <= 38
                    && !line.starts_with('•')
                    && !line.ends_with('•')),
                "{texts:?}"
            );
        }
    }

    #[test]
    fn dynamic_footer_places_bullets_only_between_hints_on_same_line() {
        let hints = vec![
            FooterHint::essential("Enter confirm"),
            FooterHint::optional("F2 save"),
            FooterHint::essential("Esc cancel"),
        ];
        let lines = build_dynamic_footer_lines(&hints, 20, 2);
        let texts: Vec<String> = lines.iter().map(FooterLine::text).collect();
        assert_eq!(texts, vec!["Enter confirm", "F2 save • Esc cancel"]);

        let lines = build_dynamic_footer_lines(&hints, 16, 3);
        let texts: Vec<String> = lines.iter().map(FooterLine::text).collect();
        assert_eq!(texts, vec!["Enter confirm", "F2 save", "Esc cancel"]);
        assert!(
            texts
                .iter()
                .all(|line| !line.starts_with('•') && !line.ends_with('•'))
        );

        let mixed = vec![
            FooterHint::essential("Enter apply"),
            FooterHint::optional("a long optional hint that wraps after the first row"),
        ];
        let lines = build_dynamic_footer_lines(&mixed, 20, 10);
        let texts: Vec<String> = lines.iter().map(FooterLine::text).collect();
        assert_eq!(texts.first().map(String::as_str), Some("Enter apply"));
        assert!(
            texts
                .iter()
                .all(|line| !line.starts_with('•') && !line.ends_with('•')),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|line| line.contains("long optional")),
            "{texts:?}"
        );
    }
}
