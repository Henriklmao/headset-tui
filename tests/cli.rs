//! Integration tests for the command line surface of the `headset-tui` binary.
//!
//! Most argument handling is exercised directly: `--help`, parse errors, and
//! the offline `--list-eq-profiles` command. `--eq-profile` runs against a
//! fake `headsetcontrol` script in a temporary `PATH` and isolated `HOME`, so
//! these tests need neither a real headset nor a real `headsetcontrol`.
//! Commands that need a terminal (`--config`, the TUI) and the remaining
//! headset commands are covered by unit tests in `src/cli.rs` and
//! `src/app.rs`.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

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

fn temp_dir() -> TempDir {
    tempfile::tempdir().expect("create temp dir")
}

fn run_with_env(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(BIN);
    command.args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    command
        .output()
        .unwrap_or_else(|error| panic!("failed to run {BIN}: {error}"))
}

fn write_home_file(home: &Path, relative: &str, content: &str) {
    let path = home.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

fn run_profiles_list(home: &Path, args: &[&str]) -> Output {
    let no_bin = home.join("no-headsetcontrol");
    fs::create_dir_all(&no_bin).unwrap();
    let home_text = home.to_str().unwrap();
    let no_bin_text = no_bin.to_str().unwrap();
    run_with_env(args, &[("HOME", home_text), ("PATH", no_bin_text)])
}

#[cfg(unix)]
struct FakeHeadset {
    _bin: TempDir,
    log: std::path::PathBuf,
    status: std::path::PathBuf,
}

#[cfg(unix)]
impl FakeHeadset {
    fn new(status_json: &str) -> Self {
        Self::with_write_exit(status_json, 0)
    }

    fn with_write_failure(status_json: &str) -> Self {
        Self::with_write_exit(status_json, 1)
    }

    fn with_write_exit(status_json: &str, write_exit: i32) -> Self {
        let bin = temp_dir();
        let log = bin.path().join("invocations.log");
        let status = bin.path().join("status.json");
        fs::write(&status, status_json).unwrap();
        let script = bin.path().join("headsetcontrol");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$FAKE_LOG\"\nfor arg in \"$@\"; do\n  if [ \"$arg\" = \"-o\" ]; then\n    cat \"$FAKE_STATUS\"\n    exit 0\n  fi\ndone\nexit {write_exit}\n"
            ),
        )
        .unwrap();
        let mut permissions = fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&script, permissions).unwrap();
        Self {
            _bin: bin,
            log,
            status,
        }
    }

    fn run(&self, home: &Path, args: &[&str]) -> Output {
        let path = format!("{}:/usr/bin:/bin", self._bin.path().to_str().unwrap());
        run_with_env(
            args,
            &[
                ("HOME", home.to_str().unwrap()),
                ("PATH", path.as_str()),
                ("FAKE_LOG", self.log.to_str().unwrap()),
                ("FAKE_STATUS", self.status.to_str().unwrap()),
            ],
        )
    }

    fn invocations(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn log_exists(&self) -> bool {
        self.log.exists()
    }
}

#[cfg(unix)]
const EQ_STATUS_JSON: &str = r#"{
  "devices": [
    {
      "status": "success",
      "vendor": "HeadsetControl",
      "product": "Test Device",
      "id_vendor": "0xf00b",
      "id_product": "0xa00c",
      "capabilities_str": ["sidetone", "equalizer", "parametric equalizer"],
      "battery": {"status": "BATTERY_AVAILABLE", "level": 42},
      "equalizer": {
        "bands": 3,
        "baseline": 0,
        "step": 0.5,
        "min": -12,
        "max": 12
      }
    }
  ]
}"#;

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
        "--eq-profile",
        "--list-eq-profiles",
        "--config",
        "--install-waybar-config",
        "-h, --help",
    ] {
        assert!(text.contains(flag), "help output does not mention {flag}");
    }
}

