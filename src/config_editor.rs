//! In-TUI configuration editor.
//!
//! The editor is a small form rendered as a modal over the main screen. It owns
//! a copy of the configuration, so cancelling never touches the file on disk.

use crate::config::{Config, KeyField, format_presets, parse_presets};
use crate::headset::SIDETONE_MAX;
use crate::input::PAGE_STEP;
use crate::keybinding::{KeyBinding, SpecialKey, is_forbidden_binding_char, normalise_char};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// One selectable row in the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    DefaultSidetone,
    Presets,
    Key(KeyField),
    Save,
    Cancel,
}

/// What the event loop should do after the editor handled a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorOutcome {
    Continue,
    Save(Config),
    Cancel,
}

/// State of the modal configuration form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigEditor {
    pub config: Config,
    /// Configuration loaded when the editor opened, used for dirty tracking.
    pub original: Config,
    selected: usize,
    editing_sidetone: bool,
    sidetone_buffer: String,
    /// True when the buffer was prefilled with Enter and the next digit should
    /// replace it instead of appending.
    sidetone_fresh: bool,
    editing_presets: bool,
    presets_buffer: String,
    /// True when Enter prefilled the buffer and the next digit should replace it.
    presets_fresh: bool,
    capturing_key: Option<KeyField>,
    pub message: Option<String>,
}

impl ConfigEditor {
    /// Rows in display order, built from the single key field table.
    pub fn rows() -> Vec<Row> {
        let mut rows = vec![Row::DefaultSidetone, Row::Presets];
        rows.extend(KeyField::ALL.iter().copied().map(Row::Key));
        rows.push(Row::Save);
        rows.push(Row::Cancel);
        rows
    }

    pub fn new(config: Config) -> Self {
        let original = config.clone();
        let message = config.keys.conflict().map(|conflict| conflict.to_string());

        Self {
            config,
            original,
            selected: 0,
            editing_sidetone: false,
            sidetone_buffer: String::new(),
            sidetone_fresh: false,
            editing_presets: false,
            presets_buffer: String::new(),
            presets_fresh: false,
            capturing_key: None,
            message,
        }
    }

    /// Index of the selected row.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The currently selected row.
    pub fn selected_row(&self) -> Row {
        Self::rows()
            .get(self.selected)
            .copied()
            .unwrap_or(Row::DefaultSidetone)
    }

    /// Whether the sidetone value is currently being typed.
    pub fn is_editing_sidetone(&self) -> bool {
        self.editing_sidetone
    }

    /// Current sidetone edit buffer.
    pub fn sidetone_buffer(&self) -> &str {
        &self.sidetone_buffer
    }

    /// Whether the preset list is currently being typed.
    pub fn is_editing_presets(&self) -> bool {
        self.editing_presets
    }

    /// Current preset list edit buffer.
    pub fn presets_buffer(&self) -> &str {
        &self.presets_buffer
    }

    /// The key field currently waiting for a captured key press.
    pub fn capturing_key(&self) -> Option<KeyField> {
        self.capturing_key
    }

    /// Whether anything was changed since the editor opened.
    pub fn is_dirty(&self) -> bool {
        self.config != self.original
    }

    fn next(&mut self) {
        self.selected = (self.selected + 1) % Self::rows().len();
    }

    fn previous(&mut self) {
        self.selected = (self.selected + Self::rows().len() - 1) % Self::rows().len();
    }

    fn page_down(&mut self) {
        let total = Self::rows().len();
        self.selected = (self.selected.min(total - 1) + PAGE_STEP).min(total - 1);
    }

    fn page_up(&mut self) {
        let total = Self::rows().len();
        self.selected = self.selected.min(total - 1).saturating_sub(PAGE_STEP);
    }

    /// Apply one key press to the form.
    pub fn handle_key(&mut self, key: KeyEvent) -> EditorOutcome {
        if self.editing_sidetone {
            return self.handle_sidetone_edit(key);
        }

        if self.editing_presets {
            return self.handle_presets_edit(key);
        }

        if self.capturing_key.is_some() {
            return self.handle_capture(key);
        }

        match key.code {
            KeyCode::Up | KeyCode::BackTab => {
                self.previous();
                EditorOutcome::Continue
            }
            KeyCode::Down | KeyCode::Tab => {
                self.next();
                EditorOutcome::Continue
            }
            KeyCode::PageUp => {
                self.page_up();
                EditorOutcome::Continue
            }
            KeyCode::PageDown => {
                self.page_down();
                EditorOutcome::Continue
            }
            KeyCode::Home => {
                self.selected = 0;
                EditorOutcome::Continue
            }
            KeyCode::End => {
                self.selected = Self::rows().len() - 1;
                EditorOutcome::Continue
            }
            KeyCode::Enter => self.activate(),
            KeyCode::Esc => EditorOutcome::Cancel,
            KeyCode::F(2) => self.save(),
            KeyCode::Char(character)
                if character == ' ' || !is_forbidden_binding_char(character) =>
            {
                if character == ' ' && matches!(self.selected_row(), Row::Save | Row::Cancel) {
                    self.activate()
                } else {
                    self.type_character(character);
                    EditorOutcome::Continue
                }
            }
            _ => EditorOutcome::Continue,
        }
    }

