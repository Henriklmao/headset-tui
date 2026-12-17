//! Canonical key binding strings and their parsing.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// A key that is not a plain character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpecialKey {
    Space,
    Enter,
    Tab,
    BackTab,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Esc,
    Left,
    Right,
    Up,
    Down,
    F(u8),
}

impl SpecialKey {
    fn name(self) -> String {
        match self {
            SpecialKey::Space => "space".to_string(),
            SpecialKey::Enter => "enter".to_string(),
            SpecialKey::Tab => "tab".to_string(),
            SpecialKey::BackTab => "backtab".to_string(),
            SpecialKey::Backspace => "backspace".to_string(),
            SpecialKey::Delete => "delete".to_string(),
            SpecialKey::Insert => "insert".to_string(),
            SpecialKey::Home => "home".to_string(),
            SpecialKey::End => "end".to_string(),
            SpecialKey::PageUp => "pageup".to_string(),
            SpecialKey::PageDown => "pagedown".to_string(),
            SpecialKey::Esc => "esc".to_string(),
            SpecialKey::Left => "left".to_string(),
            SpecialKey::Right => "right".to_string(),
            SpecialKey::Up => "up".to_string(),
            SpecialKey::Down => "down".to_string(),
            SpecialKey::F(number) => format!("f{number}"),
        }
    }
}

impl fmt::Display for SpecialKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

impl FromStr for SpecialKey {
    type Err = ParseKeyBindingError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let lower = input.to_lowercase();

        if let Some(rest) = lower.strip_prefix('f')
            && !rest.is_empty()
            && rest.chars().all(|character| character.is_ascii_digit())
        {
            return match rest.parse::<u8>() {
                Ok(number @ 1..=12) => Ok(SpecialKey::F(number)),
                _ => Err(ParseKeyBindingError::new(input)),
            };
        }

        match lower.as_str() {
            "space" => Ok(SpecialKey::Space),
            "enter" => Ok(SpecialKey::Enter),
            "tab" => Ok(SpecialKey::Tab),
            "backtab" => Ok(SpecialKey::BackTab),
            "backspace" => Ok(SpecialKey::Backspace),
            "delete" => Ok(SpecialKey::Delete),
            "insert" => Ok(SpecialKey::Insert),
            "home" => Ok(SpecialKey::Home),
            "end" => Ok(SpecialKey::End),
            "pageup" => Ok(SpecialKey::PageUp),
            "pagedown" => Ok(SpecialKey::PageDown),
            "esc" => Ok(SpecialKey::Esc),
            "left" => Ok(SpecialKey::Left),
            "right" => Ok(SpecialKey::Right),
            "up" => Ok(SpecialKey::Up),
            "down" => Ok(SpecialKey::Down),
            _ => Err(ParseKeyBindingError::new(input)),
        }
    }
}

/// A single key binding: a printable character, a Ctrl combination or a
/// special key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyBinding {
    /// Plain character. Letters are lowercase, symbols are kept unchanged.
    Char(char),
    /// Explicit Ctrl combination. Letters are lowercase.
    Ctrl(char),
    /// Named special key.
    Special(SpecialKey),
}

/// Normalize a character so uppercase and lowercase input compare equal.
pub fn normalise_char(character: char) -> char {
    character.to_lowercase().next().unwrap_or(character)
}

pub(crate) fn is_forbidden_binding_char(character: char) -> bool {
    character.is_control()
        || character.is_whitespace()
        || matches!(
            character,
            '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{FEFF}'
        )
}

impl KeyBinding {
    /// Build a binding from a typed character, normalizing letters and
    /// treating a space as the `space` special key.
    pub fn from_char(character: char) -> Self {
        if character == ' ' {
            KeyBinding::Special(SpecialKey::Space)
        } else {
            KeyBinding::Char(normalise_char(character))
        }
    }

