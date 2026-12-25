//! Safe, user-level Waybar configuration installer.
use std::path::{Path, PathBuf};
use std::{env, fmt, fs, io};
pub const MODULE_NAME: &str = "custom/headsetcontrol";
const BINARY_PATH: &str = "/usr/bin/headset-tui";
const NO_TERMINAL: &str = "neither alacritty nor kitty was found and $TERMINAL is not set";
macro_rules! match_map { ($v:expr; $($p:pat $(if $g:expr)? => $e:expr),+ $(,)?) => { match $v { $($p $(if $g)? => $e),+ } }; }
macro_rules! decl { ($($item:item)*) => { $($item)* }; }
macro_rules! skip_if { ($($cond:expr => $action:expr);+ $(;)?) => { $(if $cond { $action; })+ }; }
decl! {
    #[derive(Debug, Clone, PartialEq, Eq)] pub enum Outcome { AlreadyConfigured, Updated { added_definition: bool, added_to_modules_right: bool, has_modules_right: bool } }
    impl Outcome { fn updated((added_definition, added_to_modules_right, has_modules_right): (bool, bool, bool)) -> Self { Self::Updated { added_definition, added_to_modules_right, has_modules_right } } }
    #[derive(Debug)] pub enum Error { Io(io::Error), InvalidJsonc(String), InvalidTerminal, NoHome, NoTerminal }
    #[derive(Debug, Clone, Copy, PartialEq, Eq)] enum Kind { LeftBrace, RightBrace, LeftBracket, RightBracket, Colon, Comma, String, Other }
    #[derive(Debug, Clone, Copy)] struct Token { kind: Kind, start: usize, end: usize }
    #[derive(Default)] struct Analysis { root_open: usize, root_close: usize, has_definition: bool, modules_right: Option<usize>, contains_module: bool }
    impl Analysis { fn new(root_close: usize) -> Self { Self { root_close, ..Default::default() } } }
    type Parsed = (Vec<Token>, Vec<Option<usize>>, Analysis);
    struct Member { key: String, value_index: usize }
    struct Parser<'a> { input: &'a str, tokens: &'a [Token], matching: &'a [Option<usize>] }
    impl<'a> Parser<'a> { fn new(input: &'a str, tokens: &'a [Token], matching: &'a [Option<usize>]) -> Self { Self { input, tokens, matching } } }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match_map! { self;
        Self::Io(err) => write!(f, "{err}"), Self::InvalidJsonc(message) => write!(f, "invalid Waybar config: {message}"),
        Self::InvalidTerminal => write!(f, "the terminal command contains unsafe characters"), Self::NoHome => write!(f, "could not determine the configuration directory"),
        Self::NoTerminal => write!(f, "{NO_TERMINAL}"), }
    }
}
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match_map! { self; Self::Io(err) => Some(err), _ => None }
    }
}
impl From<io::Error> for Error {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}
pub fn install_default() -> Result<Option<(Outcome, PathBuf)>, Error> {
    let Some(path) = find_config()? else {
        return Ok(None);
    };
    let terminal = detect_terminal()?;
    Ok(Some((install_in_file(&path, &terminal)?, path)))
}
fn find_config() -> Result<Option<PathBuf>, Error> {
    let waybar = dirs::config_dir().ok_or(Error::NoHome)?.join("waybar");
    let candidates = ["config.jsonc", "config.json", "config"].map(|name| waybar.join(name));
    Ok(candidates.into_iter().find(|path| path.is_file()))
}
fn has_executable(name: &str) -> bool {
    env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths)
            .any(|dir| fs::metadata(dir.join(name)).is_ok_and(|m| m.is_file() && is_executable(&m)))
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
    for (name, command) in [("alacritty", "alacritty -e"), ("kitty", "kitty")] {
        skip_if!(has_executable(name) => return Ok(command.to_string()));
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
    let safe_punctuation = |c: char| {
        matches!(
            c,
            ' ' | '_' | '-' | '.' | '/' | ':' | '@' | '+' | ',' | '=' | '%' | '~'
        )
    };
    let safe = !terminal.is_empty()
        && terminal == terminal.trim()
        && terminal
            .chars()
            .all(|c| c.is_alphanumeric() || safe_punctuation(c));
    safe.then_some(()).ok_or(Error::InvalidTerminal)
}
fn module_definition(terminal: &str) -> String {
    format!(
        "  \"{MODULE_NAME}\": {{\n    \"exec\": \"{BINARY_PATH} --waybar-status\",\n    \"return-type\": \"json\",\n    \"interval\": 10,\n    \"format\": \"{{text}}\",\n    \"tooltip\": true,\n    \"on-click\": \"{terminal} {BINARY_PATH}\",\n    \"on-right-click\": \"bash -c '{BINARY_PATH} --toggle-sidetone &'\",\n    \"on-scroll-up\": \"bash -c '{BINARY_PATH} --increase 1 &'\",\n    \"on-scroll-down\": \"bash -c '{BINARY_PATH} --decrease 1 &'\"\n  }}"
    )
}
fn line_indent(gap: &str) -> Option<String> {
    let tail = gap.rsplit_once('\n')?.1;
    let end = tail.len() - tail.trim_start_matches([' ', '\t']).len();
    Some(tail[..end].to_string())
}
pub fn install_in_file(path: &Path, terminal: &str) -> Result<Outcome, Error> {
    validate_terminal(terminal)?;
    // Follow symlinks so a dotfiles-managed config keeps its symlink.
    let canonical = fs::canonicalize(path)?;
    let input = fs::read_to_string(&canonical)?;
    let (tokens, matching, analysis) = parse_document(&input)?;
    let root_has_members = analysis.root_close > analysis.root_open + 1;
    let mut edits: Vec<(usize, String)> = Vec::new();
    let (mut added_definition, mut added_to_modules_right) = (false, false);
    if !analysis.has_definition {
        added_definition = true;
        let block = module_definition(terminal);
        let sep = if root_has_members { "," } else { "\n" };
        let text = format!("\n{block}{sep}");
        edits.push((tokens[analysis.root_open].end, text));
    }
    if let Some(open_index) = analysis.modules_right
        && !analysis.contains_module
    {
        added_to_modules_right = true;
        let open = tokens[open_index];
        let close = close_for(&matching, open_index, "unclosed modules-right array")?;
        let empty = open_index + 1 >= close;
        let next = tokens.get(open_index + 1);
        let next_start = next.map_or(open.end, |t| t.start);
        let gap = input.get(open.end..next_start.max(open.end)).unwrap_or("");
        let indent = line_indent(gap);
        let text = match_map! { (empty, indent);
        (true, Some(indent)) => format!("\n{indent}\"{MODULE_NAME}\""), (true, None) => format!("\"{MODULE_NAME}\""),
        (false, Some(indent)) => format!("\n{indent}\"{MODULE_NAME}\","), (false, None) => format!("\"{MODULE_NAME}\", ") };
        edits.push((open.end, text));
    }
    skip_if!(edits.is_empty() => return Ok(Outcome::AlreadyConfigured));
    let mut updated = input.clone();
    edits.sort_by_key(|(position, _)| std::cmp::Reverse(*position));
    for (position, text) in edits {
        updated.insert_str(position, &text);
    }
    parse_document(&updated)?;
    write_atomic(&canonical, &input, &updated)?;
    let has_modules_right = analysis.modules_right.is_some();
    let flags = (added_definition, added_to_modules_right, has_modules_right);
    Ok(Outcome::updated(flags))
}
fn write_atomic(path: &Path, original: &str, content: &str) -> Result<(), Error> {
    let metadata = fs::metadata(path)?;
    let backup = with_suffix(path, ".bak");
    crate::atomic_file::write_atomic_with_permissions(
        &backup,
        original.as_bytes(),
        Some(metadata.permissions()),
    )?;
    crate::atomic_file::write_atomic(path, content.as_bytes())?;
    Ok(())
}
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}
fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidJsonc(message.into())
}
fn at_byte(message: &str, byte: usize) -> Error {
    invalid(format!("{message} at byte {byte}"))
}
fn close_for(matching: &[Option<usize>], index: usize, message: &str) -> Result<usize, Error> {
    match_map! { matching.get(index); Some(&Some(close)) => Ok(close), _ => Err(invalid(message)) }
}
fn json_string(input: &str, token: Token, label: &str) -> Result<String, Error> {
    serde_json::from_str(&input[token.start..token.end])
        .map_err(|error| invalid(format!("invalid {label}: {error}")))
}
fn parse_document(input: &str) -> Result<Parsed, Error> {
    let tokens = tokenize(input)?;
    let matching = matching_brackets(&tokens)?;
    let parser = Parser::new(input, &tokens, &matching);
    let analysis = parser.analyze()?;
    Ok((tokens, matching, analysis))
}
impl Parser<'_> {
    fn token_at(&self, index: usize, message: &str) -> Result<&Token, Error> {
        self.tokens.get(index).ok_or_else(|| invalid(message))
    }
    fn after_comma(&self, index: usize, close: usize) -> Result<usize, Error> {
        if index >= close || self.tokens[index].kind == Kind::Comma {
            return Ok(index + usize::from(index < close));
        }
        let start = self.tokens[index].start;
        Err(invalid(format!("expected ',' before byte {start}")))
    }
    fn value_end(&self, index: usize) -> Result<usize, Error> {
        let token = self.token_at(index, "unexpected end of value")?;
        match_map! { token.kind;
        Kind::LeftBrace | Kind::LeftBracket => Ok(close_for(self.matching, index, "unclosed value")? + 1),
        Kind::String | Kind::Other => Ok(index + 1),
        _ => Err(at_byte("unexpected token", token.start)) }
    }
    fn analyze(&self) -> Result<Analysis, Error> {
        let first = self.token_at(0, "config is empty")?;
        skip_if!(first.kind != Kind::LeftBrace => return Err(invalid("top-level value is not an object")));
        let root_close = close_for(self.matching, 0, "unclosed root object")?;
        let mut analysis = Analysis::new(root_close);
        for member in self.object_members(0, root_close)? {
            analysis.has_definition |= member.key == MODULE_NAME;
            if member.key == "modules-right" {
                let value = self.token_at(member.value_index, "missing modules-right value")?;
                skip_if!(value.kind != Kind::LeftBracket => return Err(invalid("modules-right is not an array")));
                analysis.modules_right = Some(member.value_index);
                analysis.contains_module = self.array_contains_module(member.value_index)?;
            }
        }
        Ok(analysis)
    }
    fn object_members(&self, open: usize, close: usize) -> Result<Vec<Member>, Error> {
        let mut members = Vec::new();
        let mut index = open + 1;
        while index < close {
            let key_token = self.token_at(index, "unexpected end of object")?;
            skip_if!(key_token.kind != Kind::String => return Err(at_byte("expected object key", key_token.start)));
            let key = json_string(self.input, *key_token, "object key")?;
            let colon_index = index + 1;
            let colon = self.tokens.get(colon_index);
            skip_if!(colon_index >= close || colon.map(|t| t.kind) != Some(Kind::Colon) => return Err(at_byte("expected ':' after key", key_token.start)));
            let value_index = colon_index + 1;
            skip_if!(value_index >= close => return Err(at_byte("missing value for key", key_token.start)));
            members.push(Member { key, value_index });
            index = self.after_comma(self.value_end(value_index)?, close)?;
        }
        Ok(members)
    }
    fn array_contains_module(&self, open: usize) -> Result<bool, Error> {
        let close = close_for(self.matching, open, "unclosed modules-right array")?;
        let mut index = open + 1;
        while index < close {
            let token = self.tokens[index];
            if token.kind == Kind::Comma {
                index += 1;
                continue;
            }
            skip_if!(token.kind == Kind::String && json_string(self.input, token, "string")? == MODULE_NAME => return Ok(true));
            index = self.after_comma(self.value_end(index)?, close)?;
        }
        Ok(false)
    }
}
fn tokenize(input: &str) -> Result<Vec<Token>, Error> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 3 * usize::from(input.starts_with('\u{feff}'));
    while index < bytes.len() {
        let start = index;
        let (kind, end) = match bytes[index] {
            b' ' | b'\t' | b'\r' | b'\n' => (None, index + 1),
            b'/' if bytes.get(index + 1) == Some(&b'/') => (None, line_end(input, index)),
            b'/' if bytes.get(index + 1) == Some(&b'*') => (None, block_end(bytes, index)?),
            b'{' | b'}' | b'[' | b']' | b':' | b',' => (Some(punct_kind(bytes[index])), index + 1),
            b'"' => (Some(Kind::String), string_end(bytes, index + 1)?),
            _ => other(bytes, index),
        };
        tokens.extend(kind.map(|kind| Token { kind, start, end }));
        index = end;
    }
    Ok(tokens)
}
fn line_end(input: &str, index: usize) -> usize {
    let tail = &input[index..];
    tail.find('\n').map_or(input.len(), |offset| index + offset)
}
fn block_end(bytes: &[u8], index: usize) -> Result<usize, Error> {
    let offset = bytes[index + 2..].windows(2).position(|w| w == b"*/");
    Ok(index + offset.ok_or_else(|| invalid("unterminated block comment"))? + 4)
}
fn string_end(bytes: &[u8], mut index: usize) -> Result<usize, Error> {
    while index < bytes.len() {
        match_map! { bytes[index]; b'\\' => index += 2, b'"' => return Ok(index + 1), _ => index += 1 }
    }
    Err(invalid("unterminated string"))
}
fn other(bytes: &[u8], index: usize) -> (Option<Kind>, usize) {
    let mut end = index;
    while end < bytes.len()
        && !bytes[end].is_ascii_whitespace()
        && !matches!(bytes[end], b'{' | b'}' | b'[' | b']' | b':' | b',' | b'"')
        && !(bytes[end] == b'/' && matches!(bytes.get(end + 1), Some(b'/') | Some(b'*')))
    {
        end += 1;
    }
    ((end > index).then_some(Kind::Other), end.max(index + 1))
}
fn punct_kind(byte: u8) -> Kind {
    match_map! { byte; b'{' => Kind::LeftBrace, b'}' => Kind::RightBrace, b'[' => Kind::LeftBracket, b']' => Kind::RightBracket, b':' => Kind::Colon, _ => Kind::Comma }
}
fn matching_brackets(tokens: &[Token]) -> Result<Vec<Option<usize>>, Error> {
    let mut matching = vec![None; tokens.len()];
    let mut stack: Vec<(usize, Kind)> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match_map! { token.kind;
        Kind::LeftBrace => stack.push((index, Kind::RightBrace)), Kind::LeftBracket => stack.push((index, Kind::RightBracket)),
        Kind::RightBrace | Kind::RightBracket => {
            let Some((open, expected)) = stack.pop() else { return Err(at_byte("unmatched closing bracket", token.start)); };
            if token.kind != expected { return Err(at_byte("mismatched closing bracket", token.start)); }
            matching[open] = Some(index);
        }, _ => {} }
    }
    match_map! { stack.pop(); Some((open, _)) => return Err(at_byte("unclosed bracket", tokens[open].start)), None => {} }
    Ok(matching)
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

    #[test]
    fn shell_metacharacters_in_terminal_are_rejected() {
        for terminal in [
            "kitty; rm -rf /",
            "kitty && id",
            "kitty | cat",
            "kitty $(id)",
            "kitty `id`",
            "kitty > out",
            "kitty < in",
            "kitty 'x'",
            "kitty \\ x",
            "kitty $HOME",
            "kitty\nid",
            " kitty",
        ] {
            let directory = tempdir().unwrap();
            let path = directory.path().join("config.jsonc");
            fs::write(&path, "{}").unwrap();

            let error = install_in_file(&path, terminal).unwrap_err();

            assert!(
                matches!(error, Error::InvalidTerminal),
                "{terminal:?} must be rejected"
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
        }
    }

    #[test]
    fn safe_terminal_commands_are_accepted() {
        for terminal in [
            "kitty",
            "alacritty -e",
            "/usr/bin/kitty --single-instance",
            "footclient --server=/run/user/1000/foot.sock",
        ] {
            validate_terminal(terminal).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_backup_is_replaced_without_touching_its_target() {
        use std::os::unix::fs::symlink;

        let directory = tempdir().unwrap();
        let path = directory.path().join("config.jsonc");
        let backup = directory.path().join("config.jsonc.bak");
        let victim = directory.path().join("victim");
        fs::write(&path, "{}").unwrap();
        fs::write(&victim, "victim").unwrap();
        symlink(&victim, &backup).unwrap();

        install_in_file(&path, "kitty").unwrap();

        assert_eq!(fs::read_to_string(&victim).unwrap(), "victim");
        assert_eq!(fs::read_to_string(&backup).unwrap(), "{}");
        assert!(!fs::symlink_metadata(&backup).unwrap().file_type().is_symlink());
    }
}