#[test]
fn help_documents_the_equalizer_profile_commands() {
    let text = stdout(&run(&["--help"]));
    assert!(text.contains("--eq-profile <name>"));
    assert!(text.contains("--eq-profile=<name>"));
    assert!(text.contains("--list-eq-profiles"));
    assert!(text.contains("name<TAB>kind<TAB>N bands"));
    assert!(text.contains("profiles.test.toml"));
    assert!(text.contains("probes HeadsetControl's status"));
    assert!(text.contains("falls back to `unknown`"));
    assert!(text.contains("warnings on stderr"));
    assert!(text.contains("and exits 0"));
    assert!(text.contains("requested equalizer"));
    assert!(text.contains("profile that cannot be found"));
    assert!(!text.contains("without contacting"));
    assert!(text.contains("conflicting commands"));
    assert!(text.contains("EXIT CODES:"));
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

// --- Equalizer profile argument errors ------------------------------------

#[test]
fn missing_eq_profile_value_exits_with_code_two() {
    for args in [
        &["--eq-profile"][..],
        &["--eq-profile", "--test"][..],
        &["--eq-profile", "--config"][..],
    ] {
        let output = run(args);
        assert_eq!(exit_code(&output), 2, "{args:?}");
        assert!(stdout(&output).is_empty(), "{args:?}");
        let text = stderr(&output);
        assert!(
            text.contains("missing value for --eq-profile"),
            "{args:?}: {text}"
        );
        assert!(
            text.contains("Run 'headset-tui --help' for usage."),
            "{args:?}: {text}"
        );
    }
}

#[test]
fn invalid_eq_profile_names_exit_with_code_two() {
    let too_long = format!("--eq-profile={}", "x".repeat(33));
    let cases: Vec<Vec<String>> = vec![
        vec!["--eq-profile".to_string(), String::new()],
        vec!["--eq-profile".to_string(), "   ".to_string()],
        vec!["--eq-profile".to_string(), "Bad\nName".to_string()],
        vec!["--eq-profile".to_string(), "Bad\tName".to_string()],
        vec!["--eq-profile".to_string(), "\u{1b}[31m".to_string()],
        vec!["--eq-profile".to_string(), "x".repeat(33)],
        vec!["--eq-profile=".to_string()],
        vec!["--eq-profile=   ".to_string()],
        vec!["--eq-profile=Bad\nName".to_string()],
        vec![too_long],
    ];
    for args in cases {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = run(&refs);
        assert_eq!(exit_code(&output), 2, "{args:?}");
        assert!(stdout(&output).is_empty(), "{args:?}");
        let text = stderr(&output);
        assert!(text.contains("invalid value"), "{args:?}: {text}");
        assert!(text.contains("--eq-profile"), "{args:?}: {text}");
        assert!(
            text.contains("Run 'headset-tui --help' for usage."),
            "{args:?}: {text}"
        );
        assert!(!text.contains('\u{1b}'), "raw ESC in stderr: {text:?}");
        let raw_value = if args.len() > 1 {
            args[1].as_str()
        } else {
            args[0]
                .strip_prefix("--eq-profile=")
                .unwrap_or(args[0].as_str())
        };
        if raw_value.contains('\n') {
            assert!(text.contains("Bad\\nName"), "{args:?}: {text:?}");
            assert!(!text.contains("Bad\nName"), "{args:?}: {text:?}");
        }
        if raw_value.contains('\t') {
            assert!(text.contains("Bad\\tName"), "{args:?}: {text:?}");
            assert!(!text.contains("Bad\tName"), "{args:?}: {text:?}");
        }
        if raw_value.contains('\u{1b}') {
            assert!(text.contains("\\u{1b}[31m"), "{args:?}: {text:?}");
        }
    }
}

// --- --list-eq-profiles ---------------------------------------------------

fn read_home_file(home: &Path, relative: &str) -> String {
    fs::read_to_string(home.join(relative)).unwrap()
}

fn read_toml(home: &Path, relative: &str) -> toml::Value {
    toml::from_str(&read_home_file(home, relative)).unwrap()
}

fn float_array(value: &toml::Value) -> Vec<f64> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            item.as_float()
                .or_else(|| item.as_integer().map(|number| number as f64))
                .unwrap()
        })
        .collect()
}