    /// Normalize hand-constructed bindings the same way parsed ones are.
    pub fn normalised(self) -> Self {
        match self {
            KeyBinding::Char(character) => KeyBinding::from_char(character),
            KeyBinding::Ctrl(character) => KeyBinding::Ctrl(normalise_char(character)),
            KeyBinding::Special(key) => KeyBinding::Special(key),
        }
    }
}

impl fmt::Display for KeyBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.normalised() {
            KeyBinding::Char(character) => write!(f, "{character}"),
            KeyBinding::Ctrl(character) => write!(f, "ctrl+{character}"),
            KeyBinding::Special(key) => write!(f, "{key}"),
        }
    }
}

/// Why a key binding string could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseKeyBindingError {
    input: String,
    reason: &'static str,
}

impl ParseKeyBindingError {
    fn new(input: &str) -> Self {
        Self {
            input: input.chars().take(32).collect(),
            reason: "not a valid key binding",
        }
    }

    fn unsupported_modifier(input: &str) -> Self {
        Self {
            input: input.chars().take(32).collect(),
            reason: "only Ctrl is supported as a modifier",
        }
    }
}

impl fmt::Display for ParseKeyBindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid key binding '{}': {}", self.input, self.reason)
    }
}

impl std::error::Error for ParseKeyBindingError {}

impl FromStr for KeyBinding {
    type Err = ParseKeyBindingError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.is_empty() {
            return Err(ParseKeyBindingError::new(input));
        }

        if input == " " {
            return Ok(KeyBinding::Special(SpecialKey::Space));
        }

        // Modifier prefixes are case-insensitive; only Ctrl is supported.
        if let Some((modifier, rest)) = input.split_once('+') {
            if modifier.eq_ignore_ascii_case("alt") || modifier.eq_ignore_ascii_case("super") {
                return Err(ParseKeyBindingError::unsupported_modifier(input));
            }

            if modifier.eq_ignore_ascii_case("ctrl") {
                let mut characters = rest.chars();
                let Some(character) = characters.next() else {
                    return Err(ParseKeyBindingError::new(input));
                };
                if characters.next().is_some() || is_forbidden_binding_char(character) {
                    return Err(ParseKeyBindingError::new(input));
                }
                return Ok(KeyBinding::Ctrl(normalise_char(character)));
            }
        }

        // Single characters (letters, symbols, umlauts) are plain bindings.
        let mut characters = input.chars();
        if let Some(character) = characters.next()
            && characters.next().is_none()
        {
            if character == ' ' {
                return Ok(KeyBinding::Special(SpecialKey::Space));
            }
            if is_forbidden_binding_char(character) {
                return Err(ParseKeyBindingError::new(input));
            }
            return Ok(KeyBinding::Char(normalise_char(character)));
        }

        if let Ok(special) = SpecialKey::from_str(input) {
            return Ok(KeyBinding::Special(special));
        }

        Err(ParseKeyBindingError::new(input))
    }
}

impl Serialize for KeyBinding {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for KeyBinding {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(input: &str) -> KeyBinding {
        input.parse().expect("valid binding")
    }

    #[test]
    fn plain_characters_round_trip() {
        for (input, expected) in [
            ("a", KeyBinding::Char('a')),
            ("A", KeyBinding::Char('a')),
            ("+", KeyBinding::Char('+')),
            ("-", KeyBinding::Char('-')),
            ("?", KeyBinding::Char('?')),
            ("ä", KeyBinding::Char('ä')),
            ("Ä", KeyBinding::Char('ä')),
        ] {
            assert_eq!(parse(input), expected, "{input:?}");
            assert_eq!(expected.to_string(), input.to_lowercase(), "{input:?}");
        }
    }

    #[test]
    fn space_parses_as_space_and_displays_canonically() {
        assert_eq!(parse("space"), KeyBinding::Special(SpecialKey::Space));
        assert_eq!(parse(" "), KeyBinding::Special(SpecialKey::Space));
        assert_eq!(KeyBinding::Special(SpecialKey::Space).to_string(), "space");
    }

