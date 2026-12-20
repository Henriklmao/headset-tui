//! Integration tests for the command line surface of the `headset-tui` binary.
//!
//! Only argument handling is exercised here: `--help` and the error paths.
//! Commands that need a headset or a terminal (`--waybar-status`,
//! `--toggle-sidetone`, `--increase`, `--decrease`, `--set-sidetone`,
//! `--config`, the TUI) are covered by unit tests in `src/cli.rs` and
//! `src/app.rs` and never run as a real process, so these tests need neither a
//! headset nor `headsetcontrol`.

use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_headset-tui");

fn run(args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("failed to run {BIN}: {error}"))
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is not valid UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is not valid UTF-8")
}

fn exit_code(output: &Output) -> i32 {
    output
        .status
        .code()
        .expect("process was killed by a signal")
}

// --- --help ---------------------------------------------------------------

#[test]
fn help_exits_successfully() {
    let output = run(&["--help"]);
    assert_eq!(exit_code(&output), 0);
    assert!(
        stderr(&output).is_empty(),
        "unexpected stderr: {}",
        stderr(&output)
    );
}

#[test]
fn help_prints_the_usage_header() {
    let output = run(&["--help"]);
    let text = stdout(&output);
    assert!(text.starts_with("headset-tui - HeadsetControl integration for Waybar"));
    assert!(text.contains("USAGE:"));
    assert!(text.contains("headset-tui [OPTIONS]"));
}

#[test]
fn help_lists_every_command_flag() {
    let text = stdout(&run(&["--help"]));
    for flag in [
        "--waybar-status",
        "--toggle-sidetone",
        "--increase",
        "--decrease",
        "--set-sidetone",
        "--config",
        "--install-waybar-config",
        "-h, --help",
    ] {
        assert!(text.contains(flag), "help output does not mention {flag}");
    }
}

#[test]
fn help_documents_the_sidetone_change_values() {
    let text = stdout(&run(&["--help"]));
    assert!(text.contains("--increase [N]"));
    assert!(text.contains("--decrease [N]"));
    assert!(text.contains("--set-sidetone <N>"));
    assert!(text.contains("default 1"));
    assert!(text.contains("1-128"));
    assert!(text.contains("0-128"));
}

#[test]
fn help_documents_the_device_modifier() {
    let text = stdout(&run(&["--help"]));
    assert!(text.contains("--device <VID:PID>"));
    assert!(text.contains("--device=VID:PID"));
    assert!(text.contains("config.toml"));
    assert!(text.contains("f00b:a00c"));
}

#[test]
fn help_documents_the_test_modifier() {
    let text = stdout(&run(&["--help"]));
    assert!(text.contains("--test"));
    assert!(text.contains("--test-device"));
    assert!(text.contains("simulated"));
}

#[test]
fn help_does_not_use_the_old_binary_name() {
    assert!(!stdout(&run(&["--help"])).contains("wb-headset"));
}

#[test]
fn short_help_exits_successfully() {
    let output = run(&["-h"]);
    assert_eq!(exit_code(&output), 0);
    assert!(stderr(&output).is_empty());
}

#[test]
fn short_help_matches_long_help() {
    let long = run(&["--help"]);
    let short = run(&["-h"]);
    assert_eq!(long.stdout, short.stdout);
}

#[test]
fn help_works_together_with_the_test_modifier() {
    let output = run(&["--test", "--help"]);
    assert_eq!(exit_code(&output), 0);
    assert!(stdout(&output).contains("USAGE:"));
}

// --- Unknown arguments ----------------------------------------------------

#[test]
fn unknown_argument_exits_with_code_two() {
    assert_eq!(exit_code(&run(&["--bogus"])), 2);
}

#[test]
fn unknown_argument_is_reported_on_stderr() {
    let output = run(&["--bogus"]);
    assert!(stderr(&output).contains("unknown argument"));
    assert!(stderr(&output).contains("--bogus"));
}

#[test]
fn unknown_argument_prints_nothing_on_stdout() {
    assert!(stdout(&run(&["--bogus"])).is_empty());
}

#[test]
fn unknown_argument_suggests_the_help_command() {
    let text = stderr(&run(&["--bogus"]));
    assert!(text.contains("Run 'headset-tui --help' for usage."));
}

#[test]
fn unknown_short_argument_exits_with_code_two() {
    let output = run(&["-z"]);
    assert_eq!(exit_code(&output), 2);
    assert!(stderr(&output).contains("unknown argument '-z'"));
}

#[test]
fn unknown_positional_argument_exits_with_code_two() {
    let output = run(&["status"]);
    assert_eq!(exit_code(&output), 2);
    assert!(stderr(&output).contains("unknown argument 'status'"));
}

#[test]
fn test_device_is_not_a_program_argument() {
    let output = run(&["--test-device"]);
    assert_eq!(exit_code(&output), 2);
    assert!(stderr(&output).contains("unknown argument '--test-device'"));
}

// --- Device selection -----------------------------------------------------