#[test]
fn list_eq_profiles_prints_test_mode_profiles_in_name_order() {
    let home = temp_dir();
    let test_profiles = r#"
[devices."f00b:a00c".profiles.Vocal]
kind = "parametric"
bands = [
  { freq = 250, gain = -2.0, q = 1.0, kind = "lowshelf" },
  { freq = 1000, gain = 3.0, q = 2.0, kind = "peaking" },
]

[devices."f00b:a00c".profiles.Bass]
kind = "custom"
bands = [4.0, 2.0, 0.0]
"#;
    let normal_profiles = r#"
[devices."f00b:a00c".profiles.Real]
kind = "custom"
bands = [0.0]
"#;
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        test_profiles,
    );
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.toml",
        normal_profiles,
    );

    let output = run_profiles_list(
        home.path(),
        &["--list-eq-profiles", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "Bass\tcustom\t3 bands\nVocal\tparametric\t2 bands\n"
    );
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert_eq!(
        read_home_file(home.path(), ".config/headset-tui/profiles.test.toml"),
        test_profiles
    );
    assert_eq!(
        read_home_file(home.path(), ".config/headset-tui/profiles.toml"),
        normal_profiles
    );
    assert!(
        !home.path().join(".config/headset-tui/config.toml").exists(),
        "listing profiles must not create config.toml"
    );
    assert!(
        !home
            .path()
            .join(".config/headset-tui/config.test.toml")
            .exists(),
        "listing profiles must not create config.test.toml"
    );
}

#[test]
fn list_eq_profiles_uses_normal_profiles_and_resolves_config_device() {
    let home = temp_dir();
    let profiles = r#"
[devices."f00b:a00c".profiles.Normal]
kind = "custom"
bands = [1.0, 2.0, 3.0]

[devices."1038:12ad".profiles.Other]
kind = "parametric"
bands = [{ freq = 250, gain = -2.0, q = 1.0, kind = "lowshelf" }]
"#;
    write_home_file(
        home.path(),
        ".config/headset-tui/config.toml",
        "device = \"f00b:a00c\"\n",
    );
    write_home_file(home.path(), ".config/headset-tui/profiles.toml", profiles);

    let output = run_profiles_list(home.path(), &["--list-eq-profiles"]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "Normal\tcustom\t3 bands\n");
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));

    let output = run_profiles_list(
        home.path(),
        &["--list-eq-profiles", "--device", "1038:12ad"],
    );
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "Other\tparametric\t1 bands\n");
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
}

#[test]
fn list_eq_profiles_empty_or_missing_file_prints_nothing() {
    let home = temp_dir();
    let output = run_profiles_list(
        home.path(),
        &["--list-eq-profiles", "--test", "--device", "f00b:a00c"],
    );
    assert_eq!(exit_code(&output), 0);
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));

    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        "  \n",
    );
    let output = run_profiles_list(
        home.path(),
        &["--list-eq-profiles", "--test", "--device", "f00b:a00c"],
    );
    assert_eq!(exit_code(&output), 0);
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert_eq!(
        read_home_file(home.path(), ".config/headset-tui/profiles.test.toml"),
        "  \n"
    );
    assert!(
        !home
            .path()
            .join(".config/headset-tui/config.test.toml")
            .exists(),
        "listing profiles must not create config.test.toml"
    );
}

#[test]
fn list_eq_profiles_warns_about_invalid_entries_and_lists_valid_ones() {
    let home = temp_dir();
    let profiles = r#"
[devices."f00b:a00c".profiles.Good]
kind = "custom"
bands = [1.0, 2.0, 3.0]

[devices."f00b:a00c".profiles.Broken]
kind = "custom"
bands = []
"#;
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        profiles,
    );

    let output = run_profiles_list(
        home.path(),
        &["--list-eq-profiles", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "Good\tcustom\t3 bands\n");
    let text = stderr(&output);
    assert!(text.contains("headset-tui: warning:"), "{text}");
    assert!(text.contains("Broken"), "{text}");
    assert!(text.contains("skipped"), "{text}");
    assert_eq!(
        read_home_file(home.path(), ".config/headset-tui/profiles.test.toml"),
        profiles
    );
}

#[test]
fn list_eq_profiles_unparseable_file_warns_and_succeeds_empty() {
    let home = temp_dir();
    let broken = "this is = [not toml";
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        broken,
    );

    let output = run_profiles_list(
        home.path(),
        &["--list-eq-profiles", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    let text = stderr(&output);
    assert!(text.contains("headset-tui: warning:"), "{text}");
    assert!(text.contains("Could not parse profiles"), "{text}");
    assert_eq!(
        read_home_file(home.path(), ".config/headset-tui/profiles.test.toml"),
        broken
    );
}

// --- --eq-profile ---------------------------------------------------------

#[cfg(unix)]
#[test]
fn list_eq_profiles_probes_device_in_test_mode_without_device_flag() {
    let fake = FakeHeadset::new(EQ_STATUS_JSON);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        CUSTOM_PROFILES,
    );

    let output = fake.run(home.path(), &["--list-eq-profiles", "--test"]);

    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "Bass\tcustom\t3 bands\n");
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert_eq!(fake.invocations(), vec!["--test-device -o json"]);
}

