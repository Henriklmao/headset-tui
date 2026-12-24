//! Semantic styles for the terminal UI.
//!
//! The default theme uses only terminal standard ANSI colors (no RGB
//! assumptions), so it follows the user's terminal palette and works on light
//! and dark backgrounds. Selection never relies on a specific foreground or
//! background color: `selected()` inverts and bolds the text.
//!
//! Equalizer bands use a reduced, colorblind-oriented palette based on
//! Okabe-Ito. Mapping to the closest ratatui standard colors:
//!
//! | Okabe-Ito color | Reference | Terminal color |
//! |---|---|---|
//! | sky blue | `#56B4E9` | `LightCyan` |
//! | blue | `#0072B2` | `Blue` |
//! | bluish green | `#009E73` | `Green` |
//! | yellow | `#F0E442` | `Yellow` |
//! | vermillion | `#D55E00` | `LightRed` |
//! | reddish purple | `#CC79A7` | `Magenta` |
//!
//! Okabe-Ito's orange has no clearly distinct standard terminal counterpart
//! next to yellow, so it is left out and the palette cycles every six bands.
//! Selection is never color-only: text-only cues (selected labels, headers and
//! parametric fields) use `selected()` (reverse video plus bold), while
//! equalizer chart body cells stay bold in their band color without reverse
//! video so spaces and block glyphs are not inverted. Battery rows keep their
//! text, percentage and state label.
//!
//! When `NO_COLOR` is set to a non-empty value, `Theme::from_env()` returns
//! the reset theme: every role drops its foreground and background colors and
//! keeps only its modifiers. Bold headings/keys, reversed+bold text selection
//! and bold selected equalizer bars remain, along with `DIM` on read-only
//! rows, axes and separators; muted hints and labels lose their gray color and
//! become plain text (they have no modifier cue). RGB color swatches in the
//! light color picker are also disabled under `NO_COLOR`, keeping only the
//! preview hex text, block glyphs and selection gutter/modifiers as cues.

use ratatui::style::{Color, Modifier, Style};

/// Colorblind-friendly band palette; see the module documentation.
const BAND_PALETTE: [Color; 6] = [
    Color::LightCyan,
    Color::Blue,
    Color::Green,
    Color::Yellow,
    Color::LightRed,
    Color::Magenta,
];

/// Semantic style roles shared by every TUI renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Theme {
    no_color: bool,
}

impl Theme {
    /// Build the theme from the environment (`NO_COLOR`).
    ///
    /// Any non-empty `NO_COLOR` value collapses every role to reset colors
    /// while retaining modifier-based cues.
    pub fn from_env() -> Self {
        Self::from_no_color(std::env::var_os("NO_COLOR").as_deref())
    }

    /// Resolve the `NO_COLOR` value into a theme without touching the process
    /// environment, so tests can cover unset, empty and non-empty values.
    fn from_no_color(value: Option<&std::ffi::OsStr>) -> Self {
        let no_color = value.is_some_and(|value| !value.is_empty());
        if no_color {
            Self::no_color()
        } else {
            Self::default()
        }
    }

    /// Deterministic theme with every role reduced to reset colors and
    /// modifiers, used when `NO_COLOR` is set and in tests.
    pub const fn no_color() -> Self {
        Self { no_color: true }
    }

    /// Whether explicit RGB colors are allowed (false under `NO_COLOR`).
    pub(crate) const fn colors_enabled(&self) -> bool {
        !self.no_color
    }

    fn fg(&self, color: Color) -> Style {
        if self.no_color {
            Style::default()
        } else {
            Style::default().fg(color)
        }
    }

    /// Borders and general focus accents.
    pub fn accent(&self) -> Style {
        self.fg(Color::Cyan)
    }

    /// Titles and section headings.
    pub fn heading(&self) -> Style {
        self.fg(Color::Cyan).add_modifier(Modifier::BOLD)
    }

    /// Selected rows, fields and text labels: reverse video plus bold, never
    /// a hardcoded color pair. Equalizer chart body cells do not use this, so
    /// their block glyphs are not inverted.
    pub fn selected(&self) -> Style {
        Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
    }

    /// Muted labels, hints and secondary text.
    pub fn muted(&self) -> Style {
        self.fg(Color::DarkGray)
    }

    /// Read-only rows: muted and further dimmed.
    pub fn read_only(&self) -> Style {
        self.muted().add_modifier(Modifier::DIM)
    }