    fn activate(&mut self) -> EditorOutcome {
        match self.selected_row() {
            Row::DefaultSidetone => {
                self.begin_sidetone_edit();
                EditorOutcome::Continue
            }
            Row::Presets => {
                self.begin_presets_edit();
                EditorOutcome::Continue
            }
            Row::Key(field) => {
                self.begin_capture(field);
                EditorOutcome::Continue
            }
            Row::Save => self.save(),
            Row::Cancel => EditorOutcome::Cancel,
        }
    }

    fn save(&mut self) -> EditorOutcome {
        match self.config.keys.conflict() {
            Some(conflict) => {
                self.message = Some(conflict.to_string());
                EditorOutcome::Continue
            }
            None => EditorOutcome::Save(self.config.clone()),
        }
    }

    fn type_character(&mut self, character: char) {
        match self.selected_row() {
            Row::DefaultSidetone => {
                if character.is_ascii_digit() {
                    self.editing_sidetone = true;
                    self.sidetone_buffer = character.to_string();
                    self.sidetone_fresh = false;
                    self.message = None;
                }
            }
            Row::Presets => {
                if character.is_ascii_digit() {
                    self.editing_presets = true;
                    self.presets_buffer = character.to_string();
                    self.presets_fresh = false;
                    self.message = None;
                }
            }
            Row::Key(field) => {
                let key = KeyBinding::from_char(character);
                self.bind_key(field, key);
            }
            // Save and Cancel are activated by Enter or Space in `handle_key`;
            // other characters are ignored here.
            Row::Save | Row::Cancel => {}
        }
    }

    fn begin_sidetone_edit(&mut self) {
        self.editing_sidetone = true;
        self.sidetone_buffer = self.config.default_sidetone.to_string();
        // Let the first typed digit replace the prefilled value.
        self.sidetone_fresh = true;
        self.message = None;
    }

    fn begin_presets_edit(&mut self) {
        self.editing_presets = true;
        self.presets_buffer = format_presets(&self.config.presets);
        self.presets_fresh = true;
        self.message = None;
    }

    fn begin_capture(&mut self, field: KeyField) {
        self.capturing_key = Some(field);
        self.editing_sidetone = false;
        self.message = None;
    }

    /// Bind `key` to `field`, swapping with another field when needed.
    ///
    /// Returns whether the binding was applied. A reserved key leaves the
    /// configuration untouched and keeps the error visible.
    fn bind_key(&mut self, field: KeyField, key: KeyBinding) -> bool {
        match self.config.keys.assign_or_swap(field, key) {
            Ok(swapped) => {
                // A different field may still carry a conflict loaded from an
                // older config, so re-check the whole set.
                self.message = self
                    .config
                    .keys
                    .conflict()
                    .map(|conflict| conflict.to_string())
                    .or_else(|| swapped.map(|other| format!("Swapped with {}", other.name())));
                true
            }
            Err(conflict) => {
                self.message = Some(conflict.to_string());
                false
            }
        }
    }

    fn handle_capture(&mut self, key: KeyEvent) -> EditorOutcome {
        if key.kind == KeyEventKind::Release {
            return EditorOutcome::Continue;
        }

        if key.code == KeyCode::Esc {
            self.capturing_key = None;
            self.message = None;
            return EditorOutcome::Continue;
        }

        let Some(field) = self.capturing_key else {
            return EditorOutcome::Continue;
        };

        match binding_from_key_event(&key) {
            Ok(binding) => {
                if self.bind_key(field, binding) {
                    self.capturing_key = None;
                }
            }
            Err(CaptureError::UnsupportedModifier) => {
                self.message = Some("Alt/Super are not supported".to_string());
            }
            Err(CaptureError::UnsupportedKey) => {
                self.message = Some("This key cannot be bound".to_string());
            }
        }

        EditorOutcome::Continue
    }

    fn handle_sidetone_edit(&mut self, key: KeyEvent) -> EditorOutcome {
        match key.code {
            KeyCode::Char(character) if character.is_ascii_digit() => {
                let buffer = if self.sidetone_fresh {
                    self.sidetone_fresh = false;
                    String::new()
                } else {
                    self.sidetone_buffer.clone()
                };

                let candidate = format!("{buffer}{character}");
                match candidate.parse::<u16>() {
                    Ok(value) if value <= u16::from(SIDETONE_MAX) => {
                        self.sidetone_buffer = candidate;
                        self.message = None;
                    }
                    _ => {
                        self.message =
                            Some(format!("Sidetone must be between 0 and {SIDETONE_MAX}"));
                    }
                }
                EditorOutcome::Continue
            }
            KeyCode::Backspace => {
                self.sidetone_buffer.pop();
                self.sidetone_fresh = false;
                self.message = None;
                EditorOutcome::Continue
            }
            KeyCode::Enter => {
                if self.commit_sidetone() {
                    self.next();
                }
                EditorOutcome::Continue
            }
            KeyCode::Esc => {
                self.editing_sidetone = false;
                self.sidetone_fresh = false;
                self.sidetone_buffer.clear();
                self.message = None;
                EditorOutcome::Continue
            }
            KeyCode::F(2) => {
                if self.commit_sidetone() {
                    self.save()
                } else {
                    EditorOutcome::Continue
                }
            }
            _ => EditorOutcome::Continue,
        }
    }