    #[test]
    fn special_keys_round_trip_case_insensitively() {
        let cases = [
            "space",
            "enter",
            "tab",
            "backtab",
            "backspace",
            "delete",
            "insert",
            "home",
            "end",
            "pageup",
            "pagedown",
            "esc",
            "left",
            "right",
            "up",
            "down",
            "f1",
            "f5",
            "f12",
        ];

        for name in cases {
            let parsed = parse(name);
            assert_eq!(parsed.to_string(), name, "{name}");
            assert_eq!(parse(&name.to_uppercase()), parsed, "{name}");
        }
    }

    #[test]
    fn ctrl_bindings_parse_and_normalize() {
        assert_eq!(parse("ctrl+n"), KeyBinding::Ctrl('n'));
        assert_eq!(parse("CTRL+N"), KeyBinding::Ctrl('n'));
        assert_eq!(parse("Ctrl+A"), KeyBinding::Ctrl('a'));
        assert_eq!(parse("ctrl++"), KeyBinding::Ctrl('+'));
        assert_eq!(parse("ctrl+ä"), KeyBinding::Ctrl('ä'));
        assert_eq!(parse("ctrl+n").to_string(), "ctrl+n");
        assert_eq!(parse("ctrl++").to_string(), "ctrl++");
    }

    #[test]
    fn invalid_binding_strings_are_rejected() {
        for input in [
            "",
            "alt+n",
            "ALT+X",
            "super+n",
            "Super+X",
            "ctrl",
            "ctrl+",
            "ctrl+nn",
            "ctrl+ n",
            "ctrl+alt+n",
            "f0",
            "f13",
            "f100",
            "escape",
            "return",
            "spacebar",
            "abc",
            "aa",
            "ctrl+n ",
            "\t",
            "\u{1b}",
            "ctrl+\u{1}",
            "\u{00a0}",
            "\u{200b}",
            "\u{202e}",
            "\u{feff}",
            "ctrl+\u{200b}",
        ] {
            assert!(input.parse::<KeyBinding>().is_err(), "{input:?}");
        }
    }

    #[test]
    fn error_input_is_truncated() {
        let long = "x".repeat(500);
        let error = long.parse::<KeyBinding>().unwrap_err();
        assert!(error.to_string().len() < 120);
    }

    #[test]
    fn error_messages_name_the_input() {
        let error = "alt+x".parse::<KeyBinding>().unwrap_err();
        assert!(error.to_string().contains("alt+x"));
        assert!(error.to_string().contains("only Ctrl"));

        let error = "garbage".parse::<KeyBinding>().unwrap_err();
        assert!(error.to_string().contains("garbage"));
    }

    #[test]
    fn serde_round_trips_through_strings() {
        for binding in [
            KeyBinding::Char('a'),
            KeyBinding::Char('+'),
            KeyBinding::Special(SpecialKey::Space),
            KeyBinding::Ctrl('n'),
            KeyBinding::Special(SpecialKey::F(5)),
            KeyBinding::Char('ä'),
        ] {
            let json = serde_json::to_string(&binding).unwrap();
            assert_eq!(json, format!("\"{binding}\""));
            let parsed: KeyBinding = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, binding);
        }
    }

    #[test]
    fn serde_rejects_invalid_strings() {
        assert!(serde_json::from_str::<KeyBinding>("\"alt+x\"").is_err());
        assert!(serde_json::from_str::<KeyBinding>("42").is_err());
    }

    #[test]
    fn from_char_normalizes_and_maps_space() {
        assert_eq!(KeyBinding::from_char('Q'), KeyBinding::Char('q'));
        assert_eq!(
            KeyBinding::from_char(' '),
            KeyBinding::Special(SpecialKey::Space)
        );
        assert_eq!(KeyBinding::from_char('+'), KeyBinding::Char('+'));
    }
}
