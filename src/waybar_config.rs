//! Safe, user-level Waybar configuration installer.
//!
//! The package installation hook runs as root and therefore must never touch
//! a user's Waybar configuration. Instead, this module implements
//! `headset-tui --install-waybar-config`, which is run by the user, edits the
//! user's own config file atomically, keeps a `.bak` copy, and never kills or
//! restarts Waybar processes.

use std::env;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Waybar module name used in `modules-*` arrays and the root config object.
pub const MODULE_NAME: &str = "custom/headsetcontrol";

const BINARY_PATH: &str = "/usr/bin/headset-tui";

/// Result of an installation run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The module definition and `modules-right` entry already exist.
    AlreadyConfigured,
    /// The configuration file was changed.
    Updated {
        added_definition: bool,
        added_to_modules_right: bool,
        has_modules_right: bool,
    },
}

/// Errors that can happen while installing the Waybar configuration.
#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    InvalidJsonc(String),
    InvalidTerminal,
    NoHome,
    NoTerminal,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(err) => write!(f, "{err}"),
            Error::InvalidJsonc(message) => write!(f, "invalid Waybar config: {message}"),
            Error::InvalidTerminal => write!(f, "the terminal command contains unsafe characters"),
            Error::NoHome => write!(f, "could not determine the configuration directory"),
            Error::NoTerminal => write!(
                f,
                "neither alacritty nor kitty was found and $TERMINAL is not set"
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Self {
        Error::Io(err)
    }
}

/// Find the Waybar config and install the module into it.
///
/// Returns `Ok(None)` when no Waybar config exists. In that case nothing is
/// created or changed.
pub fn install_default() -> Result<Option<(Outcome, PathBuf)>, Error> {
    let Some(path) = find_config()? else {
        return Ok(None);
    };
    let terminal = detect_terminal()?;
    let outcome = install_in_file(&path, &terminal)?;
    Ok(Some((outcome, path)))
}

fn find_config() -> Result<Option<PathBuf>, Error> {
    let base = dirs::config_dir().ok_or(Error::NoHome)?;
    let waybar = base.join("waybar");
    for name in ["config.jsonc", "config.json", "config"] {
        let candidate = waybar.join(name);
        if candidate.is_file() {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

fn has_executable(name: &str) -> bool {
    let Some(paths) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&paths).any(|directory| {
        let candidate = directory.join(name);
        fs::metadata(&candidate)
            .is_ok_and(|metadata| metadata.is_file() && is_executable(&metadata))
    })
}

#[cfg(unix)]
fn is_executable(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_metadata: &fs::Metadata) -> bool {
    true
}

fn detect_terminal() -> Result<String, Error> {
    if has_executable("alacritty") {
        return Ok("alacritty -e".to_string());
    }
    if has_executable("kitty") {
        return Ok("kitty".to_string());
    }
    if let Some(terminal) = env::var_os("TERMINAL") {
        let terminal = terminal.to_string_lossy().trim().to_string();
        if !terminal.is_empty() {
            validate_terminal(&terminal)?;
            return Ok(terminal);
        }
    }
    Err(Error::NoTerminal)
}

fn validate_terminal(terminal: &str) -> Result<(), Error> {
    if terminal
        .chars()
        .any(|character| character.is_control() || matches!(character, '"' | '\\'))
    {
        Err(Error::InvalidTerminal)
    } else {
        Ok(())
    }
}

fn module_definition(terminal: &str) -> String {
    format!(
        "  \"{MODULE_NAME}\": {{
    \"exec\": \"{BINARY_PATH} --waybar-status\",
    \"return-type\": \"json\",
    \"interval\": 10,
    \"format\": \"{{text}}\",
    \"tooltip\": true,
    \"on-click\": \"{terminal} {BINARY_PATH}\",
    \"on-right-click\": \"bash -c '{BINARY_PATH} --toggle-sidetone &'\",
    \"on-scroll-up\": \"bash -c '{BINARY_PATH} --increase 1 &'\",
    \"on-scroll-down\": \"bash -c '{BINARY_PATH} --decrease 1 &'\"
  }}"
    )
}

