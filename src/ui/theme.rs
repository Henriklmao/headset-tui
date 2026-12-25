use ratatui::style::{Color, Modifier, Style};

// Okabe-Ito band palette mapped to ANSI colors; cycles every six bands.
const BAND_PALETTE: [Color; 6] = [
    Color::LightCyan,
    Color::Blue,
    Color::Green,
    Color::Yellow,
    Color::LightRed,
    Color::Magenta,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Theme {
    no_color: bool,
}

impl Theme {
    pub fn from_env() -> Self {
        Self::from_no_color(std::env::var_os("NO_COLOR").as_deref())
    }
    fn from_no_color(value: Option<&std::ffi::OsStr>) -> Self {
        let no_color = value.is_some_and(|value| !value.is_empty());
        if no_color {
            Self::no_color()
        } else {
            Self::default()
        }
    }
    pub const fn no_color() -> Self {
        Self { no_color: true }
    }
    pub(crate) const fn colors_enabled(&self) -> bool {
        !self.no_color
    }
    pub fn selected(&self) -> Style {
        Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
    }
    fn fg(&self, color: Color) -> Style {
        if self.no_color {
            Style::default()
        } else {
            Style::default().fg(color)
        }
    }
    pub fn band(&self, index: usize) -> Style {
        self.fg(BAND_PALETTE[index % BAND_PALETTE.len()])
    }
}

#[rustfmt::skip]
macro_rules! fg_role {
    ($($name:ident => $color:ident $(+ $modifier:ident)?),+ $(,)?) => {
        impl Theme { $(pub fn $name(&self) -> Style { self.fg(Color::$color)$(.add_modifier(Modifier::$modifier))? })+ }
    };
}
fg_role! {
    accent => Cyan,
    heading => Cyan + BOLD,
    muted => DarkGray,
    read_only => DarkGray + DIM,
    error => Red,
    success => Green,
    warning => Yellow,
    axis => DarkGray + DIM,
    key => Cyan + BOLD,
    separator => DarkGray + DIM,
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
