//! Command line parsing.

use crate::headset::{DeviceId, SIDETONE_MAX};
use std::fmt;

/// Runtime mode.
///
/// `Test` keeps every side effect away from a real setup: it uses
/// HeadsetControl's simulated device, a separate config file and a separate
/// sidetone state file, so any feature can be tried without hardware and
/// without touching the user's real configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Test,
}

impl Mode {
    /// Suffix appended to config and state files in test mode.
    pub fn suffix(self) -> &'static str {
        match self {
            Mode::Normal => "",
            Mode::Test => ".test",
        }
    }

    pub fn is_test(self) -> bool {
        self == Mode::Test
    }
}

/// What the user asked the binary to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Tui,
    WaybarStatus,
    ToggleSidetone,
    Increase(u8),
    Decrease(u8),
    SetSidetone(u8),
    EqProfile(String),
    ListEqProfiles,
    Config,
    InstallWaybarConfig,
    Help,
}

impl Command {
    /// The flag that selects this command, if it has one (`Tui` is the default).
    pub fn flag(&self) -> Option<&'static str> {
        match self {
            Command::Tui => None,
            Command::WaybarStatus => Some("--waybar-status"),
            Command::ToggleSidetone => Some("--toggle-sidetone"),
            Command::Increase(_) => Some("--increase"),
            Command::Decrease(_) => Some("--decrease"),
            Command::SetSidetone(_) => Some("--set-sidetone"),
            Command::EqProfile(_) => Some("--eq-profile"),
            Command::ListEqProfiles => Some("--list-eq-profiles"),
            Command::Config => Some("--config"),
            Command::InstallWaybarConfig => Some("--install-waybar-config"),
            Command::Help => Some("--help"),
        }
    }
}

/// Parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    pub mode: Mode,
    pub command: Command,
    pub device: Option<DeviceId>,
}

/// Why a command line could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// An argument that this binary does not know.
    UnknownArgument(String),
    /// More than one command was requested (e.g. `--config --waybar-status`).
    ConflictingCommands(Vec<&'static str>),
    /// A command that requires a value was given without one.
    MissingValue(&'static str),
    /// A command value was not a number in the allowed range.
    InvalidValue {
        flag: &'static str,
        value: String,
        min: u8,
        max: u8,
    },
    /// A device ID was not a valid hex `VID:PID` pair.
    InvalidDevice(String),
    /// An equalizer profile name was empty, too long or contained controls.
    InvalidProfileName {
        flag: &'static str,
        value: String,
        reason: String,
    },
    /// Two different device IDs were requested.
    ConflictingDevices { first: DeviceId, second: DeviceId },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::UnknownArgument(argument) => {
                write!(f, "unknown argument '{argument}'")
            }
            ParseError::ConflictingCommands(flags) => {
                write!(f, "conflicting commands: {}", flags.join(", "))
            }
            ParseError::MissingValue(flag) => write!(f, "missing value for {flag}"),
            ParseError::InvalidValue {
                flag,
                value,
                min,
                max,
            } => write!(
                f,
                "invalid value '{value}' for {flag}: expected a number between {min} and {max}"
            ),
            ParseError::InvalidDevice(value) => write!(
                f,
                "invalid device '{value}': expected VID:PID in hex (e.g. 1038:12ad)"
            ),
            ParseError::InvalidProfileName {
                flag,
                value,
                reason,
            } => write!(
                f,
                "invalid value '{}' for {flag}: {reason}",
                value.escape_debug()
            ),
            ParseError::ConflictingDevices { first, second } => {
                write!(f, "conflicting --device values: {first}, {second}")
            }
        }
    }
}

impl std::error::Error for ParseError {}

/// Parse a numeric command value, restricted to an inclusive range.
fn parse_value(flag: &'static str, value: &str, min: u8, max: u8) -> Result<u8, ParseError> {
    let numeric = !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());

    if numeric
        && let Ok(number) = value.parse::<u16>()
        && number >= u16::from(min)
        && number <= u16::from(max)
    {
        return Ok(number as u8);
    }

    Err(ParseError::InvalidValue {
        flag,
        value: value.to_string(),
        min,
        max,
    })
}

/// Whether a token looks like an option instead of an optional value.
fn option_like(argument: &str) -> bool {
    match argument.strip_prefix('-') {
        Some(rest) => !matches!(rest.chars().next(), Some(character) if character.is_ascii_digit()),
        None => false,
    }
}

/// Take the next token as a value if it does not look like an option.
fn take_optional_value<I>(args: &mut std::iter::Peekable<I>) -> Option<String>
where
    I: Iterator<Item = String>,
{
    if args.peek().is_some_and(|argument| !option_like(argument)) {
        args.next()
    } else {
        None
    }
}

fn parse_device(value: &str) -> Result<DeviceId, ParseError> {
    value
        .parse()
        .map_err(|_| ParseError::InvalidDevice(value.to_string()))
}

fn parse_profile_name(flag: &'static str, value: &str) -> Result<String, ParseError> {
    crate::eq_profiles::validate_profile_name(value).map_err(|reason| {
        ParseError::InvalidProfileName {
            flag,
            value: value.to_string(),
            reason,
        }
    })
}

fn set_device(selected: &mut Option<DeviceId>, value: DeviceId) -> Result<(), ParseError> {
    match *selected {
        Some(existing) if existing != value => Err(ParseError::ConflictingDevices {
            first: existing,
            second: value,
        }),
        _ => {
            *selected = Some(value);
            Ok(())
        }
    }
}

impl Cli {
    /// Parse the arguments that follow the binary name.
    ///
    /// `--test` and `--device` are modifiers and may appear anywhere; every
    /// other known flag selects one command.
    pub fn parse<I, S>(args: I) -> Result<Self, ParseError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut mode = Mode::Normal;
        let mut device = None;
        let mut commands: Vec<Command> = Vec::new();
        let mut args = args
            .into_iter()
            .map(|argument| argument.as_ref().to_string())
            .peekable();