    /// Error messages and failing battery states.
    pub fn error(&self) -> Style {
        self.fg(Color::Red)
    }

    /// Healthy battery states.
    pub fn success(&self) -> Style {
        self.fg(Color::Green)
    }

    /// Warnings such as low battery or the too-small terminal hint.
    pub fn warning(&self) -> Style {
        self.fg(Color::Yellow)
    }

    /// Chart axis labels and gutters.
    pub fn axis(&self) -> Style {
        self.muted().add_modifier(Modifier::DIM)
    }

    /// Equalizer band `index`; cycles through the bounded palette.
    pub fn band(&self, index: usize) -> Style {
        self.fg(BAND_PALETTE[index % BAND_PALETTE.len()])
    }

    /// Footer and action keys: accent colored and bold.
    pub fn key(&self) -> Style {
        self.fg(Color::Cyan).add_modifier(Modifier::BOLD)
    }

    /// Separators such as the footer dot: darker than muted labels.
    pub fn separator(&self) -> Style {
        self.muted().add_modifier(Modifier::DIM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_role_styles(theme: &Theme) -> Vec<Style> {
        let mut styles = vec![
            theme.accent(),
            theme.selected(),
            theme.muted(),
            theme.read_only(),
            theme.error(),
            theme.success(),
            theme.warning(),
            theme.heading(),
            theme.axis(),
            theme.key(),
            theme.separator(),
        ];
        for index in 0..BAND_PALETTE.len() {
            styles.push(theme.band(index));
        }
        styles
    }

    #[test]
    fn default_theme_roles_use_expected_modifiers_and_no_backgrounds() {
        let theme = Theme::default();

        for style in all_role_styles(&theme) {
            assert_eq!(style.bg, None, "{style:?}");
        }

        assert_eq!(theme.heading().add_modifier, Modifier::BOLD);
        assert_eq!(theme.key().add_modifier, Modifier::BOLD);
        assert_eq!(theme.key().fg, theme.accent().fg);
        assert_eq!(theme.muted().add_modifier, Modifier::empty());
        assert_eq!(theme.separator().add_modifier, Modifier::DIM);
        assert_eq!(theme.axis().add_modifier, Modifier::DIM);
        assert_eq!(theme.read_only().add_modifier, Modifier::DIM);
        assert_eq!(theme.error().add_modifier, Modifier::empty());
        assert_eq!(theme.success().add_modifier, Modifier::empty());
        assert_eq!(theme.warning().add_modifier, Modifier::empty());
        assert_eq!(theme.accent().add_modifier, Modifier::empty());
    }

    #[test]
    fn colors_enabled_tracks_no_color_state() {
        assert!(Theme::default().colors_enabled());
        assert!(Theme::from_no_color(None).colors_enabled());
        assert!(!Theme::no_color().colors_enabled());
        assert!(!Theme::from_no_color(Some(std::ffi::OsStr::new("1"))).colors_enabled());
    }

    #[test]
    fn selected_role_is_reversed_and_bold_without_colors() {
        let selected = Theme::default().selected();

        assert_eq!(selected.fg, None);
        assert_eq!(selected.bg, None);
        assert_eq!(selected.add_modifier, Modifier::REVERSED | Modifier::BOLD);
    }

    #[test]
    fn muted_and_separator_roles_are_distinct_secondary_styles() {
        let theme = Theme::default();

        assert_eq!(theme.muted().fg, theme.separator().fg);
        assert_ne!(theme.muted(), theme.separator());
        assert_eq!(theme.separator().add_modifier, Modifier::DIM);
    }

    #[test]
    fn status_roles_are_distinct() {
        let theme = Theme::default();

        assert_ne!(theme.error().fg, theme.success().fg);
        assert_ne!(theme.error().fg, theme.warning().fg);
        assert_ne!(theme.success().fg, theme.warning().fg);
    }

    #[test]
    fn band_palette_is_bounded_distinct_and_standard_ansi() {
        let theme = Theme::default();
        assert!(
            (3..=7).contains(&BAND_PALETTE.len()),
            "expected a reduced palette, got {}",
            BAND_PALETTE.len()
        );

        let mut seen = Vec::new();
        for index in 0..BAND_PALETTE.len() {
            let style = theme.band(index);
            assert_eq!(style.bg, None, "band {index}");
            let fg = style.fg.expect("band color");
            assert!(
                is_standard_color(fg),
                "band {index} must use a terminal standard color, got {fg:?}"
            );
            assert!(!seen.contains(&fg), "duplicate band color {fg:?}");
            seen.push(fg);
        }

        assert_eq!(theme.band(0), theme.band(BAND_PALETTE.len()));
        assert_eq!(theme.band(1), theme.band(BAND_PALETTE.len() + 1));
    }

    #[test]
    fn band_palette_avoids_red_green_and_similar_bright_pairing() {
        // Okabe-Ito pairs bluish green with vermillion/orange instead of
        // relying on a plain red/green contrast, and avoids adjacent
        // standard/bright variants of the same hue.
        assert!(!BAND_PALETTE.contains(&Color::Red));
        assert!(!BAND_PALETTE.contains(&Color::LightGreen));
        for (normal, bright) in [
            (Color::Cyan, Color::LightCyan),
            (Color::Blue, Color::LightBlue),
            (Color::Magenta, Color::LightMagenta),
            (Color::Yellow, Color::LightYellow),
            (Color::Red, Color::LightRed),
            (Color::Green, Color::LightGreen),
        ] {
            assert!(
                !(BAND_PALETTE.contains(&normal) && BAND_PALETTE.contains(&bright)),
                "palette contains near-duplicate pair {normal:?}/{bright:?}"
            );
        }
    }

    #[test]
    fn from_no_color_only_disables_colors_for_non_empty_values() {
        use std::ffi::OsStr;

        assert_eq!(Theme::from_no_color(None), Theme::default());
        assert_eq!(Theme::from_no_color(Some(OsStr::new(""))), Theme::default());
        assert_eq!(
            Theme::from_no_color(Some(OsStr::new("1"))),
            Theme::no_color()
        );
        assert_eq!(
            Theme::from_no_color(Some(OsStr::new("0"))),
            Theme::no_color()
        );

        assert!(Theme::from_no_color(None).accent().fg.is_some());
        assert!(
            Theme::from_no_color(Some(OsStr::new("")))
                .accent()
                .fg
                .is_some()
        );
        assert!(
            Theme::from_no_color(Some(OsStr::new("1")))
                .accent()
                .fg
                .is_none()
        );
    }

    #[test]
    fn no_color_theme_drops_all_colors_and_keeps_modifiers() {
        let default = Theme::default();
        let no_color = Theme::no_color();

        let default_roles = [
            default.accent(),
            default.selected(),
            default.muted(),
            default.read_only(),
            default.error(),
            default.success(),
            default.warning(),
            default.heading(),
            default.axis(),
            default.key(),
            default.separator(),
        ];
        let no_color_roles = [
            no_color.accent(),
            no_color.selected(),
            no_color.muted(),
            no_color.read_only(),
            no_color.error(),
            no_color.success(),
            no_color.warning(),
            no_color.heading(),
            no_color.axis(),
            no_color.key(),
            no_color.separator(),
        ];

        for (default_role, reset_role) in default_roles.iter().zip(no_color_roles.iter()) {
            assert_eq!(reset_role.fg, None, "{reset_role:?}");
            assert_eq!(reset_role.bg, None, "{reset_role:?}");
            assert_eq!(
                reset_role.add_modifier, default_role.add_modifier,
                "modifiers must be retained"
            );
        }

        for index in 0..BAND_PALETTE.len() {
            let band = no_color.band(index);
            assert_eq!(band.fg, None);
            assert_eq!(band.bg, None);
            assert_eq!(band.add_modifier, Modifier::empty());
        }

        assert_eq!(
            no_color.selected().add_modifier,
            Modifier::REVERSED | Modifier::BOLD
        );
        assert_eq!(no_color.heading().add_modifier, Modifier::BOLD);
        assert_eq!(no_color.key().add_modifier, Modifier::BOLD);
        assert_eq!(no_color.separator().add_modifier, Modifier::DIM);
        assert_eq!(no_color.axis().add_modifier, Modifier::DIM);
        assert_eq!(no_color.read_only().add_modifier, Modifier::DIM);
    }

    fn is_standard_color(color: Color) -> bool {
        matches!(
            color,
            Color::Reset
                | Color::Black
                | Color::Red
                | Color::Green
                | Color::Yellow
                | Color::Blue
                | Color::Magenta
                | Color::Cyan
                | Color::Gray
                | Color::DarkGray
                | Color::LightRed
                | Color::LightGreen
                | Color::LightYellow
                | Color::LightBlue
                | Color::LightMagenta
                | Color::LightCyan
                | Color::White
        )
    }
}