    fn handle_presets_edit(&mut self, key: KeyEvent) -> EditorOutcome {
        if key.kind == KeyEventKind::Release {
            return EditorOutcome::Continue;
        }

        match key.code {
            KeyCode::Char(character)
                if character.is_ascii_digit() || character == ',' || character == ' ' =>
            {
                if self.presets_fresh {
                    if !character.is_ascii_digit() {
                        return EditorOutcome::Continue;
                    }
                    self.presets_fresh = false;
                    self.presets_buffer.clear();
                }
                self.presets_buffer.push(character);
                self.message = None;
                EditorOutcome::Continue
            }
            KeyCode::Backspace => {
                self.presets_buffer.pop();
                self.presets_fresh = false;
                self.message = None;
                EditorOutcome::Continue
            }
            KeyCode::Enter => {
                if self.commit_presets() {
                    self.next();
                }
                EditorOutcome::Continue
            }
            KeyCode::Esc => {
                self.editing_presets = false;
                self.presets_fresh = false;
                self.presets_buffer.clear();
                self.message = None;
                EditorOutcome::Continue
            }
            KeyCode::F(2) => {
                if self.commit_presets() {
                    self.save()
                } else {
                    EditorOutcome::Continue
                }
            }
            _ => EditorOutcome::Continue,
        }
    }

    /// Validate and store the preset edit buffer. Returns whether it was
    /// committed.
    fn commit_presets(&mut self) -> bool {
        match parse_presets(&self.presets_buffer) {
            Ok(presets) => {
                self.config.presets = presets;
                self.editing_presets = false;
                self.presets_fresh = false;
                self.message = None;
                true
            }
            Err(message) => {
                self.message = Some(message.to_string());
                false
            }
        }
    }