/// Edit `path` in place with the module definition for `terminal`.
pub fn install_in_file(path: &Path, terminal: &str) -> Result<Outcome, Error> {
    validate_terminal(terminal)?;

    // Follow symlinks so a dotfiles-managed config keeps its symlink.
    let canonical = fs::canonicalize(path)?;
    let input = fs::read_to_string(&canonical)?;
    let document = parse_document(&input)?;
    let root_has_members = document.analysis.root_close > document.analysis.root_open + 1;

    let mut edits: Vec<Edit> = Vec::new();
    let mut added_definition = false;
    let mut added_to_modules_right = false;

    if !document.analysis.has_definition {
        added_definition = true;
        let block = module_definition(terminal);
        let text = if root_has_members {
            format!("\n{block},")
        } else {
            format!("\n{block}\n")
        };
        edits.push(Edit {
            position: document.tokens[document.analysis.root_open].end,
            text,
        });
    }

    if let Some(open_index) = document.analysis.modules_right
        && !document.analysis.modules_right_contains_module
    {
        added_to_modules_right = true;
        let open = document.tokens[open_index];
        let close_index = document
            .matching
            .get(open_index)
            .and_then(|value| *value)
            .ok_or_else(|| Error::InvalidJsonc("unclosed modules-right array".to_string()))?;
        let empty = open_index + 1 >= close_index;
        let next_start = document
            .tokens
            .get(open_index + 1)
            .map_or(open.end, |token| token.start);
        let gap = input.get(open.end..next_start.max(open.end)).unwrap_or("");
        let indent = gap.rfind('\n').map(|newline| {
            gap[newline + 1..]
                .chars()
                .take_while(|character| matches!(character, ' ' | '\t'))
                .collect::<String>()
        });

        let text = match (empty, indent) {
            (true, Some(indent)) => format!("\n{indent}\"{MODULE_NAME}\""),
            (true, None) => format!("\"{MODULE_NAME}\""),
            (false, Some(indent)) => format!("\n{indent}\"{MODULE_NAME}\","),
            (false, None) => format!("\"{MODULE_NAME}\", "),
        };
        edits.push(Edit {
            position: open.end,
            text,
        });
    }

    if edits.is_empty() {
        return Ok(Outcome::AlreadyConfigured);
    }

    let mut updated = input;
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.position));
    for edit in edits {
        updated.insert_str(edit.position, &edit.text);
    }

    // Refuse to write a config that our own scanner cannot read back.
    parse_document(&updated)?;
    write_atomic(&canonical, &updated)?;

    Ok(Outcome::Updated {
        added_definition,
        added_to_modules_right,
        has_modules_right: document.analysis.modules_right.is_some(),
    })
}

struct Edit {
    position: usize,
    text: String,
}

fn write_atomic(path: &Path, content: &str) -> Result<(), Error> {
    let metadata = fs::metadata(path)?;
    let backup = with_suffix(path, ".bak");
    fs::copy(path, &backup)?;

    let temporary = with_suffix(path, &format!(".tmp.{}", std::process::id()));
    let result = (|| -> Result<(), io::Error> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::set_permissions(&temporary, metadata.permissions())?;
        fs::rename(&temporary, path)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(Error::Io)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    LeftBrace,
    RightBrace,
    LeftBracket,
    RightBracket,
    Colon,
    Comma,
    String,
    Other,
}

#[derive(Debug, Clone, Copy)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
}

struct Analysis {
    root_open: usize,
    root_close: usize,
    has_definition: bool,
    modules_right: Option<usize>,
    modules_right_contains_module: bool,
}

struct Document {
    tokens: Vec<Token>,
    matching: Vec<Option<usize>>,
    analysis: Analysis,
}

struct Member {
    key: String,
    value_index: usize,
}

fn parse_document(input: &str) -> Result<Document, Error> {
    let tokens = tokenize(input)?;
    let matching = matching_brackets(&tokens)?;
    let analysis = analyze(input, &tokens, &matching)?;
    Ok(Document {
        tokens,
        matching,
        analysis,
    })
}