#[cfg(unix)]
#[test]
fn list_eq_profiles_test_mode_ignores_configured_real_device_and_prefers_mock() {
    let status = r#"{
      "devices": [
        {
          "status": "success",
          "vendor": "Corsair",
          "product": "CORSAIR HS70",
          "id_vendor": "0x1b1c",
          "id_product": "0x0a4f",
          "capabilities_str": ["sidetone"],
          "battery": {"status": "BATTERY_AVAILABLE", "level": 39}
        },
        {
          "status": "success",
          "vendor": "HeadsetControl",
          "product": "Test Device",
          "id_vendor": "0xf00b",
          "id_product": "0xa00c",
          "capabilities_str": ["sidetone"],
          "battery": {"status": "BATTERY_AVAILABLE", "level": 42}
        }
      ]
    }"#;
    let fake = FakeHeadset::new(status);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/config.test.toml",
        "device = \"1b1c:0a4f\"\n",
    );
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        CUSTOM_PROFILES,
    );

    let output = fake.run(home.path(), &["--list-eq-profiles", "--test"]);

    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "Bass\tcustom\t3 bands\n");
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert_eq!(fake.invocations(), vec!["--test-device -o json"]);
}

#[cfg(unix)]
#[test]
fn list_eq_profiles_does_not_probe_when_device_is_configured_or_given() {
    let fake = FakeHeadset::new(EQ_STATUS_JSON);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/config.toml",
        "device = \"f00b:a00c\"\n",
    );
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.toml",
        CUSTOM_PROFILES,
    );

    let output = fake.run(home.path(), &["--list-eq-profiles"]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "Bass\tcustom\t3 bands\n");
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert!(
        !fake.log_exists(),
        "configured device must not start headsetcontrol"
    );

    let output = fake.run(
        home.path(),
        &["--list-eq-profiles", "--device", "f00b:a00c"],
    );
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "Bass\tcustom\t3 bands\n");
    assert!(
        !fake.log_exists(),
        "explicit --device must not start headsetcontrol"
    );
}

#[test]
fn list_eq_profiles_falls_back_to_unknown_when_probe_fails() {
    let home = temp_dir();
    let profiles = r#"
[devices."unknown".profiles.Fallback]
kind = "custom"
bands = [1.0]
"#;
    write_home_file(home.path(), ".config/headset-tui/profiles.toml", profiles);
    let output = run_profiles_list(home.path(), &["--list-eq-profiles"]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "Fallback\tcustom\t1 bands\n");
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert!(
        !home.path().join(".config/headset-tui/config.toml").exists(),
        "listing profiles must not create config.toml"
    );

    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        profiles,
    );
    let output = run_profiles_list(home.path(), &["--list-eq-profiles", "--test"]);
    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "Fallback\tcustom\t1 bands\n");
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert!(
        !home
            .path()
            .join(".config/headset-tui/config.test.toml")
            .exists(),
        "listing profiles must not create config.test.toml"
    );
}

#[cfg(unix)]
#[test]
fn list_eq_profiles_falls_back_to_unknown_when_status_has_no_usb_id() {
    let status_without_id = r#"{
      "devices": [
        {
          "status": "success",
          "product": "Test Device",
          "capabilities_str": ["sidetone"],
          "battery": {"status": "BATTERY_AVAILABLE", "level": 42}
        }
      ]
    }"#;
    let fake = FakeHeadset::new(status_without_id);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        r#"
[devices."unknown".profiles.Fallback]
kind = "custom"
bands = [1.0]
"#,
    );

    let output = fake.run(home.path(), &["--list-eq-profiles", "--test"]);

    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "Fallback\tcustom\t1 bands\n");
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert_eq!(fake.invocations(), vec!["--test-device -o json"]);
}

const CUSTOM_PROFILES: &str = r#"
[devices."f00b:a00c".profiles.Bass]
kind = "custom"
bands = [4.0, 2.0, 0.0]
"#;