    /// Validate and store the sidetone edit buffer. Returns whether it was
    /// committed.
    fn commit_sidetone(&mut self) -> bool {
        match self.sidetone_buffer.parse::<u16>() {
            Ok(value) if value <= u16::from(SIDETONE_MAX) => {
                self.config.default_sidetone = value as u8;
                self.editing_sidetone = false;
                self.sidetone_fresh = false;
                self.message = None;
                true
            }
            _ => {
                self.message = Some(format!("Sidetone must be between 0 and {SIDETONE_MAX}"));
                false
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureError {
    UnsupportedModifier,
    UnsupportedKey,
}

fn binding_from_key_event(key: &KeyEvent) -> Result<KeyBinding, CaptureError> {
    let modifiers = key.modifiers;
    if modifiers.intersects(
        KeyModifiers::ALT | KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META,
    ) {
        return Err(CaptureError::UnsupportedModifier);
    }

    let ctrl = modifiers.contains(KeyModifiers::CONTROL);

    match key.code {
        KeyCode::Char(character) => {
            if ctrl {
                if character == ' '
                    || is_forbidden_binding_char(character)
                    || (modifiers.contains(KeyModifiers::SHIFT) && !character.is_alphabetic())
                {
                    return Err(CaptureError::UnsupportedKey);
                }
                Ok(KeyBinding::Ctrl(normalise_char(character)))
            } else if character != ' ' && is_forbidden_binding_char(character) {
                Err(CaptureError::UnsupportedKey)
            } else {
                Ok(KeyBinding::from_char(character))
            }
        }
        KeyCode::F(number) if !ctrl && (1..=12).contains(&number) => {
            Ok(KeyBinding::Special(SpecialKey::F(number)))
        }
        KeyCode::Enter if !ctrl => Ok(KeyBinding::Special(SpecialKey::Enter)),
        KeyCode::Tab if !ctrl => Ok(KeyBinding::Special(SpecialKey::Tab)),
        KeyCode::BackTab if !ctrl => Ok(KeyBinding::Special(SpecialKey::BackTab)),
        KeyCode::Backspace if !ctrl => Ok(KeyBinding::Special(SpecialKey::Backspace)),
        KeyCode::Delete if !ctrl => Ok(KeyBinding::Special(SpecialKey::Delete)),
        KeyCode::Insert if !ctrl => Ok(KeyBinding::Special(SpecialKey::Insert)),
        KeyCode::Home if !ctrl => Ok(KeyBinding::Special(SpecialKey::Home)),
        KeyCode::End if !ctrl => Ok(KeyBinding::Special(SpecialKey::End)),
        KeyCode::PageUp if !ctrl => Ok(KeyBinding::Special(SpecialKey::PageUp)),
        KeyCode::PageDown if !ctrl => Ok(KeyBinding::Special(SpecialKey::PageDown)),
        KeyCode::Left if !ctrl => Ok(KeyBinding::Special(SpecialKey::Left)),
        KeyCode::Right if !ctrl => Ok(KeyBinding::Special(SpecialKey::Right)),
        KeyCode::Up if !ctrl => Ok(KeyBinding::Special(SpecialKey::Up)),
        KeyCode::Down if !ctrl => Ok(KeyBinding::Special(SpecialKey::Down)),
        KeyCode::Esc if !ctrl => Ok(KeyBinding::Special(SpecialKey::Esc)),
        _ => Err(CaptureError::UnsupportedKey),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::KeyConfig;
    use crate::keybinding::SpecialKey;
    use crossterm::event::{KeyEvent, KeyModifiers};

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn character(value: char) -> KeyEvent {
        press(KeyCode::Char(value))
    }

    fn ch(character: char) -> KeyBinding {
        KeyBinding::Char(character)
    }

    fn editor() -> ConfigEditor {
        ConfigEditor::new(Config::default())
    }

    fn select(editor: &mut ConfigEditor, row: Row) {
        editor.selected = ConfigEditor::rows()
            .iter()
            .position(|candidate| *candidate == row)
            .expect("row exists");
    }

    // -- construction and navigation --------------------------------------

    #[test]
    fn new_editor_starts_on_the_default_sidetone_row() {
        let editor = editor();

        assert_eq!(editor.selected_row(), Row::DefaultSidetone);
        assert!(!editor.is_dirty());
        assert!(!editor.is_editing_sidetone());
        assert_eq!(editor.message, None);
    }

    #[test]
    fn rows_are_in_the_expected_order() {
        let rows = ConfigEditor::rows();

        assert_eq!(rows[0], Row::DefaultSidetone);
        assert_eq!(rows[1], Row::Presets);
        assert_eq!(rows[2], Row::Key(KeyField::Dec1));
        assert_eq!(rows[2 + KeyField::ALL.len()], Row::Save);
        assert_eq!(rows[3 + KeyField::ALL.len()], Row::Cancel);
        for (index, field) in KeyField::ALL.iter().enumerate() {
            assert_eq!(rows[index + 2], Row::Key(*field));
        }
        assert!(rows.contains(&Row::Key(KeyField::Help)));
    }

    #[test]
    fn help_field_is_offered_between_verbose_and_quit() {
        let rows = ConfigEditor::rows();
        let help = rows
            .iter()
            .position(|row| *row == Row::Key(KeyField::Help))
            .expect("help row");
        let verbose = rows
            .iter()
            .position(|row| *row == Row::Key(KeyField::Verbose))
            .expect("verbose row");
        let quit = rows
            .iter()
            .position(|row| *row == Row::Key(KeyField::Quit))
            .expect("quit row");

        assert_eq!(help, verbose + 1);
        assert_eq!(quit, help + 1);
    }

    #[test]
    fn down_moves_to_the_next_row() {
        let mut editor = editor();

        editor.handle_key(press(KeyCode::Down));
        assert_eq!(editor.selected_row(), Row::Presets);

        editor.handle_key(press(KeyCode::Down));
        assert_eq!(editor.selected_row(), Row::Key(KeyField::Dec1));
    }

    #[test]
    fn up_wraps_to_the_last_row() {
        let mut editor = editor();

        editor.handle_key(press(KeyCode::Up));

        assert_eq!(editor.selected_row(), Row::Cancel);
    }

    #[test]
    fn down_wraps_to_the_first_row() {
        let mut editor = editor();
        select(&mut editor, Row::Cancel);

        editor.handle_key(press(KeyCode::Down));

        assert_eq!(editor.selected_row(), Row::DefaultSidetone);
    }

    #[test]
    fn tab_and_backtab_navigate() {
        let mut editor = editor();

        editor.handle_key(press(KeyCode::Tab));
        assert_eq!(editor.selected_row(), Row::Presets);

        editor.handle_key(press(KeyCode::Tab));
        assert_eq!(editor.selected_row(), Row::Key(KeyField::Dec1));

        editor.handle_key(press(KeyCode::BackTab));
        assert_eq!(editor.selected_row(), Row::Presets);

        editor.handle_key(press(KeyCode::BackTab));
        assert_eq!(editor.selected_row(), Row::DefaultSidetone);

        editor.handle_key(press(KeyCode::BackTab));
        assert_eq!(editor.selected_row(), Row::Cancel);
    }

    #[test]
    fn home_and_end_jump_to_the_edges() {
        let mut editor = editor();

        editor.handle_key(press(KeyCode::End));
        assert_eq!(editor.selected_row(), Row::Cancel);

        editor.handle_key(press(KeyCode::Home));
        assert_eq!(editor.selected_row(), Row::DefaultSidetone);
    }

    #[test]
    fn page_keys_move_by_a_fixed_step_and_clamp_without_wrapping() {
        let mut editor = editor();
        let last = ConfigEditor::rows().len() - 1;

        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(editor.selected(), PAGE_STEP);
        editor.handle_key(press(KeyCode::PageDown));
        assert_eq!(editor.selected(), PAGE_STEP * 2);
        for _ in 0..10 {
            editor.handle_key(press(KeyCode::PageDown));
        }
        assert_eq!(editor.selected(), last);

        editor.handle_key(press(KeyCode::PageUp));
        assert_eq!(editor.selected(), last.saturating_sub(PAGE_STEP));
        for _ in 0..10 {
            editor.handle_key(press(KeyCode::PageUp));
        }
        assert_eq!(editor.selected(), 0);
    }

    #[test]
    fn page_keys_are_ignored_while_editing_values() {
        let mut sidetone_editor = editor();
        sidetone_editor.handle_key(character('9'));
        assert!(sidetone_editor.is_editing_sidetone());

        for code in [KeyCode::PageDown, KeyCode::PageUp] {
            assert_eq!(
                sidetone_editor.handle_key(press(code)),
                EditorOutcome::Continue
            );
            assert!(sidetone_editor.is_editing_sidetone());
            assert_eq!(sidetone_editor.sidetone_buffer(), "9");
            assert_eq!(sidetone_editor.selected(), 0);
        }

        let mut presets_editor = editor();
        select(&mut presets_editor, Row::Presets);
        presets_editor.handle_key(press(KeyCode::Enter));
        for code in [KeyCode::PageDown, KeyCode::PageUp] {
            assert_eq!(
                presets_editor.handle_key(press(code)),
                EditorOutcome::Continue
            );
            assert!(presets_editor.is_editing_presets());
            assert_eq!(presets_editor.presets_buffer(), "0,32,64,96,128");
            assert_eq!(presets_editor.selected_row(), Row::Presets);
        }
    }

    // -- keybindings -------------------------------------------------------

    #[test]
    fn typing_a_character_rebinds_the_selected_key() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Dec1));

        editor.handle_key(character('z'));

        assert_eq!(editor.config.keys.dec1, ch('z'));
        assert!(editor.is_dirty());
    }

    #[test]
    fn help_key_can_be_rebound() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Help));