fn tokenize(input: &str) -> Result<Vec<Token>, Error> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;

    while index < bytes.len() {
        let byte = bytes[index];
        match byte {
            b' ' | b'\t' | b'\r' | b'\n' => index += 1,
            0xEF if index == 0 && bytes.get(1) == Some(&0xBB) && bytes.get(2) == Some(&0xBF) => {
                index += 3;
            }
            b'/' if bytes.get(index + 1) == Some(&b'/') => {
                index += 2;
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index += 2;
                let mut closed = false;
                while index + 1 < bytes.len() {
                    if bytes[index] == b'*' && bytes[index + 1] == b'/' {
                        index += 2;
                        closed = true;
                        break;
                    }
                    index += 1;
                }
                if !closed {
                    return Err(Error::InvalidJsonc(
                        "unterminated block comment".to_string(),
                    ));
                }
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' => {
                let kind = match byte {
                    b'{' => Kind::LeftBrace,
                    b'}' => Kind::RightBrace,
                    b'[' => Kind::LeftBracket,
                    b']' => Kind::RightBracket,
                    b':' => Kind::Colon,
                    _ => Kind::Comma,
                };
                tokens.push(Token {
                    kind,
                    start: index,
                    end: index + 1,
                });
                index += 1;
            }
            b'"' => {
                let start = index;
                index += 1;
                let mut closed = false;
                while index < bytes.len() {
                    match bytes[index] {
                        b'\\' => index += 2,
                        b'"' => {
                            index += 1;
                            closed = true;
                            break;
                        }
                        _ => index += 1,
                    }
                }
                if !closed {
                    return Err(Error::InvalidJsonc("unterminated string".to_string()));
                }
                tokens.push(Token {
                    kind: Kind::String,
                    start,
                    end: index,
                });
            }
            _ => {
                let start = index;
                while index < bytes.len() {
                    let current = bytes[index];
                    if current.is_ascii_whitespace()
                        || matches!(current, b'{' | b'}' | b'[' | b']' | b':' | b',' | b'"')
                        || (current == b'/'
                            && matches!(bytes.get(index + 1), Some(b'/') | Some(b'*')))
                    {
                        break;
                    }
                    index += 1;
                }
                if index == start {
                    index += 1;
                } else {
                    tokens.push(Token {
                        kind: Kind::Other,
                        start,
                        end: index,
                    });
                }
            }
        }
    }

    Ok(tokens)
}

fn matching_brackets(tokens: &[Token]) -> Result<Vec<Option<usize>>, Error> {
    let mut matching = vec![None; tokens.len()];
    let mut stack: Vec<(usize, Kind)> = Vec::new();

    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::LeftBrace => stack.push((index, Kind::RightBrace)),
            Kind::LeftBracket => stack.push((index, Kind::RightBracket)),
            Kind::RightBrace | Kind::RightBracket => {
                let Some((open, expected)) = stack.pop() else {
                    return Err(Error::InvalidJsonc(format!(
                        "unmatched closing bracket at byte {}",
                        token.start
                    )));
                };
                if token.kind != expected {
                    return Err(Error::InvalidJsonc(format!(
                        "mismatched closing bracket at byte {}",
                        token.start
                    )));
                }
                matching[open] = Some(index);
            }
            _ => {}
        }
    }

    if let Some((open, _)) = stack.pop() {
        return Err(Error::InvalidJsonc(format!(
            "unclosed bracket at byte {}",
            tokens[open].start
        )));
    }

    Ok(matching)
}

fn analyze(input: &str, tokens: &[Token], matching: &[Option<usize>]) -> Result<Analysis, Error> {
    let Some(first) = tokens.first() else {
        return Err(Error::InvalidJsonc("config is empty".to_string()));
    };
    if first.kind != Kind::LeftBrace {
        return Err(Error::InvalidJsonc(
            "top-level value is not an object".to_string(),
        ));
    }
    let root_open = 0;
    let root_close = matching
        .first()
        .and_then(|value| *value)
        .ok_or_else(|| Error::InvalidJsonc("unclosed root object".to_string()))?;

    let mut has_definition = false;
    let mut modules_right = None;
    let mut modules_right_contains_module = false;

    for member in object_members(input, tokens, matching, root_open, root_close)? {
        if member.key == MODULE_NAME {
            has_definition = true;
        }
        if member.key == "modules-right" {
            let value = tokens
                .get(member.value_index)
                .ok_or_else(|| Error::InvalidJsonc("missing modules-right value".to_string()))?;
            if value.kind != Kind::LeftBracket {
                return Err(Error::InvalidJsonc(
                    "modules-right is not an array".to_string(),
                ));
            }
            modules_right = Some(member.value_index);
            modules_right_contains_module =
                array_contains_module(input, tokens, matching, member.value_index)?;
        }
    }

    Ok(Analysis {
        root_open,
        root_close,
        has_definition,
        modules_right,
        modules_right_contains_module,
    })
}