const PARAMETRIC_PROFILES: &str = r#"
[devices."f00b:a00c".profiles.Vocal]
kind = "parametric"
bands = [
  { freq = 250, gain = -2.0, q = 1.0, kind = "lowshelf" },
  { freq = 1000, gain = 3.0, q = 2.0, kind = "peaking" },
]
"#;

#[cfg(unix)]
#[test]
fn eq_profile_conflicts_exit_two_without_running_headsetcontrol() {
    let fake = FakeHeadset::new(EQ_STATUS_JSON);
    let home = temp_dir();
    for args in [
        &["--eq-profile", "Bass", "--config"][..],
        &["--list-eq-profiles", "--waybar-status"][..],
        &["--eq-profile", "Bass", "--list-eq-profiles"][..],
        &["--eq-profile", "Bass", "--toggle-sidetone"][..],
    ] {
        let output = fake.run(home.path(), args);
        assert_eq!(exit_code(&output), 2, "{args:?}");
        assert!(stdout(&output).is_empty(), "{args:?}");
        let text = stderr(&output);
        assert!(text.contains("conflicting commands"), "{args:?}: {text}");
        assert!(
            text.contains("Run 'headset-tui --help' for usage."),
            "{args:?}: {text}"
        );
    }
    assert!(
        !fake.log_exists(),
        "conflicts must not start headsetcontrol"
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_custom_writes_curve_and_updates_cache() {
    let fake = FakeHeadset::new(EQ_STATUS_JSON);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        CUSTOM_PROFILES,
    );
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.toml",
        "# sentinel\n",
    );

    let output = fake.run(
        home.path(),
        &["--eq-profile", "Bass", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "Applied equalizer profile \"Bass\" (custom, 3 bands)\n"
    );
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert_eq!(
        fake.invocations(),
        vec![
            "--test-device -d f00b:a00c -o json",
            "--test-device -d f00b:a00c -e 4,2,0",
        ]
    );

    let cache = read_toml(home.path(), ".cache/headset-tui-device-state.test");
    let device = &cache["devices"]["f00b:a00c"];
    assert_eq!(device["equalizer_mode"].as_str(), Some("custom"));
    assert_eq!(float_array(&device["equalizer_curve"]), vec![4.0, 2.0, 0.0]);
    assert_eq!(
        read_home_file(home.path(), ".config/headset-tui/profiles.test.toml"),
        CUSTOM_PROFILES
    );
    assert_eq!(
        read_home_file(home.path(), ".config/headset-tui/profiles.toml"),
        "# sentinel\n"
    );
    assert!(
        !home
            .path()
            .join(".config/headset-tui/config.test.toml")
            .exists(),
        "applying a profile must not create config.test.toml"
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_implicit_test_device_applies_and_updates_cache() {
    let fake = FakeHeadset::new(EQ_STATUS_JSON);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        CUSTOM_PROFILES,
    );

    let output = fake.run(home.path(), &["--eq-profile", "Bass", "--test"]);

    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "Applied equalizer profile \"Bass\" (custom, 3 bands)\n"
    );
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert_eq!(
        fake.invocations(),
        vec![
            "--test-device -o json",
            "--test-device -d f00b:a00c -e 4,2,0",
        ]
    );

    let cache = read_toml(home.path(), ".cache/headset-tui-device-state.test");
    let device = &cache["devices"]["f00b:a00c"];
    assert_eq!(device["equalizer_mode"].as_str(), Some("custom"));
    assert_eq!(float_array(&device["equalizer_curve"]), vec![4.0, 2.0, 0.0]);
    assert!(
        !home
            .path()
            .join(".config/headset-tui/config.test.toml")
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_backend_write_failure_exits_one_and_keeps_cache() {
    let fake = FakeHeadset::with_write_failure(EQ_STATUS_JSON);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        CUSTOM_PROFILES,
    );
    let cached =
        "[devices.\"f00b:a00c\"]\nequalizer_mode = \"preset\"\nequalizer_curve = [1.0, 1.0, 1.0]\n";
    write_home_file(home.path(), ".cache/headset-tui-device-state.test", cached);

    let output = fake.run(
        home.path(),
        &["--eq-profile", "Bass", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 1, "stderr: {}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    let text = stderr(&output);
    assert!(
        text.contains("headsetcontrol exited with status 1"),
        "{text}"
    );
    assert_eq!(
        fake.invocations(),
        vec![
            "--test-device -d f00b:a00c -o json",
            "--test-device -d f00b:a00c -e 4,2,0",
        ]
    );
    assert_eq!(
        read_home_file(home.path(), ".cache/headset-tui-device-state.test"),
        cached
    );
    assert!(
        !home
            .path()
            .join(".config/headset-tui/config.test.toml")
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_parametric_writes_bands_and_updates_cache() {
    let fake = FakeHeadset::new(EQ_STATUS_JSON);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        PARAMETRIC_PROFILES,
    );

    let output = fake.run(
        home.path(),
        &["--eq-profile", "Vocal", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "Applied equalizer profile \"Vocal\" (parametric, 2 bands)\n"
    );
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert_eq!(
        fake.invocations(),
        vec![
            "--test-device -d f00b:a00c -o json",
            "--test-device -d f00b:a00c --parametric-equalizer 250,-2,1,lowshelf;1000,3,2,peaking",
        ]
    );

    let cache = read_toml(home.path(), ".cache/headset-tui-device-state.test");
    let device = &cache["devices"]["f00b:a00c"];
    assert_eq!(device["equalizer_mode"].as_str(), Some("parametric"));
    let bands = device["parametric_equalizer"].as_array().unwrap();
    assert_eq!(bands.len(), 2);
    assert_eq!(bands[0]["freq"].as_integer(), Some(250));
    assert_eq!(bands[0]["gain"].as_float(), Some(-2.0));
    assert_eq!(bands[0]["q"].as_float(), Some(1.0));
    assert_eq!(bands[0]["kind"].as_str(), Some("lowshelf"));
    assert_eq!(bands[1]["freq"].as_integer(), Some(1000));
    assert_eq!(bands[1]["gain"].as_float(), Some(3.0));
    assert_eq!(bands[1]["q"].as_float(), Some(2.0));
    assert_eq!(bands[1]["kind"].as_str(), Some("peaking"));
    assert_eq!(
        read_home_file(home.path(), ".config/headset-tui/profiles.test.toml"),
        PARAMETRIC_PROFILES
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_validation_failure_exits_one_without_writing() {
    let fake = FakeHeadset::new(EQ_STATUS_JSON);
    let home = temp_dir();
    let profiles = r#"
[devices."f00b:a00c".profiles.Bad]
kind = "custom"
bands = [1.0, 2.0]
"#;
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        profiles,
    );

    let output = fake.run(
        home.path(),
        &["--eq-profile", "Bad", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 1, "stderr: {}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    let text = stderr(&output);
    assert!(text.contains("Profile \"Bad\""), "{text}");
    assert!(text.contains("needs 3 bands"), "{text}");
    assert_eq!(
        fake.invocations(),
        vec!["--test-device -d f00b:a00c -o json"]
    );
    assert!(
        !home
            .path()
            .join(".cache/headset-tui-device-state.test")
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_unsupported_custom_capability_exits_one_without_writing() {
    let no_eq_status = r#"{
      "devices": [
        {
          "status": "success",
          "vendor": "HeadsetControl",
          "product": "Test Device",
          "id_vendor": "0xf00b",
          "id_product": "0xa00c",
          "capabilities_str": ["sidetone", "parametric equalizer"],
          "battery": {"status": "BATTERY_AVAILABLE", "level": 42}
        }
      ]
    }"#;
    let fake = FakeHeadset::new(no_eq_status);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        CUSTOM_PROFILES,
    );

    let output = fake.run(
        home.path(),
        &["--eq-profile", "Bass", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 1, "stderr: {}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    let text = stderr(&output);
    assert!(text.contains("Profile \"Bass\""), "{text}");
    assert!(
        text.contains("does not support the \"equalizer\" capability"),
        "{text}"
    );
    assert_eq!(
        fake.invocations(),
        vec!["--test-device -d f00b:a00c -o json"]
    );
    assert!(
        !home
            .path()
            .join(".cache/headset-tui-device-state.test")
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_unsupported_parametric_capability_exits_one_without_writing() {
    let no_param_eq_status = r#"{
      "devices": [
        {
          "status": "success",
          "vendor": "HeadsetControl",
          "product": "Test Device",
          "id_vendor": "0xf00b",
          "id_product": "0xa00c",
          "capabilities_str": ["sidetone", "equalizer"],
          "battery": {"status": "BATTERY_AVAILABLE", "level": 42},
          "equalizer": {
            "bands": 3,
            "baseline": 0,
            "step": 0.5,
            "min": -12,
            "max": 12
          }
        }
      ]
    }"#;
    let fake = FakeHeadset::new(no_param_eq_status);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        PARAMETRIC_PROFILES,
    );

    let output = fake.run(
        home.path(),
        &["--eq-profile", "Vocal", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 1, "stderr: {}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    let text = stderr(&output);
    assert!(text.contains("Profile \"Vocal\""), "{text}");
    assert!(
        text.contains("does not support the \"parametric equalizer\" capability"),
        "{text}"
    );
    assert_eq!(
        fake.invocations(),
        vec!["--test-device -d f00b:a00c -o json"]
    );
    assert!(
        !home
            .path()
            .join(".cache/headset-tui-device-state.test")
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_unknown_name_exits_two_without_writing() {
    let fake = FakeHeadset::new(EQ_STATUS_JSON);
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        CUSTOM_PROFILES,
    );

    let output = fake.run(
        home.path(),
        &["--eq-profile", "Missing", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 2, "stderr: {}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    let text = stderr(&output);
    assert!(
        text.contains("unknown equalizer profile \"Missing\" for device f00b:a00c"),
        "{text}"
    );
    assert_eq!(
        fake.invocations(),
        vec!["--test-device -d f00b:a00c -o json"]
    );
    assert!(
        !home
            .path()
            .join(".cache/headset-tui-device-state.test")
            .exists()
    );
    assert_eq!(
        read_home_file(home.path(), ".config/headset-tui/profiles.test.toml"),
        CUSTOM_PROFILES
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_unknown_name_for_other_device_exits_two() {
    let fake = FakeHeadset::new(EQ_STATUS_JSON);
    let home = temp_dir();
    let profiles = r#"
[devices."1038:12ad".profiles.Bass]
kind = "custom"
bands = [4.0, 2.0, 0.0]
"#;
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        profiles,
    );

    let output = fake.run(
        home.path(),
        &["--eq-profile", "Bass", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 2, "stderr: {}", stderr(&output));
    let text = stderr(&output);
    assert!(
        text.contains("unknown equalizer profile \"Bass\" for device f00b:a00c"),
        "{text}"
    );
    assert_eq!(
        fake.invocations(),
        vec!["--test-device -d f00b:a00c -o json"]
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_unparseable_file_warns_and_exits_two() {
    let fake = FakeHeadset::new(EQ_STATUS_JSON);
    let home = temp_dir();
    let broken = "this is = [not toml";
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        broken,
    );

    let output = fake.run(
        home.path(),
        &["--eq-profile", "Bass", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 2, "stderr: {}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    let text = stderr(&output);
    assert!(text.contains("headset-tui: warning:"), "{text}");
    assert!(text.contains("Could not parse profiles"), "{text}");
    assert!(
        text.contains("unknown equalizer profile \"Bass\" for device f00b:a00c"),
        "{text}"
    );
    assert!(text.contains("profiles file has errors"), "{text}");
    assert_eq!(
        fake.invocations(),
        vec!["--test-device -d f00b:a00c -o json"]
    );
    assert_eq!(
        read_home_file(home.path(), ".config/headset-tui/profiles.test.toml"),
        broken
    );
}

#[cfg(unix)]
#[test]
fn eq_profile_status_failure_exits_one_with_clear_error() {
    let fake = FakeHeadset::new("not json");
    let home = temp_dir();
    write_home_file(
        home.path(),
        ".config/headset-tui/profiles.test.toml",
        CUSTOM_PROFILES,
    );

    let output = fake.run(
        home.path(),
        &["--eq-profile", "Bass", "--test", "--device", "f00b:a00c"],
    );

    assert_eq!(exit_code(&output), 1, "stderr: {}", stderr(&output));
    assert!(stdout(&output).is_empty(), "{}", stdout(&output));
    let text = stderr(&output);
    assert!(
        text.contains("could not parse headsetcontrol output"),
        "{text}"
    );
    assert_eq!(
        fake.invocations(),
        vec!["--test-device -d f00b:a00c -o json"]
    );
    assert!(
        !home
            .path()
            .join(".cache/headset-tui-device-state.test")
            .exists()
    );
}
