use crate::config::{KeyConfig, KeyField};
use crate::keybinding::{KeyBinding, SpecialKey, normalise_char};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    DecBy1,
    DecBy10,
    IncBy1,
    IncBy10,
    SetFull,
    SetNone,
    SetPreset(u8),
    ToggleVerbose,
    Config,
    Device,
    PickDevice,
    Help,
    Quit,
    None,
}

impl KeyField {
    /// The action this configurable field triggers.
    pub fn action(self) -> Action {
        match self {
            KeyField::Dec1 => Action::DecBy1,
            KeyField::Dec10 => Action::DecBy10,
            KeyField::Inc1 => Action::IncBy1,
            KeyField::Inc10 => Action::IncBy10,
            KeyField::Full => Action::SetFull,
            KeyField::None => Action::SetNone,
            KeyField::Config => Action::Config,
            KeyField::Device => Action::Device,
            KeyField::DeviceSelect => Action::PickDevice,
            KeyField::Verbose => Action::ToggleVerbose,
            KeyField::Help => Action::Help,
            KeyField::Quit => Action::Quit,
        }
    }
}

/// One raw terminal input event relevant to the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    Key(KeyEvent),
    Mouse(MouseEvent),
}

fn input_event_from(event: Event) -> Option<InputEvent> {
    match event {
        Event::Key(key) => Some(InputEvent::Key(key)),
        Event::Mouse(mouse) => Some(InputEvent::Mouse(mouse)),
        _ => None,
    }
}

/// Poll the terminal for up to `timeout` and return a raw key or mouse event.
///
/// Resize and other terminal events are ignored. The configuration modal and
/// device controls need raw events, while the main screen maps keys to an
/// [`Action`] with [`key_to_action`].
pub fn poll_event(timeout: Duration) -> Option<InputEvent> {
    if !event::poll(timeout).unwrap_or(false) {
        return None;
    }

    input_event_from(event::read().ok()?)
}

fn has_unsupported_modifiers(modifiers: KeyModifiers) -> bool {
    modifiers.intersects(
        KeyModifiers::CONTROL
            | KeyModifiers::ALT
            | KeyModifiers::SUPER
            | KeyModifiers::HYPER
            | KeyModifiers::META,
    )
}

fn special_key_code(code: KeyCode, special: SpecialKey) -> bool {
    match special {
        SpecialKey::Space => matches!(code, KeyCode::Char(' ')),
        SpecialKey::Enter => code == KeyCode::Enter,
        SpecialKey::Tab => code == KeyCode::Tab,
        SpecialKey::BackTab => code == KeyCode::BackTab,
        SpecialKey::Backspace => code == KeyCode::Backspace,
        SpecialKey::Delete => code == KeyCode::Delete,
        SpecialKey::Insert => code == KeyCode::Insert,
        SpecialKey::Home => code == KeyCode::Home,
        SpecialKey::End => code == KeyCode::End,
        SpecialKey::PageUp => code == KeyCode::PageUp,
        SpecialKey::PageDown => code == KeyCode::PageDown,
        SpecialKey::Esc => code == KeyCode::Esc,
        SpecialKey::Left => code == KeyCode::Left,
        SpecialKey::Right => code == KeyCode::Right,
        SpecialKey::Up => code == KeyCode::Up,
        SpecialKey::Down => code == KeyCode::Down,
        SpecialKey::F(number) => code == KeyCode::F(number),
    }
}

fn binding_matches(key: &KeyEvent, binding: KeyBinding) -> bool {
    match binding.normalised() {
        KeyBinding::Char(expected) => {
            !has_unsupported_modifiers(key.modifiers)
                && matches!(key.code, KeyCode::Char(character) if normalise_char(character) == expected)
        }
        KeyBinding::Ctrl(expected) => {
            if !key.modifiers.contains(KeyModifiers::CONTROL)
                || key.modifiers.intersects(
                    KeyModifiers::ALT
                        | KeyModifiers::SUPER
                        | KeyModifiers::HYPER
                        | KeyModifiers::META,
                )
            {
                return false;
            }
            if key.modifiers.contains(KeyModifiers::SHIFT) && !expected.is_alphabetic() {
                return false;
            }
            matches!(key.code, KeyCode::Char(character) if normalise_char(character) == expected)
        }
        KeyBinding::Special(special) => {
            !has_unsupported_modifiers(key.modifiers) && special_key_code(key.code, special)
        }
    }
}