fn object_members(
    input: &str,
    tokens: &[Token],
    matching: &[Option<usize>],
    open: usize,
    close: usize,
) -> Result<Vec<Member>, Error> {
    let mut members = Vec::new();
    let mut index = open + 1;

    while index < close {
        let key_token = tokens
            .get(index)
            .ok_or_else(|| Error::InvalidJsonc("unexpected end of object".to_string()))?;
        if key_token.kind != Kind::String {
            return Err(Error::InvalidJsonc(format!(
                "expected object key at byte {}",
                key_token.start
            )));
        }
        let key: String = serde_json::from_str(&input[key_token.start..key_token.end])
            .map_err(|error| Error::InvalidJsonc(format!("invalid object key: {error}")))?;

        let colon_index = index + 1;
        if colon_index >= close
            || tokens.get(colon_index).map(|token| token.kind) != Some(Kind::Colon)
        {
            return Err(Error::InvalidJsonc(format!(
                "expected ':' after key at byte {}",
                key_token.start
            )));
        }
        let value_index = colon_index + 1;
        if value_index >= close {
            return Err(Error::InvalidJsonc(format!(
                "missing value for key at byte {}",
                key_token.start
            )));
        }

        let after_value = value_end(tokens, matching, value_index)?;
        members.push(Member { key, value_index });
        index = after_value;

        if index < close {
            if tokens[index].kind == Kind::Comma {
                index += 1;
            } else {
                return Err(Error::InvalidJsonc(format!(
                    "expected ',' before byte {}",
                    tokens[index].start
                )));
            }
        }
    }

    Ok(members)
}

fn value_end(tokens: &[Token], matching: &[Option<usize>], index: usize) -> Result<usize, Error> {
    let token = tokens
        .get(index)
        .ok_or_else(|| Error::InvalidJsonc("unexpected end of value".to_string()))?;
    match token.kind {
        Kind::LeftBrace | Kind::LeftBracket => {
            let close = matching
                .get(index)
                .and_then(|value| *value)
                .ok_or_else(|| Error::InvalidJsonc("unclosed value".to_string()))?;
            Ok(close + 1)
        }
        Kind::RightBrace | Kind::RightBracket | Kind::Colon | Kind::Comma => Err(
            Error::InvalidJsonc(format!("unexpected token at byte {}", token.start)),
        ),
        Kind::String | Kind::Other => Ok(index + 1),
    }
}