        while let Some(argument) = args.next() {
            let argument = argument.as_str();

            if let Some(value) = argument.strip_prefix("--device=") {
                set_device(&mut device, parse_device(value)?)?;
                continue;
            }

            if argument == "--device" {
                let Some(value) = take_optional_value(&mut args) else {
                    return Err(ParseError::MissingValue("--device"));
                };
                set_device(&mut device, parse_device(&value)?)?;
                continue;
            }

            let command = if let Some(value) = argument.strip_prefix("--increase=") {
                Command::Increase(parse_value("--increase", value, 1, SIDETONE_MAX)?)
            } else if let Some(value) = argument.strip_prefix("--decrease=") {
                Command::Decrease(parse_value("--decrease", value, 1, SIDETONE_MAX)?)
            } else if let Some(value) = argument.strip_prefix("--set-sidetone=") {
                Command::SetSidetone(parse_value("--set-sidetone", value, 0, SIDETONE_MAX)?)
            } else if let Some(value) = argument.strip_prefix("--eq-profile=") {
                Command::EqProfile(parse_profile_name("--eq-profile", value)?)
            } else {
                match argument {
                    "--test" => {
                        mode = Mode::Test;
                        continue;
                    }
                    "--help" | "-h" => Command::Help,
                    "--config" => Command::Config,
                    "--install-waybar-config" => Command::InstallWaybarConfig,
                    "--toggle-sidetone" => Command::ToggleSidetone,
                    "--waybar-status" => Command::WaybarStatus,
                    "--list-eq-profiles" => Command::ListEqProfiles,
                    "--eq-profile" => {
                        let Some(value) = take_optional_value(&mut args) else {
                            return Err(ParseError::MissingValue("--eq-profile"));
                        };
                        Command::EqProfile(parse_profile_name("--eq-profile", &value)?)
                    }
                    "--increase" => {
                        let steps = match take_optional_value(&mut args) {
                            Some(value) => parse_value("--increase", &value, 1, SIDETONE_MAX)?,
                            None => 1,
                        };
                        Command::Increase(steps)
                    }
                    "--decrease" => {
                        let steps = match take_optional_value(&mut args) {
                            Some(value) => parse_value("--decrease", &value, 1, SIDETONE_MAX)?,
                            None => 1,
                        };
                        Command::Decrease(steps)
                    }
                    "--set-sidetone" => {
                        let Some(value) = take_optional_value(&mut args) else {
                            return Err(ParseError::MissingValue("--set-sidetone"));
                        };
                        Command::SetSidetone(parse_value(
                            "--set-sidetone",
                            &value,
                            0,
                            SIDETONE_MAX,
                        )?)
                    }
                    unknown => return Err(ParseError::UnknownArgument(unknown.to_string())),
                }
            };

            if !commands.contains(&command) {
                commands.push(command);
            }
        }

        let command = match commands.as_slice() {
            [] => Command::Tui,
            [command] => command.clone(),
            _ => {
                let mut flags: Vec<&'static str> = Vec::new();
                for command in &commands {
                    if let Some(flag) = command.flag()
                        && !flags.contains(&flag)
                    {
                        flags.push(flag);
                    }
                }
                return Err(ParseError::ConflictingCommands(flags));
            }
        };

        Ok(Cli {
            mode,
            command,
            device,
        })
    }
}