/// Fixed shortcuts that are always available and win over configured bindings.
fn fixed_action(key: &KeyEvent) -> Option<Action> {
    if has_unsupported_modifiers(key.modifiers) {
        return None;
    }

    match key.code {
        KeyCode::Left => Some(Action::DecBy1),
        KeyCode::Right => Some(Action::IncBy1),
        KeyCode::Up => Some(Action::IncBy10),
        KeyCode::Down => Some(Action::DecBy10),
        KeyCode::Esc => Some(Action::Quit),
        KeyCode::Char(character) => match normalise_char(character) {
            'h' | '-' => Some(Action::DecBy1),
            'j' => Some(Action::DecBy10),
            'k' => Some(Action::IncBy10),
            'l' | '+' => Some(Action::IncBy1),
            digit @ '1'..='5' => Some(Action::SetPreset(digit as u8 - b'1')),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a key press closes the help overlay.
///
/// The help overlay owns the keyboard while it is open: `Esc`, `Enter`, `?`
/// or the configured help binding close it, and every other key is ignored.
pub fn help_overlay_closes(key: KeyEvent, keys: &KeyConfig) -> bool {
    if key.kind == KeyEventKind::Release {
        return false;
    }

    if !has_unsupported_modifiers(key.modifiers)
        && matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('?'))
    {
        return true;
    }

    key_to_action(key, keys) == Action::Help
}

/// Number of rows moved by PgUp/PgDn in modal lists.
pub const PAGE_STEP: usize = 5;

/// Scrolling action while the help overlay is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpScrollAction {
    Up,
    Down,
    PageUp,
    PageDown,
}

/// Map a key press to a help-overlay scroll action.
pub fn help_overlay_scroll(key: KeyEvent) -> Option<HelpScrollAction> {
    if key.kind == KeyEventKind::Release || has_unsupported_modifiers(key.modifiers) {
        return None;
    }
    match key.code {
        KeyCode::Up => Some(HelpScrollAction::Up),
        KeyCode::Down => Some(HelpScrollAction::Down),
        KeyCode::PageUp => Some(HelpScrollAction::PageUp),
        KeyCode::PageDown => Some(HelpScrollAction::PageDown),
        _ => None,
    }
}

/// Map a key event to an action.
///
/// The arrow keys, `h`/`j`/`k`/`l`, `+`/`-` and digits `1`-`5` are fixed
/// sidetone shortcuts. They win over configured bindings, and the
/// configuration editors refuse to assign them to an action.
pub fn key_to_action(key: KeyEvent, keys: &KeyConfig) -> Action {
    // Releases are not key presses (crossterm reports Releases on some
    // terminals and platforms); repeats are handled like fresh presses.
    if key.kind == KeyEventKind::Release {
        return Action::None;
    }

    if let Some(action) = fixed_action(&key) {
        return action;
    }

    for field in KeyField::ALL {
        if binding_matches(&key, field.get(keys)) {
            return field.action();
        }
    }

    Action::None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn press(character: char) -> KeyEvent {
        key(KeyCode::Char(character))
    }

    fn ch(character: char) -> KeyBinding {
        KeyBinding::Char(character)
    }

    fn custom_keys() -> KeyConfig {
        KeyConfig {
            dec1: ch('z'),
            dec10: ch('x'),
            inc1: ch('o'),
            inc10: ch('i'),
            full: ch('p'),
            none: ch('u'),
            quit: ch('y'),
            config: ch('n'),
            device: ch('b'),
            device_select: ch('r'),
            verbose: ch('m'),
            help: ch('g'),
        }
    }

    #[test]
    fn default_bindings_map_to_their_actions() {
        let keys = KeyConfig::default();
        let bindings = [
            ('a', Action::DecBy1),
            ('s', Action::DecBy10),
            ('d', Action::IncBy1),
            ('w', Action::IncBy10),
            ('f', Action::SetFull),
            ('e', Action::SetNone),
            ('q', Action::Quit),
            ('c', Action::Config),
            ('m', Action::Device),
            ('p', Action::PickDevice),
            ('v', Action::ToggleVerbose),
            ('?', Action::Help),
        ];

        for (character, expected) in bindings {
            assert_eq!(
                key_to_action(press(character), &keys),
                expected,
                "{character:?} should map to {expected:?}"
            );
        }
    }

    #[test]
    fn uppercase_letters_map_like_lowercase() {
        let keys = KeyConfig::default();

        for (character, expected) in [
            ('A', Action::DecBy1),
            ('S', Action::DecBy10),
            ('D', Action::IncBy1),
            ('W', Action::IncBy10),
            ('F', Action::SetFull),
            ('E', Action::SetNone),
            ('Q', Action::Quit),
            ('C', Action::Config),
            ('M', Action::Device),
            ('P', Action::PickDevice),
            ('V', Action::ToggleVerbose),
            ('?', Action::Help),
        ] {
            assert_eq!(key_to_action(press(character), &keys), expected);
            assert_eq!(
                key_to_action(
                    KeyEvent::new(KeyCode::Char(character), KeyModifiers::SHIFT),
                    &keys
                ),
                expected
            );
        }
    }

    #[test]
    fn question_mark_opens_help_with_or_without_shift() {
        let keys = KeyConfig::default();

        assert_eq!(key_to_action(press('?'), &keys), Action::Help);
        assert_eq!(
            key_to_action(
                KeyEvent::new(KeyCode::Char('?'), KeyModifiers::SHIFT),
                &keys
            ),
            Action::Help
        );
        assert_eq!(
            key_to_action(
                KeyEvent::new(KeyCode::Char('?'), KeyModifiers::CONTROL),
                &keys
            ),
            Action::None
        );
        assert_eq!(
            key_to_action(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::ALT), &keys),
            Action::None
        );
    }

    #[test]
    fn custom_bindings_are_used() {
        let keys = custom_keys();

        for (character, expected) in [
            ('z', Action::DecBy1),
            ('x', Action::DecBy10),
            ('o', Action::IncBy1),
            ('i', Action::IncBy10),
            ('p', Action::SetFull),
            ('u', Action::SetNone),
            ('y', Action::Quit),
            ('n', Action::Config),
            ('b', Action::Device),
            ('r', Action::PickDevice),
            ('m', Action::ToggleVerbose),
            ('g', Action::Help),
        ] {
            assert_eq!(key_to_action(press(character), &keys), expected);
        }
    }

    #[test]
    fn arrow_keys_adjust_the_sidetone() {
        for (code, expected) in [
            (KeyCode::Left, Action::DecBy1),
            (KeyCode::Right, Action::IncBy1),
            (KeyCode::Down, Action::DecBy10),
            (KeyCode::Up, Action::IncBy10),
        ] {
            assert_eq!(
                key_to_action(key(code), &KeyConfig::default()),
                expected,
                "{code:?}"
            );
        }
    }

    #[test]
    fn hjkl_adjust_the_sidetone() {
        let keys = KeyConfig::default();

        for (character, expected) in [
            ('h', Action::DecBy1),
            ('j', Action::DecBy10),
            ('k', Action::IncBy10),
            ('l', Action::IncBy1),
            ('H', Action::DecBy1),
            ('J', Action::DecBy10),
            ('K', Action::IncBy10),
            ('L', Action::IncBy1),
        ] {
            assert_eq!(
                key_to_action(press(character), &keys),
                expected,
                "{character:?}"
            );
        }
    }

    #[test]
    fn plus_and_minus_adjust_the_sidetone() {
        let keys = KeyConfig::default();

        assert_eq!(key_to_action(press('-'), &keys), Action::DecBy1);
        assert_eq!(key_to_action(press('+'), &keys), Action::IncBy1);
        assert_eq!(
            key_to_action(
                KeyEvent::new(KeyCode::Char('+'), KeyModifiers::SHIFT),
                &keys
            ),
            Action::IncBy1
        );
        assert_eq!(
            key_to_action(
                KeyEvent::new(KeyCode::Char('-'), KeyModifiers::SHIFT),
                &keys
            ),
            Action::DecBy1
        );
        assert_eq!(
            key_to_action(
                KeyEvent::new(KeyCode::Char('+'), KeyModifiers::CONTROL),
                &keys
            ),
            Action::None
        );
        assert_eq!(
            key_to_action(KeyEvent::new(KeyCode::Char('-'), KeyModifiers::ALT), &keys),
            Action::None
        );
    }

    #[test]
    fn digit_keys_select_sidetone_presets() {
        let keys = KeyConfig::default();

        for (character, index) in [('1', 0), ('2', 1), ('3', 2), ('4', 3), ('5', 4)] {
            assert_eq!(
                key_to_action(press(character), &keys),
                Action::SetPreset(index),
                "{character:?}"
            );
            assert_eq!(
                key_to_action(
                    KeyEvent::new(KeyCode::Char(character), KeyModifiers::SHIFT),
                    &keys
                ),
                Action::SetPreset(index),
                "shifted {character:?}"
            );
        }
    }

    #[test]
    fn preset_digits_ignore_ctrl_alt_and_super() {
        let keys = KeyConfig::default();

        for modifiers in [
            KeyModifiers::CONTROL,
            KeyModifiers::ALT,
            KeyModifiers::SUPER,
        ] {
            for character in ['1', '2', '3', '4', '5'] {
                assert_eq!(
                    key_to_action(KeyEvent::new(KeyCode::Char(character), modifiers), &keys),
                    Action::None,
                    "{character:?} with {modifiers:?}"
                );
            }
        }
    }

    #[test]
    fn digit_keys_work_with_custom_bindings() {
        let keys = custom_keys();

        assert_eq!(key_to_action(press('1'), &keys), Action::SetPreset(0));
        assert_eq!(key_to_action(press('5'), &keys), Action::SetPreset(4));
    }

    #[test]
    fn fixed_shortcuts_win_over_a_legacy_conflicting_binding() {
        // The editors reject this configuration, but an older file may still
        // contain it. The fixed shortcut keeps working.
        let keys = KeyConfig {
            quit: ch('h'),
            ..KeyConfig::default()
        };

        assert_eq!(key_to_action(press('h'), &keys), Action::DecBy1);
    }

    #[test]
    fn old_default_letters_stop_mapping_after_rebinding() {
        let keys = custom_keys();

        for character in ['a', 's', 'd', 'w', 'f', 'e', 'q', 'c', 'v', '?'] {
            assert_eq!(
                key_to_action(press(character), &keys),
                Action::None,
                "{character:?} is no longer bound"
            );
        }
        // The default picker key is intentionally reused by `full` here.
        assert_eq!(key_to_action(press('p'), &keys), Action::SetFull);
    }

    #[test]
    fn unknown_printable_characters_map_to_none() {
        let keys = KeyConfig::default();

        for character in ['z', '0', '7', '!', '/', '\n'] {
            assert_eq!(key_to_action(press(character), &keys), Action::None);
        }
    }

    #[test]
    fn escape_maps_to_quit() {
        assert_eq!(
            key_to_action(key(KeyCode::Esc), &KeyConfig::default()),
            Action::Quit
        );
        // Esc stays bound to Quit even when the quit character was rebound.
        assert_eq!(
            key_to_action(key(KeyCode::Esc), &custom_keys()),
            Action::Quit
        );
    }

    #[test]
    fn non_character_keys_map_to_none() {
        let keys = KeyConfig::default();

        for code in [
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::F(1),
            KeyCode::Insert,
            KeyCode::Home,
        ] {
            assert_eq!(
                key_to_action(key(code), &keys),
                Action::None,
                "{code:?} should not be a binding"
            );
        }
    }

    #[test]
    fn rebound_quit_key_replaces_q() {
        let keys = KeyConfig {
            quit: ch('x'),
            ..KeyConfig::default()
        };

        assert_eq!(key_to_action(press('q'), &keys), Action::None);
        assert_eq!(key_to_action(press('x'), &keys), Action::Quit);
        assert_eq!(key_to_action(press('X'), &keys), Action::Quit);
    }

    #[test]
    fn space_can_be_bound() {
        let keys = KeyConfig {
            full: KeyBinding::Special(SpecialKey::Space),
            ..KeyConfig::default()
        };

        assert_eq!(key_to_action(press(' '), &keys), Action::SetFull);
        // Space is not a default binding, so it is unused before rebinding.
        assert_eq!(
            key_to_action(press(' '), &KeyConfig::default()),
            Action::None
        );
    }

    #[test]
    fn unicode_character_can_be_bound() {
        let keys = KeyConfig {
            dec1: ch('ä'),
            inc1: ch('ö'),
            ..KeyConfig::default()
        };

        assert_eq!(key_to_action(press('ä'), &keys), Action::DecBy1);
        // The character is lowercased before matching, so the uppercase umlaut
        // works too.
        assert_eq!(key_to_action(press('Ä'), &keys), Action::DecBy1);
        assert_eq!(key_to_action(press('ö'), &keys), Action::IncBy1);
        assert_eq!(key_to_action(press('a'), &keys), Action::None);
    }

    #[test]
    fn uppercase_bindings_from_a_hand_edited_config_still_match() {
        // The interactive config normalises input, but a config edited by hand
        // may contain uppercase characters.
        let keys = KeyConfig {
            dec1: KeyBinding::Char('A'),
            quit: KeyBinding::Char('X'),
            ..KeyConfig::default()
        };

        assert_eq!(key_to_action(press('a'), &keys), Action::DecBy1);
        assert_eq!(key_to_action(press('A'), &keys), Action::DecBy1);
        assert_eq!(key_to_action(press('x'), &keys), Action::Quit);
        assert_eq!(key_to_action(press('X'), &keys), Action::Quit);
    }

    #[test]
    fn control_alt_and_super_do_not_trigger_plain_bindings() {
        let keys = KeyConfig::default();

        for modifiers in [
            KeyModifiers::CONTROL,
            KeyModifiers::ALT,
            KeyModifiers::SUPER,
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ] {
            assert_eq!(
                key_to_action(KeyEvent::new(KeyCode::Char('a'), modifiers), &keys),
                Action::None
            );
            assert_eq!(
                key_to_action(KeyEvent::new(KeyCode::Char('Q'), modifiers), &keys),
                Action::None
            );
            assert_eq!(
                key_to_action(KeyEvent::new(KeyCode::Esc, modifiers), &keys),
                Action::None
            );
            assert_eq!(
                key_to_action(KeyEvent::new(KeyCode::Left, modifiers), &keys),
                Action::None
            );
        }
    }

    #[test]
    fn control_c_and_control_d_no_longer_trigger_default_actions() {
        let keys = KeyConfig::default();

        assert_eq!(
            key_to_action(
                KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &keys
            ),
            Action::None
        );
        assert_eq!(
            key_to_action(
                KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
                &keys
            ),
            Action::None
        );
    }

    #[test]
    fn help_overlay_closes_on_escape_question_mark_and_enter() {
        let keys = KeyConfig::default();

        for key in [
            key(KeyCode::Esc),
            press('?'),
            KeyEvent::new(KeyCode::Char('?'), KeyModifiers::SHIFT),
            key(KeyCode::Enter),
        ] {
            assert!(help_overlay_closes(key, &keys), "{:?}", key.code);
        }

        for key in [
            press('a'),
            press('/'),
            key(KeyCode::Left),
            KeyEvent::new(KeyCode::Char('?'), KeyModifiers::CONTROL),
            KeyEvent::new(KeyCode::Esc, KeyModifiers::ALT),
        ] {
            assert!(!help_overlay_closes(key, &keys), "{:?}", key.code);
        }
    }

    #[test]
    fn help_overlay_ignores_release_events() {
        let release = KeyEvent {
            code: KeyCode::Esc,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
            state: crossterm::event::KeyEventState::NONE,
        };

        assert!(!help_overlay_closes(release, &KeyConfig::default()));
    }

    #[test]
    fn help_overlay_closes_on_a_rebound_help_key() {
        let keys = KeyConfig {
            help: ch('g'),
            ..KeyConfig::default()
        };

        assert!(help_overlay_closes(press('g'), &keys));
        assert!(!help_overlay_closes(press('a'), &keys));
        assert!(!help_overlay_closes(press('c'), &keys));
    }

    #[test]
    fn help_overlay_scroll_maps_arrows_and_page_keys() {
        assert_eq!(
            help_overlay_scroll(key(KeyCode::Up)),
            Some(HelpScrollAction::Up)
        );
        assert_eq!(
            help_overlay_scroll(key(KeyCode::Down)),
            Some(HelpScrollAction::Down)
        );
        assert_eq!(
            help_overlay_scroll(key(KeyCode::PageUp)),
            Some(HelpScrollAction::PageUp)
        );
        assert_eq!(
            help_overlay_scroll(key(KeyCode::PageDown)),
            Some(HelpScrollAction::PageDown)
        );
        assert_eq!(help_overlay_scroll(press('a')), None);
        assert_eq!(help_overlay_scroll(key(KeyCode::Left)), None);
        assert_eq!(
            help_overlay_scroll(KeyEvent::new(KeyCode::Up, KeyModifiers::CONTROL)),
            None
        );
        let release = KeyEvent {
            code: KeyCode::Down,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
            state: crossterm::event::KeyEventState::NONE,
        };
        assert_eq!(help_overlay_scroll(release), None);
    }

    #[test]
    fn explicit_ctrl_bindings_work() {
        let keys = KeyConfig {
            config: KeyBinding::Ctrl('n'),
            inc1: KeyBinding::Ctrl('x'),
            ..KeyConfig::default()
        };

        assert_eq!(
            key_to_action(
                KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL),
                &keys
            ),
            Action::Config
        );
        assert_eq!(
            key_to_action(
                KeyEvent::new(
                    KeyCode::Char('N'),
                    KeyModifiers::CONTROL | KeyModifiers::SHIFT
                ),
                &keys
            ),
            Action::Config
        );
        assert_eq!(
            key_to_action(
                KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL),
                &keys
            ),
            Action::IncBy1
        );
        assert_eq!(key_to_action(press('n'), &keys), Action::None);
        assert_eq!(
            key_to_action(
                KeyEvent::new(
                    KeyCode::Char('n'),
                    KeyModifiers::CONTROL | KeyModifiers::ALT
                ),
                &keys
            ),
            Action::None
        );
    }

    #[test]
    fn shifted_ctrl_non_letters_do_not_match() {
        let keys = KeyConfig {
            full: KeyBinding::Ctrl('+'),
            ..KeyConfig::default()
        };

        assert_eq!(
            key_to_action(
                KeyEvent::new(KeyCode::Char('+'), KeyModifiers::CONTROL),
                &keys
            ),
            Action::SetFull
        );
        assert_eq!(
            key_to_action(
                KeyEvent::new(
                    KeyCode::Char('+'),
                    KeyModifiers::CONTROL | KeyModifiers::SHIFT
                ),
                &keys
            ),
            Action::None
        );
    }

    #[test]
    fn special_keys_can_be_bound() {
        let keys = KeyConfig {
            full: KeyBinding::Special(SpecialKey::F(5)),
            none: KeyBinding::Special(SpecialKey::Enter),
            config: KeyBinding::Special(SpecialKey::Tab),
            ..KeyConfig::default()
        };

        assert_eq!(key_to_action(key(KeyCode::F(5)), &keys), Action::SetFull);
        assert_eq!(key_to_action(key(KeyCode::Enter), &keys), Action::SetNone);
        assert_eq!(key_to_action(key(KeyCode::Tab), &keys), Action::Config);
        assert_eq!(
            key_to_action(KeyEvent::new(KeyCode::F(5), KeyModifiers::SHIFT), &keys),
            Action::SetFull
        );
        assert_eq!(
            key_to_action(KeyEvent::new(KeyCode::F(5), KeyModifiers::CONTROL), &keys),
            Action::None
        );
    }

    #[test]
    fn release_events_are_ignored() {
        let keys = KeyConfig::default();
        let release = KeyEvent {
            code: KeyCode::Char('a'),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
            state: crossterm::event::KeyEventState::NONE,
        };

        assert_eq!(key_to_action(release, &keys), Action::None);
    }

    #[test]
    fn repeat_events_behave_like_presses() {
        let keys = KeyConfig::default();
        let repeat = KeyEvent {
            code: KeyCode::Char('a'),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Repeat,
            state: crossterm::event::KeyEventState::NONE,
        };

        assert_eq!(key_to_action(repeat, &keys), Action::DecBy1);
    }

    #[test]
    fn input_events_keep_keys_and_mouse_and_ignore_other_terminal_events() {
        use crossterm::event::{MouseButton, MouseEventKind};

        let key_event = key(KeyCode::Enter);
        assert_eq!(
            input_event_from(Event::Key(key_event)),
            Some(InputEvent::Key(key_event))
        );
        let mouse_event = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 12,
            row: 4,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(
            input_event_from(Event::Mouse(mouse_event)),
            Some(InputEvent::Mouse(mouse_event))
        );
        assert_eq!(input_event_from(Event::Resize(80, 24)), None);
        assert_eq!(input_event_from(Event::FocusGained), None);
        assert_eq!(input_event_from(Event::FocusLost), None);
    }

    #[test]
    fn legacy_duplicate_bindings_resolve_in_check_order() {
        // The lookup walks KeyField::ALL: DecBy1 is checked before Quit, so
        // binding the same character twice keeps the first action.
        let keys = KeyConfig {
            quit: ch('a'),
            ..KeyConfig::default()
        };

        assert_eq!(key_to_action(press('a'), &keys), Action::DecBy1);
    }
}