        editor.handle_key(character('g'));

        assert_eq!(editor.config.keys.help, ch('g'));
        assert_eq!(editor.message, None);
        assert!(editor.is_dirty());
    }

    #[test]
    fn help_key_can_be_captured() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Help));
        editor.handle_key(press(KeyCode::Enter));

        editor.handle_key(press(KeyCode::F(3)));

        assert_eq!(editor.capturing_key(), None);
        assert_eq!(
            editor.config.keys.help,
            KeyBinding::Special(SpecialKey::F(3))
        );
    }

    #[test]
    fn uppercase_input_is_lowercased() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Inc1));

        editor.handle_key(character('X'));

        assert_eq!(editor.config.keys.inc1, ch('x'));
    }

    #[test]
    fn space_can_be_bound_to_a_key() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Full));

        editor.handle_key(character(' '));

        assert_eq!(
            editor.config.keys.full,
            KeyBinding::Special(SpecialKey::Space)
        );
    }

    #[test]
    fn control_characters_are_ignored() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Dec1));

        editor.handle_key(character('\u{1}'));

        assert_eq!(editor.config.keys.dec1, ch('a'));
        assert!(!editor.is_dirty());
    }

    #[test]
    fn other_bindings_are_untouched_by_a_rebind() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Dec1));

        editor.handle_key(character('z'));

        assert_eq!(editor.config.keys.dec10, ch('s'));
        assert_eq!(editor.config.keys.inc1, ch('d'));
    }

    #[test]
    fn enter_on_a_key_row_starts_capture() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Dec1));

        let outcome = editor.handle_key(press(KeyCode::Enter));

        assert_eq!(outcome, EditorOutcome::Continue);
        assert_eq!(editor.capturing_key(), Some(KeyField::Dec1));
        assert_eq!(editor.selected_row(), Row::Key(KeyField::Dec1));
    }

    #[test]
    fn duplicate_bindings_are_swapped() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Quit));

        editor.handle_key(character('a'));

        assert_eq!(editor.config.keys.quit, ch('a'));
        assert_eq!(editor.config.keys.dec1, ch('q'));
        assert_eq!(editor.message.as_deref(), Some("Swapped with dec1"));
        assert!(editor.is_dirty());
    }

    #[test]
    fn typing_the_same_binding_is_a_noop() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Dec1));

        editor.handle_key(character('a'));

        assert_eq!(editor.config.keys.dec1, ch('a'));
        assert_eq!(editor.message, None);
        assert!(!editor.is_dirty());
    }

    #[test]
    fn capture_binds_special_keys_and_ends_capture() {
        for (code, expected) in [
            (KeyCode::Tab, SpecialKey::Tab),
            (KeyCode::Enter, SpecialKey::Enter),
            (KeyCode::Backspace, SpecialKey::Backspace),
        ] {
            let mut editor = editor();
            select(&mut editor, Row::Key(KeyField::Dec1));
            editor.handle_key(press(KeyCode::Enter));

            let outcome = editor.handle_key(press(code));

            assert_eq!(outcome, EditorOutcome::Continue);
            assert_eq!(editor.capturing_key(), None);
            assert_eq!(editor.config.keys.dec1, KeyBinding::Special(expected));
            assert!(!editor.is_editing_sidetone());
        }
    }

    #[test]
    fn capture_binds_function_keys_without_triggering_save() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Full));
        editor.handle_key(press(KeyCode::Enter));

        let outcome = editor.handle_key(press(KeyCode::F(2)));

        assert_eq!(outcome, EditorOutcome::Continue);
        assert_eq!(editor.capturing_key(), None);
        assert_eq!(
            editor.config.keys.full,
            KeyBinding::Special(SpecialKey::F(2))
        );

        // A second F2, now outside capture, saves as usual.
        match editor.handle_key(press(KeyCode::F(2))) {
            EditorOutcome::Save(config) => {
                assert_eq!(config.keys.full, KeyBinding::Special(SpecialKey::F(2)))
            }
            other => panic!("expected Save, got {other:?}"),
        }
    }

    #[test]
    fn capture_binds_ctrl_and_space() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Config));
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL));
        assert_eq!(editor.config.keys.config, KeyBinding::Ctrl('n'));

        select(&mut editor, Row::Key(KeyField::Full));
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(character(' '));
        assert_eq!(
            editor.config.keys.full,
            KeyBinding::Special(SpecialKey::Space)
        );
    }

    #[test]
    fn capture_swaps_duplicate_bindings() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Quit));
        editor.handle_key(press(KeyCode::Enter));

        editor.handle_key(character('a'));

        assert_eq!(editor.capturing_key(), None);
        assert_eq!(editor.config.keys.quit, ch('a'));
        assert_eq!(editor.config.keys.dec1, ch('q'));
        assert_eq!(editor.message.as_deref(), Some("Swapped with dec1"));
    }

    #[test]
    fn escape_cancels_capture_without_closing_the_modal() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Dec1));
        editor.handle_key(press(KeyCode::Enter));

        let outcome = editor.handle_key(press(KeyCode::Esc));

        assert_eq!(outcome, EditorOutcome::Continue);
        assert_eq!(editor.capturing_key(), None);
        assert_eq!(editor.config.keys.dec1, ch('a'));
        assert_eq!(editor.message, None);
        assert_eq!(
            editor.handle_key(press(KeyCode::Esc)),
            EditorOutcome::Cancel
        );
    }

    #[test]
    fn capture_rejects_alt_and_super_with_a_message() {
        for modifiers in [KeyModifiers::ALT, KeyModifiers::SUPER] {
            let mut editor = editor();
            select(&mut editor, Row::Key(KeyField::Dec1));
            editor.handle_key(press(KeyCode::Enter));

            editor.handle_key(KeyEvent::new(KeyCode::Char('x'), modifiers));

            assert_eq!(editor.config.keys.dec1, ch('a'));
            assert_eq!(editor.capturing_key(), Some(KeyField::Dec1));
            assert_eq!(
                editor.message.as_deref(),
                Some("Alt/Super are not supported")
            );
            assert!(!editor.is_dirty());
        }
    }

    #[test]
    fn capture_rejects_reserved_keys_and_stays_active() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Quit));
        editor.handle_key(press(KeyCode::Enter));

        editor.handle_key(press(KeyCode::Left));

        assert_eq!(editor.config.keys.quit, ch('q'));
        assert_eq!(editor.capturing_key(), Some(KeyField::Quit));
        assert_eq!(
            editor.message.as_deref(),
            Some("quit: 'left' is reserved for a fixed shortcut")
        );
    }

    #[test]
    fn capture_ignores_release_events() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Dec1));
        editor.handle_key(press(KeyCode::Enter));

        editor.handle_key(KeyEvent {
            code: KeyCode::Char('z'),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
            state: crossterm::event::KeyEventState::NONE,
        });

        assert_eq!(editor.capturing_key(), Some(KeyField::Dec1));
        assert_eq!(editor.config.keys.dec1, ch('a'));
    }

    #[test]
    fn reserved_shortcut_keys_are_rejected() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Quit));

        editor.handle_key(character('j'));

        assert_eq!(editor.config.keys.quit, ch('q'));
        assert_eq!(
            editor.message.as_deref(),
            Some("quit: 'j' is reserved for a fixed shortcut")
        );
        assert!(!editor.is_dirty());
    }

    #[test]
    fn plus_and_minus_are_reserved_in_the_config_editor() {
        for (key, message) in [
            ('+', "quit: '+' is reserved for a fixed shortcut"),
            ('-', "quit: '-' is reserved for a fixed shortcut"),
        ] {
            let mut editor = editor();
            select(&mut editor, Row::Key(KeyField::Quit));

            editor.handle_key(character(key));

            assert_eq!(editor.config.keys.quit, ch('q'));
            assert_eq!(editor.message.as_deref(), Some(message));
            assert!(!editor.is_dirty());
        }
    }

    #[test]
    fn a_valid_rebind_clears_a_swap_message() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Quit));

        editor.handle_key(character('a'));
        assert_eq!(editor.message.as_deref(), Some("Swapped with dec1"));

        editor.handle_key(character('z'));

        assert_eq!(editor.config.keys.quit, ch('z'));
        assert_eq!(editor.message, None);
    }

    #[test]
    fn an_invalid_config_cannot_be_saved() {
        let mut config = Config::default();
        config.keys.dec10 = ch('a');
        let mut editor = ConfigEditor::new(config);

        assert_eq!(
            editor.message.as_deref(),
            Some("dec10: 'a' is already bound to dec1")
        );
        assert_eq!(
            editor.handle_key(press(KeyCode::F(2))),
            EditorOutcome::Continue
        );
        assert!(editor.message.is_some());
    }

    #[test]
    fn fixing_one_conflict_keeps_other_conflicts_visible() {
        let config = Config {
            keys: KeyConfig {
                dec1: ch('h'),
                ..KeyConfig::default()
            },
            ..Config::default()
        };
        let mut editor = ConfigEditor::new(config);

        select(&mut editor, Row::Key(KeyField::Dec10));
        editor.handle_key(character('z'));
        assert_eq!(
            editor.message.as_deref(),
            Some("dec1: 'h' is reserved for a fixed shortcut")
        );

        select(&mut editor, Row::Key(KeyField::Dec1));
        editor.handle_key(character('b'));
        assert_eq!(editor.message, None);
    }

    #[test]
    fn fixing_a_loaded_conflict_allows_saving() {
        let mut config = Config::default();
        config.keys.dec10 = ch('a');
        let mut editor = ConfigEditor::new(config);

        select(&mut editor, Row::Key(KeyField::Dec10));
        editor.handle_key(character('z'));

        assert_eq!(
            editor.handle_key(press(KeyCode::F(2))),
            EditorOutcome::Save(editor.config.clone())
        );
    }

    // -- default sidetone --------------------------------------------------

    #[test]
    fn typing_a_digit_starts_editing_the_sidetone() {
        let mut editor = editor();

        editor.handle_key(character('6'));

        assert!(editor.is_editing_sidetone());
        assert_eq!(editor.sidetone_buffer(), "6");
    }

    #[test]
    fn digits_build_a_multi_digit_sidetone() {
        let mut editor = editor();

        for value in ['1', '2', '8'] {
            editor.handle_key(character(value));
        }

        assert_eq!(editor.sidetone_buffer(), "128");
    }

    #[test]
    fn out_of_range_digits_are_rejected() {
        let mut editor = editor();

        for value in ['1', '2', '9'] {
            editor.handle_key(character(value));
        }

        assert_eq!(editor.sidetone_buffer(), "12");
        assert_eq!(
            editor.message.as_deref(),
            Some("Sidetone must be between 0 and 128")
        );
    }

    #[test]
    fn backspace_removes_the_last_digit() {
        let mut editor = editor();

        for value in ['1', '2', '8'] {
            editor.handle_key(character(value));
        }
        editor.handle_key(press(KeyCode::Backspace));

        assert_eq!(editor.sidetone_buffer(), "12");
    }

    #[test]
    fn enter_commits_the_sidetone_and_advances() {
        let mut editor = editor();

        for value in ['6', '4'] {
            editor.handle_key(character(value));
        }
        editor.handle_key(press(KeyCode::Enter));

        assert_eq!(editor.config.default_sidetone, 64);
        assert!(!editor.is_editing_sidetone());
        assert_eq!(editor.selected_row(), Row::Presets);
        assert!(editor.is_dirty());
    }

    #[test]
    fn enter_with_an_empty_buffer_is_rejected() {
        let mut editor = editor();
        select(&mut editor, Row::DefaultSidetone);
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Backspace));
        editor.handle_key(press(KeyCode::Enter));

        assert_eq!(
            editor.message.as_deref(),
            Some("Sidetone must be between 0 and 128")
        );
        assert!(editor.is_editing_sidetone());
    }

    #[test]
    fn escape_cancels_an_edit_without_changing_the_value() {
        let mut editor = editor();

        editor.handle_key(character('9'));
        editor.handle_key(press(KeyCode::Esc));

        assert_eq!(editor.config.default_sidetone, 0);
        assert!(!editor.is_editing_sidetone());
        assert!(!editor.is_dirty());
    }

    #[test]
    fn typing_after_enter_replaces_the_prefilled_value() {
        let mut editor = editor();
        editor.config.default_sidetone = 64;
        select(&mut editor, Row::DefaultSidetone);

        editor.handle_key(press(KeyCode::Enter));
        assert_eq!(editor.sidetone_buffer(), "64");

        editor.handle_key(character('2'));
        assert_eq!(editor.sidetone_buffer(), "2");
    }

    #[test]
    fn zero_is_a_valid_sidetone() {
        let mut editor = editor();
        editor.config.default_sidetone = 64;

        editor.handle_key(character('0'));
        editor.handle_key(press(KeyCode::Enter));

        assert_eq!(editor.config.default_sidetone, 0);
    }

    // -- sidetone presets --------------------------------------------------

    #[test]
    fn enter_on_the_presets_row_prefills_the_comma_separated_list() {
        let mut editor = editor();
        select(&mut editor, Row::Presets);

        editor.handle_key(press(KeyCode::Enter));

        assert!(editor.is_editing_presets());
        assert_eq!(editor.presets_buffer(), "0,32,64,96,128");
    }

    #[test]
    fn typing_a_digit_starts_editing_the_presets() {
        let mut editor = editor();
        select(&mut editor, Row::Presets);

        editor.handle_key(character('2'));

        assert!(editor.is_editing_presets());
        assert_eq!(editor.presets_buffer(), "2");
    }

    #[test]
    fn presets_edit_accepts_a_valid_comma_separated_list() {
        let mut editor = editor();
        select(&mut editor, Row::Presets);

        for typed in "1, 20,30,40,120".chars() {
            editor.handle_key(character(typed));
        }
        editor.handle_key(press(KeyCode::Enter));

        assert_eq!(editor.config.presets, [1, 20, 30, 40, 120]);
        assert!(!editor.is_editing_presets());
        assert_eq!(editor.selected_row(), Row::Key(KeyField::Dec1));
        assert_eq!(editor.message, None);
        assert!(editor.is_dirty());
    }

    #[test]
    fn typing_after_enter_replaces_the_prefilled_presets() {
        let mut editor = editor();
        select(&mut editor, Row::Presets);
        editor.handle_key(press(KeyCode::Enter));

        editor.handle_key(character('1'));
        assert_eq!(editor.presets_buffer(), "1");
        editor.handle_key(character(','));
        editor.handle_key(character('2'));
        assert_eq!(editor.presets_buffer(), "1,2");
    }

    #[test]
    fn presets_edit_rejects_invalid_lists_and_stays_active() {
        for invalid in ["0,1,2,3,129", "0,1,2,3", "0,1,2,3,4,5", "0,,2,3,4"] {
            let mut editor = editor();
            select(&mut editor, Row::Presets);
            editor.handle_key(press(KeyCode::Enter));

            // Replace the prefilled list with the invalid candidate.
            for typed in invalid.chars() {
                editor.handle_key(character(typed));
            }
            let outcome = editor.handle_key(press(KeyCode::Enter));

            assert_eq!(outcome, EditorOutcome::Continue, "{invalid:?}");
            assert!(editor.is_editing_presets(), "{invalid:?}");
            assert_eq!(
                editor.message.as_deref(),
                Some("Presets must be 5 numbers between 0 and 128"),
                "{invalid:?}"
            );
            assert_eq!(editor.config.presets, [0, 32, 64, 96, 128]);
            assert!(!editor.is_dirty());
        }
    }

    #[test]
    fn backspace_edits_the_presets_buffer() {
        let mut editor = editor();
        select(&mut editor, Row::Presets);
        for typed in "0,16,32,64,120".chars() {
            editor.handle_key(character(typed));
        }

        editor.handle_key(press(KeyCode::Backspace));

        assert_eq!(editor.presets_buffer(), "0,16,32,64,12");
    }

    #[test]
    fn escape_cancels_a_presets_edit_without_closing_the_form() {
        let mut editor = editor();
        select(&mut editor, Row::Presets);
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(character('9'));

        let outcome = editor.handle_key(press(KeyCode::Esc));

        assert_eq!(outcome, EditorOutcome::Continue);
        assert_eq!(editor.config.presets, [0, 32, 64, 96, 128]);
        assert!(!editor.is_editing_presets());
        assert_eq!(editor.selected_row(), Row::Presets);
        assert!(!editor.is_dirty());
    }

    #[test]
    fn f2_commits_and_saves_a_valid_presets_edit() {
        let mut editor = editor();
        select(&mut editor, Row::Presets);
        for typed in "0,16,32,64,120".chars() {
            editor.handle_key(character(typed));
        }

        match editor.handle_key(press(KeyCode::F(2))) {
            EditorOutcome::Save(config) => assert_eq!(config.presets, [0, 16, 32, 64, 120]),
            other => panic!("expected Save, got {other:?}"),
        }
    }

    #[test]
    fn f2_does_not_save_an_invalid_presets_edit() {
        let mut editor = editor();
        select(&mut editor, Row::Presets);
        for typed in "0,16,32".chars() {
            editor.handle_key(character(typed));
        }

        assert_eq!(
            editor.handle_key(press(KeyCode::F(2))),
            EditorOutcome::Continue
        );
        assert!(editor.is_editing_presets());
        assert!(editor.message.is_some());
    }

    // -- save and cancel ---------------------------------------------------

    #[test]
    fn save_row_returns_the_edited_config() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Dec1));
        editor.handle_key(character('z'));
        select(&mut editor, Row::Save);

        let outcome = editor.handle_key(press(KeyCode::Enter));

        match outcome {
            EditorOutcome::Save(config) => assert_eq!(config.keys.dec1, ch('z')),
            other => panic!("expected Save, got {other:?}"),
        }
    }

    #[test]
    fn cancel_row_returns_cancel() {
        let mut editor = editor();
        select(&mut editor, Row::Cancel);

        assert_eq!(
            editor.handle_key(press(KeyCode::Enter)),
            EditorOutcome::Cancel
        );
    }

    #[test]
    fn escape_returns_cancel_from_the_form() {
        assert_eq!(
            editor().handle_key(press(KeyCode::Esc)),
            EditorOutcome::Cancel
        );
    }

    #[test]
    fn f2_saves_from_the_form() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Dec1));
        editor.handle_key(character('z'));

        match editor.handle_key(press(KeyCode::F(2))) {
            EditorOutcome::Save(config) => assert_eq!(config.keys.dec1, ch('z')),
            other => panic!("expected Save, got {other:?}"),
        }
    }

    #[test]
    fn f2_commits_an_in_progress_sidetone_edit() {
        let mut editor = editor();

        for value in ['6', '4'] {
            editor.handle_key(character(value));
        }

        match editor.handle_key(press(KeyCode::F(2))) {
            EditorOutcome::Save(config) => assert_eq!(config.default_sidetone, 64),
            other => panic!("expected Save, got {other:?}"),
        }
    }

    #[test]
    fn f2_does_not_save_an_invalid_sidetone_edit() {
        let mut editor = editor();
        // Enter prefills the current value; clear it so the buffer is invalid.
        editor.handle_key(press(KeyCode::Enter));
        editor.handle_key(press(KeyCode::Backspace));

        assert_eq!(
            editor.handle_key(press(KeyCode::F(2))),
            EditorOutcome::Continue
        );
        assert!(editor.is_editing_sidetone());
        assert!(editor.message.is_some());
    }

    #[test]
    fn space_activates_save_and_cancel_rows() {
        let mut editor = editor();
        select(&mut editor, Row::Save);
        assert!(matches!(
            editor.handle_key(character(' ')),
            EditorOutcome::Save(_)
        ));

        select(&mut editor, Row::Cancel);
        assert_eq!(editor.handle_key(character(' ')), EditorOutcome::Cancel);
    }

    #[test]
    fn dirty_tracking_compares_against_the_original() {
        let mut editor = editor();
        select(&mut editor, Row::Key(KeyField::Dec1));

        editor.handle_key(character('z'));
        assert!(editor.is_dirty());

        editor.handle_key(character('a'));
        assert!(!editor.is_dirty());
    }
}