/// Usage text for `--help`.
pub fn help_text() -> String {
    "\
headset-tui - HeadsetControl integration for Waybar

USAGE:
    headset-tui [OPTIONS]

COMMANDS:
    (none)              Launch the interactive TUI
    --waybar-status     Print the Waybar JSON for the battery module
    --toggle-sidetone   Toggle sidetone between off and the default or last level
    --increase [N]      Increase sidetone by N (default 1, range 1-128)
    --decrease [N]      Decrease sidetone by N (default 1, range 1-128)
    --set-sidetone <N>  Set sidetone to N (range 0-128)
    --eq-profile <name> Apply a saved equalizer profile for the active device
                        (--eq-profile=<name> also accepted)
    --list-eq-profiles  List saved equalizer profiles for the active device
                        as name<TAB>kind<TAB>N bands
    --config            Edit keybindings, presets and default sidetone
    --install-waybar-config
                        Add the Waybar module to the user's config safely
    -h, --help          Show this help

OPTIONS:
    --test              Run the whole tool simulated: HeadsetControl's mock
                        device (--test-device), a separate config file
                        (config.test.toml), a separate profiles file
                        (profiles.test.toml) and a separate sidetone state
                        file. Works with every command, e.g.
                        `headset-tui --test`, `headset-tui --waybar-status --test`
                        or `headset-tui --config --test`.
    --device <VID:PID>  Select a headset by USB VID:PID in hex
                        (1-4 digits each, optional 0x prefix, e.g. 1038:12ad
                        or 0x1038:0x12ad). Also accepts --device=VID:PID.
                        Overrides the `device` setting in config.toml. Without
                        an explicit device, --test uses the mock device ID
                        reported by HeadsetControl (e.g. f00b:a00c).

EQUALIZER PROFILES:
    Profiles are stored per device in ~/.config/headset-tui/profiles.toml.
    --list-eq-profiles resolves the device from --device or config.toml;
    when neither sets a device it probes HeadsetControl's status for the
    reported USB ID and falls back to `unknown` if probing fails or no USB
    ID is reported. It prints one profile per line, reports skipped entries
    or an unreadable/unparseable file as warnings on stderr while still
    listing valid profiles, and exits 0. --eq-profile requires the matching
    equalizer capability, validates the named profile against the headset's
    reported equalizer information, writes it and updates the per-device
    cache; lookup uses the USB ID reported by HeadsetControl for the active
    device. Valid profiles still apply when other entries warn. Both
    commands conflict with every other command.

EXIT CODES:
    0  Success, including a profile list with warnings or no profiles.
    1  Device, validation, write or cache failure (including a missing
       capability or equalizer metadata).
    2  Invalid arguments, conflicting commands, or a requested equalizer
       profile that cannot be found (unknown name or unusable profiles file).

NOTE:
    --test requires HeadsetControl with the --test-device option.
    No headset needs to be connected."
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every flag that selects a command, in the order the help text lists them.
    const COMMAND_FLAGS: [&str; 10] = [
        "--waybar-status",
        "--toggle-sidetone",
        "--increase",
        "--decrease",
        "--set-sidetone",
        "--eq-profile",
        "--list-eq-profiles",
        "--config",
        "--install-waybar-config",
        "--help",
    ];

    fn parse(args: &[&str]) -> Result<Cli, ParseError> {
        Cli::parse(args)
    }

    /// Minimal valid arguments that select the command behind `flag`.
    fn command_args(flag: &'static str) -> Vec<&'static str> {
        match flag {
            "--increase" => vec!["--increase"],
            "--decrease" => vec!["--decrease"],
            "--set-sidetone" => vec!["--set-sidetone", "64"],
            "--eq-profile" => vec!["--eq-profile", "Bass"],
            "--waybar-status"
            | "--toggle-sidetone"
            | "--list-eq-profiles"
            | "--config"
            | "--install-waybar-config"
            | "--help" => vec![flag],
            other => panic!("unknown command flag {other}"),
        }
    }

    /// Every ordering of `items` (used to prove the parser is order independent).
    fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
        if items.len() <= 1 {
            return vec![items.to_vec()];
        }

        let mut result = Vec::new();
        for index in 0..items.len() {
            let mut rest = items.to_vec();
            let item = rest.remove(index);
            for mut permutation in permutations(&rest) {
                permutation.insert(0, item.clone());
                result.push(permutation);
            }
        }
        result
    }

    // --- Mode -------------------------------------------------------------

    #[test]
    fn normal_mode_has_no_file_suffix() {
        assert_eq!(Mode::Normal.suffix(), "");
    }

    #[test]
    fn test_mode_uses_dot_test_suffix() {
        assert_eq!(Mode::Test.suffix(), ".test");
    }

    #[test]
    fn normal_mode_is_not_test() {
        assert!(!Mode::Normal.is_test());
    }

    #[test]
    fn test_mode_is_test() {
        assert!(Mode::Test.is_test());
    }

    // --- Command::flag ----------------------------------------------------

    #[test]
    fn tui_has_no_flag() {
        assert_eq!(Command::Tui.flag(), None);
    }

    #[test]
    fn waybar_status_flag() {
        assert_eq!(Command::WaybarStatus.flag(), Some("--waybar-status"));
    }

    #[test]
    fn toggle_sidetone_flag() {
        assert_eq!(Command::ToggleSidetone.flag(), Some("--toggle-sidetone"));
    }

    #[test]
    fn increase_flag() {
        assert_eq!(Command::Increase(1).flag(), Some("--increase"));
        assert_eq!(Command::Increase(64).flag(), Some("--increase"));
    }

    #[test]
    fn decrease_flag() {
        assert_eq!(Command::Decrease(1).flag(), Some("--decrease"));
        assert_eq!(Command::Decrease(64).flag(), Some("--decrease"));
    }

    #[test]
    fn set_sidetone_flag() {
        assert_eq!(Command::SetSidetone(0).flag(), Some("--set-sidetone"));
        assert_eq!(Command::SetSidetone(128).flag(), Some("--set-sidetone"));
    }

    #[test]
    fn config_flag() {
        assert_eq!(Command::Config.flag(), Some("--config"));
    }

    #[test]
    fn eq_profile_flag() {
        assert_eq!(
            Command::EqProfile("Bass".to_string()).flag(),
            Some("--eq-profile")
        );
    }

    #[test]
    fn list_eq_profiles_flag() {
        assert_eq!(Command::ListEqProfiles.flag(), Some("--list-eq-profiles"));
    }

    #[test]
    fn help_flag() {
        assert_eq!(Command::Help.flag(), Some("--help"));
    }

    #[test]
    fn command_flags_are_distinct() {
        let mut flags: Vec<&str> = [
            Command::Tui,
            Command::WaybarStatus,
            Command::ToggleSidetone,
            Command::Increase(1),
            Command::Decrease(1),
            Command::SetSidetone(0),
            Command::EqProfile("Bass".to_string()),
            Command::ListEqProfiles,
            Command::Config,
            Command::InstallWaybarConfig,
            Command::Help,
        ]
        .into_iter()
        .filter_map(|command| command.flag())
        .collect();
        flags.sort_unstable();

        let unique = {
            let mut sorted = flags.clone();
            sorted.dedup();
            sorted
        };

        assert_eq!(flags, unique);
        assert_eq!(flags.len(), 10);
    }

    // --- Defaults and single flags ---------------------------------------

    #[test]
    fn empty_arguments_default_to_tui_in_normal_mode() {
        let cli = Cli::parse(std::iter::empty::<&str>()).unwrap();
        assert_eq!(cli.mode, Mode::Normal);
        assert_eq!(cli.command, Command::Tui);
    }

    #[test]
    fn long_help_flag_selects_help() {
        let cli = parse(&["--help"]).unwrap();
        assert_eq!(cli.command, Command::Help);
        assert_eq!(cli.mode, Mode::Normal);
    }

    #[test]
    fn short_help_flag_selects_help() {
        let cli = parse(&["-h"]).unwrap();
        assert_eq!(cli.command, Command::Help);
    }

    #[test]
    fn config_flag_selects_config() {
        let cli = parse(&["--config"]).unwrap();
        assert_eq!(cli.command, Command::Config);
    }

    #[test]
    fn toggle_sidetone_flag_selects_toggle_sidetone() {
        let cli = parse(&["--toggle-sidetone"]).unwrap();
        assert_eq!(cli.command, Command::ToggleSidetone);
    }

    #[test]
    fn waybar_status_flag_selects_waybar_status() {
        let cli = parse(&["--waybar-status"]).unwrap();
        assert_eq!(cli.command, Command::WaybarStatus);
    }

    // --- Equalizer profile commands --------------------------------------

    #[test]
    fn eq_profile_accepts_a_following_value() {
        let cli = parse(&["--eq-profile", "Bass"]).unwrap();
        assert_eq!(cli.command, Command::EqProfile("Bass".to_string()));
        assert_eq!(cli.mode, Mode::Normal);
    }

    #[test]
    fn eq_profile_accepts_an_equals_value() {
        let cli = parse(&["--eq-profile=Vocal Boost"]).unwrap();
        assert_eq!(cli.command, Command::EqProfile("Vocal Boost".to_string()));
    }

    #[test]
    fn eq_profile_trims_surrounding_whitespace() {
        let cli = parse(&["--eq-profile", "  Bass  "]).unwrap();
        assert_eq!(cli.command, Command::EqProfile("Bass".to_string()));
    }

    #[test]
    fn list_eq_profiles_selects_list_command() {
        let cli = parse(&["--list-eq-profiles"]).unwrap();
        assert_eq!(cli.command, Command::ListEqProfiles);
        assert_eq!(cli.mode, Mode::Normal);
    }

    #[test]
    fn eq_profile_requires_a_value() {
        for args in [
            &["--eq-profile"][..],
            &["--eq-profile", "--test"][..],
            &["--eq-profile", "--config"][..],
        ] {
            assert_eq!(
                parse(args),
                Err(ParseError::MissingValue("--eq-profile")),
                "{args:?}"
            );
        }
    }

    #[test]
    fn eq_profile_rejects_invalid_names() {
        let too_long = "x".repeat(33);
        let too_long_equals = format!("--eq-profile={too_long}");
        for value in [
            "",
            "   ",
            "Bad\nName",
            "Bad\tName",
            "\u{1b}[31m",
            too_long.as_str(),
        ] {
            match parse(&["--eq-profile", value]) {
                Err(ParseError::InvalidProfileName {
                    flag,
                    value: reported,
                    reason,
                }) => {
                    assert_eq!(flag, "--eq-profile");
                    assert_eq!(reported, value);
                    assert!(!reason.is_empty());
                }
                other => panic!("expected invalid profile name for {value:?}, got {other:?}"),
            }
        }
        for argument in [
            "--eq-profile=",
            "--eq-profile=   ",
            too_long_equals.as_str(),
        ] {
            assert!(
                matches!(
                    parse(&[argument]),
                    Err(ParseError::InvalidProfileName {
                        flag: "--eq-profile",
                        ..
                    })
                ),
                "{argument:?}"
            );
        }
    }

    #[test]
    fn eq_profile_commands_combine_with_test_and_device_modifiers() {
        let cli = parse(&["--test", "--device=f00b:a00c", "--eq-profile", "Bass"]).unwrap();
        assert_eq!(cli.mode, Mode::Test);
        assert_eq!(cli.device, Some(device_id(0xf00b, 0xa00c)));
        assert_eq!(cli.command, Command::EqProfile("Bass".to_string()));

        let cli = parse(&["--list-eq-profiles", "--device", "f00b:a00c", "--test"]).unwrap();
        assert_eq!(cli.mode, Mode::Test);
        assert_eq!(cli.device, Some(device_id(0xf00b, 0xa00c)));
        assert_eq!(cli.command, Command::ListEqProfiles);
    }

    #[test]
    fn eq_profile_modifiers_are_order_independent() {
        for permutation in permutations(&["--test", "--device=f00b:a00c", "--eq-profile=Bass"]) {
            let cli = parse(&permutation).unwrap();
            assert_eq!(cli.mode, Mode::Test, "{permutation:?}");
            assert_eq!(
                cli.device,
                Some(device_id(0xf00b, 0xa00c)),
                "{permutation:?}"
            );
            assert_eq!(
                cli.command,
                Command::EqProfile("Bass".to_string()),
                "{permutation:?}"
            );
        }
    }

    #[test]
    fn list_eq_profiles_modifiers_are_order_independent() {
        for permutation in permutations(&["--test", "--device=f00b:a00c", "--list-eq-profiles"]) {
            let cli = parse(&permutation).unwrap();
            assert_eq!(cli.mode, Mode::Test, "{permutation:?}");
            assert_eq!(
                cli.device,
                Some(device_id(0xf00b, 0xa00c)),
                "{permutation:?}"
            );
            assert_eq!(cli.command, Command::ListEqProfiles, "{permutation:?}");
        }
    }

    #[test]
    fn identical_eq_profile_arguments_are_deduplicated() {
        let cli = parse(&["--eq-profile", "Bass", "--eq-profile=Bass"]).unwrap();
        assert_eq!(cli.command, Command::EqProfile("Bass".to_string()));
    }

    #[test]
    fn different_eq_profile_names_conflict() {
        assert_eq!(
            parse(&["--eq-profile", "Bass", "--eq-profile=Vocal"]),
            Err(ParseError::ConflictingCommands(vec!["--eq-profile"]))
        );
    }

    #[test]
    fn eq_profile_and_list_conflict_with_every_other_command() {
        for flag in COMMAND_FLAGS {
            if flag != "--eq-profile" {
                let mut args = command_args("--eq-profile");
                args.extend(command_args(flag));
                match parse(&args) {
                    Err(ParseError::ConflictingCommands(flags)) => {
                        assert!(flags.contains(&"--eq-profile"), "{flag}: {flags:?}");
                        assert!(flags.contains(&flag), "{flag}: {flags:?}");
                    }
                    other => panic!("expected conflict with {flag}, got {other:?}"),
                }
            }
            if flag != "--list-eq-profiles" {
                let mut args = command_args("--list-eq-profiles");
                args.extend(command_args(flag));
                match parse(&args) {
                    Err(ParseError::ConflictingCommands(flags)) => {
                        assert!(flags.contains(&"--list-eq-profiles"), "{flag}: {flags:?}");
                        assert!(flags.contains(&flag), "{flag}: {flags:?}");
                    }
                    other => panic!("expected conflict with {flag}, got {other:?}"),
                }
            }
        }
    }

    #[test]
    fn unknown_argument_after_eq_profile_is_rejected() {
        assert_eq!(
            parse(&["--eq-profile", "Bass", "--bogus"]),
            Err(ParseError::UnknownArgument("--bogus".to_string()))
        );
    }

    #[test]
    fn every_command_flag_round_trips() {
        for flag in COMMAND_FLAGS {
            let args = command_args(flag);
            let cli = parse(&args).unwrap();
            assert_eq!(cli.command.flag(), Some(flag));
            assert_eq!(cli.mode, Mode::Normal, "{flag}");
        }
    }

    // --- Sidetone change commands -----------------------------------------

    #[test]
    fn increase_defaults_to_one() {
        let cli = parse(&["--increase"]).unwrap();
        assert_eq!(cli.command, Command::Increase(1));
        assert_eq!(cli.mode, Mode::Normal);
    }

    #[test]
    fn decrease_defaults_to_one() {
        let cli = parse(&["--decrease"]).unwrap();
        assert_eq!(cli.command, Command::Decrease(1));
        assert_eq!(cli.mode, Mode::Normal);
    }

    #[test]
    fn increase_accepts_a_following_value() {
        let cli = parse(&["--increase", "5"]).unwrap();
        assert_eq!(cli.command, Command::Increase(5));
    }

    #[test]
    fn decrease_accepts_a_following_value() {
        let cli = parse(&["--decrease", "10"]).unwrap();
        assert_eq!(cli.command, Command::Decrease(10));
    }

    #[test]
    fn increase_accepts_an_equals_value() {
        let cli = parse(&["--increase=10"]).unwrap();
        assert_eq!(cli.command, Command::Increase(10));
    }

    #[test]
    fn decrease_accepts_an_equals_value() {
        let cli = parse(&["--decrease=128"]).unwrap();
        assert_eq!(cli.command, Command::Decrease(128));
    }

    #[test]
    fn set_sidetone_accepts_a_following_value() {
        let cli = parse(&["--set-sidetone", "64"]).unwrap();
        assert_eq!(cli.command, Command::SetSidetone(64));
        assert_eq!(cli.mode, Mode::Normal);
    }

    #[test]
    fn set_sidetone_accepts_an_equals_value() {
        let cli = parse(&["--set-sidetone=128"]).unwrap();
        assert_eq!(cli.command, Command::SetSidetone(128));
    }

    #[test]
    fn sidetone_change_values_accept_their_boundaries() {
        assert_eq!(
            parse(&["--increase", "1"]).unwrap().command,
            Command::Increase(1)
        );
        assert_eq!(
            parse(&["--increase=128"]).unwrap().command,
            Command::Increase(128)
        );
        assert_eq!(
            parse(&["--decrease", "1"]).unwrap().command,
            Command::Decrease(1)
        );
        assert_eq!(
            parse(&["--decrease=128"]).unwrap().command,
            Command::Decrease(128)
        );
        assert_eq!(
            parse(&["--set-sidetone", "0"]).unwrap().command,
            Command::SetSidetone(0)
        );
        assert_eq!(
            parse(&["--set-sidetone=128"]).unwrap().command,
            Command::SetSidetone(128)
        );
    }

    #[test]
    fn increase_rejects_values_outside_the_range() {
        for value in ["0", "129", "255", "999"] {
            assert_eq!(
                parse(&["--increase", value]),
                Err(ParseError::InvalidValue {
                    flag: "--increase",
                    value: value.to_string(),
                    min: 1,
                    max: 128,
                }),
                "{value}"
            );
            let argument = format!("--increase={value}");
            assert_eq!(
                parse(&[argument.as_str()]),
                Err(ParseError::InvalidValue {
                    flag: "--increase",
                    value: value.to_string(),
                    min: 1,
                    max: 128,
                }),
                "={value}"
            );
        }
    }

    #[test]
    fn decrease_rejects_values_outside_the_range() {
        for value in ["0", "129", "255", "999"] {
            assert_eq!(
                parse(&["--decrease", value]),
                Err(ParseError::InvalidValue {
                    flag: "--decrease",
                    value: value.to_string(),
                    min: 1,
                    max: 128,
                }),
                "{value}"
            );
        }
    }

    #[test]
    fn set_sidetone_rejects_values_outside_the_range() {
        for value in ["129", "255", "999"] {
            assert_eq!(
                parse(&["--set-sidetone", value]),
                Err(ParseError::InvalidValue {
                    flag: "--set-sidetone",
                    value: value.to_string(),
                    min: 0,
                    max: 128,
                }),
                "{value}"
            );
            let argument = format!("--set-sidetone={value}");
            assert_eq!(
                parse(&[argument.as_str()]),
                Err(ParseError::InvalidValue {
                    flag: "--set-sidetone",
                    value: value.to_string(),
                    min: 0,
                    max: 128,
                }),
                "={value}"
            );
        }
    }

    #[test]
    fn sidetone_change_commands_reject_non_numeric_values() {
        for value in ["", "abc", "1.5", "+5", " 5", "5 ", "-1", "0x10"] {
            assert!(
                matches!(
                    parse(&["--increase", value]),
                    Err(ParseError::InvalidValue {
                        flag: "--increase",
                        ..
                    })
                ),
                "--increase {value:?}"
            );
            assert!(
                matches!(
                    parse(&["--decrease", value]),
                    Err(ParseError::InvalidValue {
                        flag: "--decrease",
                        ..
                    })
                ),
                "--decrease {value:?}"
            );
            assert!(
                matches!(
                    parse(&["--set-sidetone", value]),
                    Err(ParseError::InvalidValue {
                        flag: "--set-sidetone",
                        ..
                    })
                ),
                "--set-sidetone {value:?}"
            );
        }
    }

    #[test]
    fn equals_form_rejects_empty_and_garbage_values() {
        for argument in [
            "--increase=",
            "--increase=abc",
            "--increase=0",
            "--increase=129",
            "--decrease=",
            "--decrease=abc",
            "--decrease=0",
            "--decrease=129",
            "--set-sidetone=",
            "--set-sidetone=abc",
            "--set-sidetone=129",
        ] {
            assert!(
                matches!(parse(&[argument]), Err(ParseError::InvalidValue { .. })),
                "{argument}"
            );
        }
    }

    #[test]
    fn set_sidetone_requires_a_value() {
        assert_eq!(
            parse(&["--set-sidetone"]),
            Err(ParseError::MissingValue("--set-sidetone"))
        );
        assert_eq!(
            parse(&["--set-sidetone", "--test"]),
            Err(ParseError::MissingValue("--set-sidetone"))
        );
        assert_eq!(
            parse(&["--set-sidetone", "--config"]),
            Err(ParseError::MissingValue("--set-sidetone"))
        );
    }

    #[test]
    fn increase_and_decrease_do_not_consume_the_test_modifier() {
        assert_eq!(
            parse(&["--increase", "--test"]).unwrap(),
            Cli {
                mode: Mode::Test,
                command: Command::Increase(1),
                device: None,
            }
        );
        assert_eq!(
            parse(&["--decrease", "--test"]).unwrap(),
            Cli {
                mode: Mode::Test,
                command: Command::Decrease(1),
                device: None,
            }
        );
    }

    #[test]
    fn sidetone_change_commands_combine_with_the_test_modifier() {
        let cases: [(&[&str], Mode, Command); 6] = [
            (
                &["--test", "--increase", "5"],
                Mode::Test,
                Command::Increase(5),
            ),
            (
                &["--increase", "5", "--test"],
                Mode::Test,
                Command::Increase(5),
            ),
            (
                &["--test", "--decrease", "5"],
                Mode::Test,
                Command::Decrease(5),
            ),
            (
                &["--decrease=5", "--test"],
                Mode::Test,
                Command::Decrease(5),
            ),
            (
                &["--test", "--set-sidetone", "64"],
                Mode::Test,
                Command::SetSidetone(64),
            ),
            (
                &["--set-sidetone=64", "--test"],
                Mode::Test,
                Command::SetSidetone(64),
            ),
        ];

        for (args, mode, command) in cases {
            let cli = parse(args).unwrap();
            assert_eq!(cli.mode, mode, "{args:?}");
            assert_eq!(cli.command, command, "{args:?}");
        }
    }

    #[test]
    fn sidetone_change_commands_conflict_with_other_commands() {
        assert_eq!(
            parse(&["--increase", "--config"]),
            Err(ParseError::ConflictingCommands(vec![
                "--increase",
                "--config"
            ]))
        );
        assert_eq!(
            parse(&["--decrease", "5", "--waybar-status"]),
            Err(ParseError::ConflictingCommands(vec![
                "--decrease",
                "--waybar-status"
            ]))
        );
        assert_eq!(
            parse(&["--set-sidetone", "64", "--toggle-sidetone"]),
            Err(ParseError::ConflictingCommands(vec![
                "--set-sidetone",
                "--toggle-sidetone"
            ]))
        );
    }

    #[test]
    fn sidetone_change_commands_conflict_with_each_other() {
        assert_eq!(
            parse(&["--increase", "--decrease"]),
            Err(ParseError::ConflictingCommands(vec![
                "--increase",
                "--decrease"
            ]))
        );
        assert_eq!(
            parse(&["--increase=5", "--set-sidetone", "64"]),
            Err(ParseError::ConflictingCommands(vec![
                "--increase",
                "--set-sidetone"
            ]))
        );
        assert_eq!(
            parse(&["--increase", "2", "--increase", "3"]),
            Err(ParseError::ConflictingCommands(vec!["--increase"]))
        );
    }

    #[test]
    fn identical_sidetone_change_commands_are_deduplicated() {
        assert_eq!(
            parse(&["--increase", "5", "--increase=5"]).unwrap().command,
            Command::Increase(5)
        );
        assert_eq!(
            parse(&["--set-sidetone", "64", "--set-sidetone=64"])
                .unwrap()
                .command,
            Command::SetSidetone(64)
        );
    }

    #[test]
    fn unknown_argument_after_an_increase_without_value_is_rejected() {
        assert_eq!(
            parse(&["--increase", "--bogus"]),
            Err(ParseError::UnknownArgument("--bogus".to_string()))
        );
        assert_eq!(
            parse(&["--increase", "5", "--bogus"]),
            Err(ParseError::UnknownArgument("--bogus".to_string()))
        );
    }

    #[test]
    fn increase_with_test_modifier_is_order_independent() {
        for permutation in permutations(&["--test", "--increase=5"]) {
            let cli = parse(&permutation).unwrap();
            assert_eq!(cli.mode, Mode::Test, "{permutation:?}");
            assert_eq!(cli.command, Command::Increase(5), "{permutation:?}");
        }
    }

    // --- `--test` modifier ------------------------------------------------

    #[test]
    fn test_flag_alone_keeps_tui() {
        let cli = parse(&["--test"]).unwrap();
        assert_eq!(cli.mode, Mode::Test);
        assert_eq!(cli.command, Command::Tui);
    }

    #[test]
    fn test_flag_before_command() {
        let cli = parse(&["--test", "--config"]).unwrap();
        assert_eq!(cli.mode, Mode::Test);
        assert_eq!(cli.command, Command::Config);
    }

    #[test]
    fn test_flag_after_command() {
        let cli = parse(&["--config", "--test"]).unwrap();
        assert_eq!(cli.mode, Mode::Test);
        assert_eq!(cli.command, Command::Config);
    }

    #[test]
    fn test_flag_between_repeated_test_flags() {
        let cli = parse(&["--test", "--config", "--test"]).unwrap();
        assert_eq!(cli.mode, Mode::Test);
        assert_eq!(cli.command, Command::Config);
    }

    #[test]
    fn duplicate_test_flag_is_harmless() {
        let cli = parse(&["--test", "--test"]).unwrap();
        assert_eq!(cli.mode, Mode::Test);
        assert_eq!(cli.command, Command::Tui);
    }

    #[test]
    fn test_flag_combines_with_every_command_flag() {
        for flag in COMMAND_FLAGS {
            let mut args = vec!["--test"];
            args.extend(command_args(flag));
            let cli = parse(&args).unwrap();
            assert_eq!(cli.mode, Mode::Test, "{flag}");
            assert_eq!(cli.command.flag(), Some(flag));
        }
    }

    #[test]
    fn test_flag_never_conflicts_with_a_command() {
        for flag in COMMAND_FLAGS {
            let mut args = command_args(flag);
            args.push("--test");
            assert!(parse(&args).is_ok(), "{flag}");
        }
    }

    // --- `--device` modifier ----------------------------------------------

    fn device_id(vendor: u16, product: u16) -> DeviceId {
        DeviceId::new(vendor, product)
    }

    #[test]
    fn device_defaults_to_none() {
        assert_eq!(parse(&[]).unwrap().device, None);
        assert_eq!(parse(&["--config"]).unwrap().device, None);
    }

    #[test]
    fn device_accepts_a_following_value() {
        let cli = parse(&["--device", "1038:12ad"]).unwrap();
        assert_eq!(cli.device, Some(device_id(0x1038, 0x12ad)));
    }

    #[test]
    fn device_accepts_an_equals_value() {
        let cli = parse(&["--device=0xF00B:0xA00C"]).unwrap();
        assert_eq!(cli.device, Some(device_id(0xf00b, 0xa00c)));
    }

    #[test]
    fn device_applies_to_every_command() {
        for flag in COMMAND_FLAGS {
            let mut args = vec!["--device", "1038:12ad"];
            args.extend(command_args(flag));
            let cli = parse(&args).unwrap();
            assert_eq!(cli.command.flag(), Some(flag), "{flag}");
            assert_eq!(
                cli.device,
                Some(device_id(0x1038, 0x12ad)),
                "{flag} should keep the selected device"
            );
        }
    }

    #[test]
    fn device_position_does_not_matter() {
        for permutation in permutations(&["--test", "--device=1038:12ad", "--waybar-status"]) {
            let cli = parse(&permutation).unwrap();
            assert_eq!(cli.mode, Mode::Test, "{permutation:?}");
            assert_eq!(cli.command, Command::WaybarStatus, "{permutation:?}");
            assert_eq!(
                cli.device,
                Some(device_id(0x1038, 0x12ad)),
                "{permutation:?}"
            );
        }
    }

    #[test]
    fn device_is_not_consumed_as_an_optional_step_count() {
        let cli = parse(&["--increase", "--device", "f00b:a00c"]).unwrap();
        assert_eq!(cli.command, Command::Increase(1));
        assert_eq!(cli.device, Some(device_id(0xf00b, 0xa00c)));
    }

    #[test]
    fn duplicate_identical_device_values_are_harmless() {
        let cli = parse(&[
            "--device",
            "f00b:a00c",
            "--device=0xF00B:0xA00C",
            "--config",
        ])
        .unwrap();
        assert_eq!(cli.device, Some(device_id(0xf00b, 0xa00c)));
        assert_eq!(cli.command, Command::Config);
    }

    #[test]
    fn differing_device_values_conflict() {
        let first = device_id(0xf00b, 0xa00c);
        let second = device_id(0x1b1c, 0x0a4f);
        assert_eq!(
            parse(&["--device", "f00b:a00c", "--device", "1b1c:0a4f"]),
            Err(ParseError::ConflictingDevices { first, second })
        );
        assert_eq!(
            parse(&["--device=1b1c:0a4f", "--device", "f00b:a00c"]),
            Err(ParseError::ConflictingDevices {
                first: second,
                second: first,
            })
        );
    }

    #[test]
    fn device_requires_a_value() {
        assert_eq!(
            parse(&["--device"]),
            Err(ParseError::MissingValue("--device"))
        );
        assert_eq!(
            parse(&["--device", "--test"]),
            Err(ParseError::MissingValue("--device"))
        );
        assert_eq!(
            parse(&["--device", "--config"]),
            Err(ParseError::MissingValue("--device"))
        );
    }

    #[test]
    fn device_rejects_invalid_values() {
        for value in [
            "",
            "f00b",
            "zzzz:a00c",
            "10000:1",
            "f00b:a00c:1",
            " f00b:a00c",
        ] {
            assert_eq!(
                parse(&["--device", value]),
                Err(ParseError::InvalidDevice(value.to_string())),
                "{value:?}"
            );
            if !value.starts_with(' ') {
                let argument = format!("--device={value}");
                assert_eq!(
                    parse(&[argument.as_str()]),
                    Err(ParseError::InvalidDevice(value.to_string())),
                    "={value:?}"
                );
            }
        }
    }

    #[test]
    fn device_does_not_hide_unknown_arguments() {
        assert_eq!(
            parse(&["--device", "1038:12ad", "--bogus"]),
            Err(ParseError::UnknownArgument("--bogus".to_string()))
        );
    }

    // --- De-duplication ---------------------------------------------------

    #[test]
    fn duplicate_command_flag_is_deduplicated() {
        let cli = parse(&["--config", "--config"]).unwrap();
        assert_eq!(cli.command, Command::Config);
    }

    #[test]
    fn short_and_long_help_together_are_deduplicated() {
        let cli = parse(&["-h", "--help"]).unwrap();
        assert_eq!(cli.command, Command::Help);
    }

    #[test]
    fn long_and_short_help_together_are_deduplicated() {
        let cli = parse(&["--help", "-h"]).unwrap();
        assert_eq!(cli.command, Command::Help);
    }

    #[test]
    fn every_duplicated_command_flag_is_deduplicated() {
        for flag in COMMAND_FLAGS {
            let mut args = Vec::new();
            for _ in 0..3 {
                args.extend(command_args(flag));
            }
            let cli = parse(&args).unwrap();
            assert_eq!(cli.command.flag(), Some(flag));
        }
    }

    // --- Unknown arguments ------------------------------------------------

    #[test]
    fn unknown_long_argument_is_rejected() {
        assert_eq!(
            parse(&["--bogus"]),
            Err(ParseError::UnknownArgument("--bogus".to_string()))
        );
    }

    #[test]
    fn unknown_short_argument_is_rejected() {
        assert_eq!(
            parse(&["-x"]),
            Err(ParseError::UnknownArgument("-x".to_string()))
        );
    }

    #[test]
    fn bare_positional_argument_is_rejected() {
        assert_eq!(
            parse(&["status"]),
            Err(ParseError::UnknownArgument("status".to_string()))
        );
    }

    #[test]
    fn test_device_flag_is_not_a_program_argument() {
        assert_eq!(
            parse(&["--test-device"]),
            Err(ParseError::UnknownArgument("--test-device".to_string()))
        );
    }

    #[test]
    fn empty_string_argument_is_rejected() {
        assert_eq!(
            parse(&[""]),
            Err(ParseError::UnknownArgument(String::new()))
        );
    }

    #[test]
    fn unknown_argument_is_preserved_verbatim() {
        for argument in [" --help", "--help ", "--HELP", "--Test", "help", "-H"] {
            assert_eq!(
                parse(&[argument]),
                Err(ParseError::UnknownArgument(argument.to_string())),
                "{argument}"
            );
        }
    }

    #[test]
    fn unknown_argument_after_a_valid_command_is_rejected() {
        assert_eq!(
            parse(&["--config", "--bogus"]),
            Err(ParseError::UnknownArgument("--bogus".to_string()))
        );
    }

    #[test]
    fn unknown_argument_before_a_valid_command_is_rejected() {
        assert_eq!(
            parse(&["--bogus", "--config"]),
            Err(ParseError::UnknownArgument("--bogus".to_string()))
        );
    }

    #[test]
    fn unknown_argument_takes_precedence_over_conflicting_commands() {
        assert_eq!(
            parse(&["--config", "--waybar-status", "--bogus"]),
            Err(ParseError::UnknownArgument("--bogus".to_string()))
        );
    }

    #[test]
    fn unknown_argument_wins_even_when_it_follows_test_flag() {
        assert_eq!(
            parse(&["--test", "--bogus"]),
            Err(ParseError::UnknownArgument("--bogus".to_string()))
        );
    }

    // --- Conflicting commands --------------------------------------------

    #[test]
    fn two_command_flags_conflict() {
        assert_eq!(
            parse(&["--config", "--waybar-status"]),
            Err(ParseError::ConflictingCommands(vec![
                "--config",
                "--waybar-status"
            ]))
        );
    }

    #[test]
    fn conflict_keeps_first_seen_order() {
        assert_eq!(
            parse(&["--waybar-status", "--config"]),
            Err(ParseError::ConflictingCommands(vec![
                "--waybar-status",
                "--config"
            ]))
        );
    }

    #[test]
    fn help_conflicts_with_other_commands() {
        assert_eq!(
            parse(&["--help", "--toggle-sidetone"]),
            Err(ParseError::ConflictingCommands(vec![
                "--help",
                "--toggle-sidetone"
            ]))
        );
    }

    #[test]
    fn short_help_reports_the_long_flag_in_a_conflict() {
        assert_eq!(
            parse(&["-h", "--config"]),
            Err(ParseError::ConflictingCommands(vec!["--help", "--config"]))
        );
    }

    #[test]
    fn conflict_lists_every_requested_command() {
        assert_eq!(
            parse(&["--config", "--waybar-status", "--toggle-sidetone"]),
            Err(ParseError::ConflictingCommands(vec![
                "--config",
                "--waybar-status",
                "--toggle-sidetone"
            ]))
        );
    }

    #[test]
    fn conflict_does_not_list_the_test_modifier() {
        match parse(&["--test", "--config", "--waybar-status"]) {
            Err(ParseError::ConflictingCommands(flags)) => {
                assert_eq!(flags, vec!["--config", "--waybar-status"]);
                assert!(!flags.contains(&"--test"));
            }
            other => panic!("expected a conflict, got {other:?}"),
        }
    }

    #[test]
    fn conflict_display_lists_the_flags_in_order() {
        let error = parse(&["--config", "--waybar-status"]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "conflicting commands: --config, --waybar-status"
        );
    }

    // --- ParseError Display ----------------------------------------------

    #[test]
    fn unknown_argument_display_quotes_the_argument() {
        let error = ParseError::UnknownArgument("--bogus".to_string());
        assert_eq!(error.to_string(), "unknown argument '--bogus'");
    }

    #[test]
    fn unknown_argument_display_keeps_the_raw_text() {
        let error = ParseError::UnknownArgument(" --bogus ".to_string());
        assert_eq!(error.to_string(), "unknown argument ' --bogus '");
    }

    #[test]
    fn unknown_empty_argument_display() {
        let error = ParseError::UnknownArgument(String::new());
        assert_eq!(error.to_string(), "unknown argument ''");
    }

    #[test]
    fn missing_value_display_names_the_flag() {
        let error = ParseError::MissingValue("--set-sidetone");
        assert_eq!(error.to_string(), "missing value for --set-sidetone");
    }

    #[test]
    fn invalid_value_display_names_flag_value_and_range() {
        let error = ParseError::InvalidValue {
            flag: "--increase",
            value: "0".to_string(),
            min: 1,
            max: 128,
        };
        assert_eq!(
            error.to_string(),
            "invalid value '0' for --increase: expected a number between 1 and 128"
        );
    }

    #[test]
    fn invalid_device_display_names_the_value() {
        let error = ParseError::InvalidDevice("bogus".to_string());
        assert_eq!(
            error.to_string(),
            "invalid device 'bogus': expected VID:PID in hex (e.g. 1038:12ad)"
        );
    }

    #[test]
    fn invalid_profile_name_display_names_flag_value_and_reason() {
        let error = ParseError::InvalidProfileName {
            flag: "--eq-profile",
            value: "   ".to_string(),
            reason: "Profile name cannot be empty".to_string(),
        };
        assert_eq!(
            error.to_string(),
            "invalid value '   ' for --eq-profile: Profile name cannot be empty"
        );
    }

    #[test]
    fn invalid_profile_name_display_escapes_control_characters() {
        let error = ParseError::InvalidProfileName {
            flag: "--eq-profile",
            value: "Bad\nName\t\u{1b}[31m".to_string(),
            reason: "Profile name cannot contain control characters".to_string(),
        };
        let displayed = error.to_string();
        assert!(
            !displayed.chars().any(char::is_control),
            "raw control character in {displayed:?}"
        );
        assert!(
            displayed.contains("Bad\\nName\\t\\u{1b}[31m"),
            "{displayed:?}"
        );
    }

    #[test]
    fn conflicting_devices_display_both_values() {
        let error = ParseError::ConflictingDevices {
            first: device_id(0xf00b, 0xa00c),
            second: device_id(0x1b1c, 0x0a4f),
        };
        assert_eq!(
            error.to_string(),
            "conflicting --device values: f00b:a00c, 1b1c:0a4f"
        );
    }

    #[test]
    fn conflicting_commands_display_for_three_flags() {
        let error = ParseError::ConflictingCommands(vec![
            "--config",
            "--waybar-status",
            "--toggle-sidetone",
        ]);
        assert_eq!(
            error.to_string(),
            "conflicting commands: --config, --waybar-status, --toggle-sidetone"
        );
    }

    #[test]
    fn parse_error_implements_the_error_trait() {
        let error: Box<dyn std::error::Error> = Box::new(ParseError::UnknownArgument("x".into()));
        assert_eq!(error.to_string(), "unknown argument 'x'");
    }

    // --- Accepted input shapes -------------------------------------------

    #[test]
    fn parse_accepts_owned_strings() {
        let args = vec!["--test".to_string(), "--waybar-status".to_string()];
        let cli = Cli::parse(args).unwrap();
        assert_eq!(cli.mode, Mode::Test);
        assert_eq!(cli.command, Command::WaybarStatus);
    }

    #[test]
    fn parse_accepts_an_arbitrary_iterator() {
        let cli = Cli::parse(["--config", "--test"].into_iter().map(str::to_string)).unwrap();
        assert_eq!(cli.mode, Mode::Test);
        assert_eq!(cli.command, Command::Config);
    }

    // --- Order independence ----------------------------------------------

    #[test]
    fn help_flag_order_does_not_matter() {
        for permutation in permutations(&["-h", "--help"]) {
            let cli = parse(&permutation).unwrap();
            assert_eq!(cli.command, Command::Help, "{permutation:?}");
        }
    }

    #[test]
    fn test_modifier_position_does_not_matter() {
        for permutation in permutations(&["--test", "--config"]) {
            let cli = parse(&permutation).unwrap();
            assert_eq!(cli.mode, Mode::Test, "{permutation:?}");
            assert_eq!(cli.command, Command::Config, "{permutation:?}");
        }
    }

    #[test]
    fn repeated_identical_arguments_are_order_independent() {
        for permutation in permutations(&["--test", "--toggle-sidetone", "--test"]) {
            let cli = parse(&permutation).unwrap();
            assert_eq!(cli.mode, Mode::Test, "{permutation:?}");
            assert_eq!(cli.command, Command::ToggleSidetone, "{permutation:?}");
        }
    }

    // --- Help text --------------------------------------------------------

    #[test]
    fn help_text_starts_with_the_binary_name() {
        assert!(help_text().starts_with("headset-tui - HeadsetControl integration for Waybar"));
    }

    #[test]
    fn help_text_includes_the_usage_header() {
        assert!(help_text().contains("USAGE:"));
        assert!(help_text().contains("headset-tui [OPTIONS]"));
    }

    #[test]
    fn help_text_mentions_every_command_flag() {
        let text = help_text();
        for flag in COMMAND_FLAGS {
            assert!(text.contains(flag), "help text does not mention {flag}");
        }
    }

    #[test]
    fn help_text_mentions_the_short_help_flag() {
        assert!(help_text().contains("-h, --help"));
    }

    #[test]
    fn help_text_mentions_the_test_modifier() {
        assert!(help_text().contains("--test"));
    }

    #[test]
    fn help_text_explains_that_test_mode_is_simulated() {
        assert!(help_text().contains("simulated"));
    }

    #[test]
    fn help_text_mentions_the_mock_device_option() {
        assert!(help_text().contains("--test-device"));
    }

    #[test]
    fn help_text_documents_the_tui_default() {
        assert!(help_text().contains("Launch the interactive TUI"));
    }

    #[test]
    fn help_text_explains_the_toggle_fallback() {
        assert!(help_text().contains("default or last level"));
    }

    #[test]
    fn help_text_documents_the_sidetone_change_commands() {
        let text = help_text();
        assert!(text.contains("--increase [N]"));
        assert!(text.contains("--decrease [N]"));
        assert!(text.contains("--set-sidetone <N>"));
        assert!(text.contains("default 1"));
        assert!(text.contains("1-128"));
        assert!(text.contains("0-128"));
    }

    #[test]
    fn help_text_documents_the_equalizer_profile_commands() {
        let text = help_text();
        assert!(text.contains("--eq-profile <name>"));
        assert!(text.contains("--eq-profile=<name>"));
        assert!(text.contains("--list-eq-profiles"));
        assert!(text.contains("name<TAB>kind<TAB>N bands"));
        assert!(text.contains("profiles.test.toml"));
        assert!(text.contains("probes HeadsetControl's status"));
        assert!(text.contains("falls back to `unknown`"));
        assert!(text.contains("warnings on stderr"));
        assert!(text.contains("and exits 0"));
        assert!(text.contains("requires the matching\n    equalizer capability"));
        assert!(text.contains("requested equalizer\n       profile that cannot be found"));
        assert!(!text.contains("without contacting"));
        assert!(text.contains("EXIT CODES:"));
        assert!(text.contains("conflicting commands"));
    }

    #[test]
    fn help_text_documents_the_device_modifier() {
        let text = help_text();
        assert!(text.contains("--device <VID:PID>"));
        assert!(text.contains("--device=VID:PID"));
        assert!(text.contains("VID:PID in hex"));
        assert!(text.contains("config.toml"));
        assert!(text.contains("f00b:a00c"));
    }

    #[test]
    fn help_text_does_not_use_the_old_binary_name() {
        assert!(!help_text().contains("wb-headset"));
    }
}