#[test]
fn missing_device_value_exits_with_code_two() {
    let output = run(&["--device"]);
    assert_eq!(exit_code(&output), 2);
    assert!(stdout(&output).is_empty());
    let text = stderr(&output);
    assert!(text.contains("missing value for --device"));
    assert!(text.contains("Run 'headset-tui --help' for usage."));
}

#[test]
fn invalid_device_value_exits_with_code_two() {
    for args in [
        &["--device", "bogus"][..],
        &["--device=10000:1"][..],
        &["--device", "f00b:a00c:1"][..],
    ] {
        let output = run(args);
        assert_eq!(exit_code(&output), 2, "{args:?}");
        assert!(stdout(&output).is_empty(), "{args:?}");
        let text = stderr(&output);
        assert!(text.contains("invalid device"), "{args:?}: {text}");
        assert!(text.contains("VID:PID"), "{args:?}: {text}");
    }
}

#[test]
fn conflicting_device_values_exit_with_code_two() {
    let output = run(&["--device", "f00b:a00c", "--device", "1b1c:0a4f", "--help"]);
    assert_eq!(exit_code(&output), 2);
    let text = stderr(&output);
    assert!(text.contains("conflicting --device values: f00b:a00c, 1b1c:0a4f"));
}

#[test]
fn duplicate_identical_device_values_are_accepted() {
    let output = run(&["--device", "f00b:a00c", "--device=0xF00B:0xA00C", "--help"]);
    assert_eq!(exit_code(&output), 0);
    assert!(stderr(&output).is_empty());
}

// --- Missing and invalid command values -----------------------------------

#[test]
fn missing_set_sidetone_value_exits_with_code_two() {
    let output = run(&["--set-sidetone"]);
    assert_eq!(exit_code(&output), 2);
    assert!(stdout(&output).is_empty());
    let text = stderr(&output);
    assert!(text.contains("missing value for --set-sidetone"));
    assert!(text.contains("Run 'headset-tui --help' for usage."));
}

#[test]
fn set_sidetone_without_value_before_test_modifier_exits_with_code_two() {
    let output = run(&["--set-sidetone", "--test"]);
    assert_eq!(exit_code(&output), 2);
    assert!(stderr(&output).contains("missing value for --set-sidetone"));
}

#[test]
fn invalid_increase_value_exits_with_code_two() {
    for args in [
        &["--increase", "0"][..],
        &["--increase=129"][..],
        &["--increase", "abc"][..],
    ] {
        let output = run(args);
        assert_eq!(exit_code(&output), 2, "{args:?}");
        assert!(stdout(&output).is_empty(), "{args:?}");
        let text = stderr(&output);
        assert!(text.contains("invalid value"), "{args:?}: {text}");
        assert!(text.contains("--increase"), "{args:?}: {text}");
        assert!(
            text.contains("expected a number between 1 and 128"),
            "{args:?}: {text}"
        );
    }
}

#[test]
fn invalid_decrease_value_exits_with_code_two() {
    let output = run(&["--decrease=0"]);
    assert_eq!(exit_code(&output), 2);
    let text = stderr(&output);
    assert!(text.contains("invalid value '0' for --decrease"));
    assert!(text.contains("expected a number between 1 and 128"));
}

#[test]
fn invalid_set_sidetone_value_exits_with_code_two() {
    let output = run(&["--set-sidetone", "129"]);
    assert_eq!(exit_code(&output), 2);
    let text = stderr(&output);
    assert!(text.contains("invalid value '129' for --set-sidetone"));
    assert!(text.contains("expected a number between 0 and 128"));
}

// --- Conflicting commands -------------------------------------------------

#[test]
fn conflicting_commands_exit_with_code_two() {
    assert_eq!(exit_code(&run(&["--config", "--waybar-status"])), 2);
}

#[test]
fn conflicting_commands_are_reported_on_stderr() {
    let text = stderr(&run(&["--config", "--waybar-status"]));
    assert!(text.contains("conflicting commands"));
    assert!(text.contains("--config"));
    assert!(text.contains("--waybar-status"));
}

#[test]
fn conflicting_commands_print_nothing_on_stdout() {
    assert!(stdout(&run(&["--config", "--waybar-status"])).is_empty());
}

#[test]
fn conflicting_commands_suggest_the_help_command() {
    let text = stderr(&run(&["--config", "--waybar-status"]));
    assert!(text.contains("Run 'headset-tui --help' for usage."));
}

#[test]
fn conflicting_commands_do_not_mention_the_test_modifier() {
    let text = stderr(&run(&["--test", "--config", "--toggle-sidetone"]));
    assert!(text.contains("conflicting commands: --config, --toggle-sidetone"));
}

#[test]
fn help_and_config_conflict() {
    assert_eq!(exit_code(&run(&["--help", "--config"])), 2);
    assert!(stderr(&run(&["--help", "--config"])).contains("conflicting commands"));
}

#[test]
fn sidetone_change_commands_conflict_with_other_commands() {
    let output = run(&["--increase", "5", "--config"]);
    assert_eq!(exit_code(&output), 2);
    let text = stderr(&output);
    assert!(text.contains("conflicting commands: --increase, --config"));
    assert!(text.contains("Run 'headset-tui --help' for usage."));
}