fn array_contains_module(
    input: &str,
    tokens: &[Token],
    matching: &[Option<usize>],
    open: usize,
) -> Result<bool, Error> {
    let close = matching
        .get(open)
        .and_then(|value| *value)
        .ok_or_else(|| Error::InvalidJsonc("unclosed modules-right array".to_string()))?;
    let mut index = open + 1;

    while index < close {
        let token = tokens[index];
        if token.kind == Kind::Comma {
            index += 1;
            continue;
        }
        if token.kind == Kind::String {
            let value: String = serde_json::from_str(&input[token.start..token.end])
                .map_err(|error| Error::InvalidJsonc(format!("invalid string: {error}")))?;
            if value == MODULE_NAME {
                return Ok(true);
            }
        }
        index = value_end(tokens, matching, index)?;
        if index < close {
            if tokens[index].kind == Kind::Comma {
                index += 1;
            } else {
                return Err(Error::InvalidJsonc(format!(
                    "expected ',' before byte {}",
                    tokens[index].start
                )));
            }
        }
    }

    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn install_with_terminal(contents: &str) -> (Outcome, String, PathBuf) {
        let directory = tempdir().unwrap();
        let path = directory.path().join("config.jsonc");
        fs::write(&path, contents).unwrap();
        let outcome = install_in_file(&path, "kitty").unwrap();
        let updated = fs::read_to_string(&path).unwrap();
        let backup = fs::read_to_string(directory.path().join("config.jsonc.bak")).unwrap();
        assert_eq!(backup, contents);
        (outcome, updated, path)
    }

    #[test]
    fn adds_module_to_multiline_config_and_keeps_comments() {
        let original = r#"{
  // keep this comment
  "layer": "top",
  "modules-right": [
    "clock",
    "cpu",
  ],
}
"#;
        let (outcome, updated, _) = install_with_terminal(original);

        assert_eq!(
            outcome,
            Outcome::Updated {
                added_definition: true,
                added_to_modules_right: true,
                has_modules_right: true,
            }
        );
        assert!(updated.contains("// keep this comment"));
        assert!(updated.contains("\"custom/headsetcontrol\": {"));
        assert!(updated.contains("\"exec\": \"/usr/bin/headset-tui --waybar-status\""));
        assert!(updated.contains("\"on-click\": \"kitty /usr/bin/headset-tui\""));
        assert!(updated.contains("  \"custom/headsetcontrol\": {"));
        assert!(updated.contains("\"modules-right\": [\n    \"custom/headsetcontrol\","));
        parse_document(&updated).unwrap();
    }

    #[test]
    fn adds_module_to_minified_config() {
        let original = r#"{"modules-right":["clock","cpu"],"layer":"top"}"#;
        let (_, updated, _) = install_with_terminal(original);

        assert!(updated.contains(r#""modules-right":["custom/headsetcontrol", "clock","cpu"]"#));
        assert!(updated.contains(r#""custom/headsetcontrol": {"#));
        parse_document(&updated).unwrap();
    }

    #[test]
    fn handles_empty_object_without_trailing_comma_or_modules_right() {
        let (outcome, updated, _) = install_with_terminal("{}\n");

        assert_eq!(
            outcome,
            Outcome::Updated {
                added_definition: true,
                added_to_modules_right: false,
                has_modules_right: false,
            }
        );
        assert!(updated.starts_with("{\n  \"custom/headsetcontrol\": {"));
        assert!(!updated.contains("  },\n"));
        parse_document(&updated).unwrap();
    }

    #[test]
    fn handles_empty_modules_right_array() {
        let original = r#"{"modules-right":[]}"#;
        let (outcome, updated, _) = install_with_terminal(original);

        assert_eq!(
            outcome,
            Outcome::Updated {
                added_definition: true,
                added_to_modules_right: true,
                has_modules_right: true,
            }
        );
        assert!(updated.contains(r#""modules-right":["custom/headsetcontrol"]"#));
        parse_document(&updated).unwrap();
    }

    #[test]
    fn adds_only_missing_modules_right_entry_when_definition_exists() {
        let original = r#"{
  "modules-right": ["clock"],
  "custom/headsetcontrol": { "exec": "old" }
}
"#;
        let (outcome, updated, _) = install_with_terminal(original);

        assert_eq!(
            outcome,
            Outcome::Updated {
                added_definition: false,
                added_to_modules_right: true,
                has_modules_right: true,
            }
        );
        assert!(updated.contains(r#""modules-right": ["custom/headsetcontrol", "clock"]"#));
        assert!(updated.contains(r#""custom/headsetcontrol": { "exec": "old" }"#));
        parse_document(&updated).unwrap();
    }

    #[test]
    fn already_configured_config_is_not_changed() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("config.jsonc");
        let original = r#"{
  "modules-right": ["custom/headsetcontrol"],
  "custom/headsetcontrol": { "exec": "headset-tui --waybar-status" }
}
"#;
        fs::write(&path, original).unwrap();

        let outcome = install_in_file(&path, "kitty").unwrap();

        assert_eq!(outcome, Outcome::AlreadyConfigured);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert!(!directory.path().join("config.jsonc.bak").exists());
    }

    #[test]
    fn invalid_jsonc_is_rejected_without_writing() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("config.jsonc");
        let original = "{ \"modules-right\": [ }";
        fs::write(&path, original).unwrap();

        let error = install_in_file(&path, "kitty").unwrap_err();

        assert!(matches!(error, Error::InvalidJsonc(_)));
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert!(!directory.path().join("config.jsonc.bak").exists());
    }

    #[test]
    fn unsafe_terminal_command_is_rejected() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("config.jsonc");
        fs::write(&path, "{}").unwrap();

        let error = install_in_file(&path, "kitty \"bad").unwrap_err();

        assert!(matches!(error, Error::InvalidTerminal));
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
    }
}
