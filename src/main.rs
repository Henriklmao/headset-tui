mod app;
mod cli;
mod color_picker;
mod config;
mod config_editor;
mod device_editor;
mod device_picker;
mod eq_profiles;
mod equalizer;
mod headset;
mod input;
mod keybinding;
mod tui;
mod ui;
mod waybar;
mod waybar_config;

use std::fmt;
use std::io;
use std::process::ExitCode;

use app::SidetoneChange;
use cli::{Cli, Command, Mode};
use headset::{DeviceId, Headset, HeadsetControl};

/// A runtime request that is invalid for the current profiles/device (exit 2).
#[derive(Debug)]
struct UsageError(String);

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UsageError {}

fn main() -> ExitCode {
    match Cli::parse(std::env::args().skip(1)) {
        Ok(cli) => match run(cli) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("headset-tui: {err}");
                let code = if err.downcast_ref::<UsageError>().is_some() {
                    2
                } else {
                    1
                };
                ExitCode::from(code)
            }
        },
        Err(err) => {
            eprintln!("headset-tui: {err}");
            eprintln!("Run 'headset-tui --help' for usage.");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let mode = cli.mode;
    let device = cli.device;

    match cli.command {
        Command::Help => {
            println!("{}", cli::help_text());
            Ok(())
        }
        Command::Config => {
            let stdin = io::stdin();
            let mut input = stdin.lock();
            let mut output = io::stdout();
            config::interactive_config(mode, &mut input, &mut output)?;
            Ok(())
        }
        Command::InstallWaybarConfig => install_waybar_config(),
        Command::WaybarStatus => {
            print_waybar_status(mode, device);
            Ok(())
        }
        Command::ToggleSidetone => toggle_sidetone(mode, device),
        Command::Increase(steps) => change_sidetone(mode, device, SidetoneChange::Increase(steps)),
        Command::Decrease(steps) => change_sidetone(mode, device, SidetoneChange::Decrease(steps)),
        Command::SetSidetone(level) => change_sidetone(mode, device, SidetoneChange::Set(level)),
        Command::EqProfile(name) => apply_eq_profile(mode, device, &name),
        Command::ListEqProfiles => list_eq_profiles(mode, device),
        Command::Tui => tui::run(mode, device),
    }
}

fn install_waybar_config() -> Result<(), Box<dyn std::error::Error>> {
    let Some((outcome, path)) = waybar_config::install_default()? else {
        println!(
            "No Waybar config found under ~/.config/waybar (checked config.jsonc, config.json, config)."
        );
        println!("Nothing was changed; add the custom/headsetcontrol module manually.");
        return Ok(());
    };

    match outcome {
        waybar_config::Outcome::AlreadyConfigured => {
            println!("headset-tui is already configured in {}", path.display());
        }
        waybar_config::Outcome::Updated {
            added_definition,
            added_to_modules_right,
            has_modules_right,
        } => {
            if added_definition && added_to_modules_right {
                println!(
                    "Added custom/headsetcontrol to modules-right in {}",
                    path.display()
                );
            } else if added_definition {
                println!(
                    "Added the custom/headsetcontrol definition to {}",
                    path.display()
                );
                if !has_modules_right {
                    println!(
                        "No modules-right array was found; add \"custom/headsetcontrol\" to a modules array manually."
                    );
                }
            } else if added_to_modules_right {
                println!(
                    "Added custom/headsetcontrol to modules-right in {}",
                    path.display()
                );
            }
            println!("A backup was saved next to the config. Restart Waybar to apply the change.");
        }
    }
    Ok(())
}

/// One `--waybar-status` run: always prints a JSON object Waybar can consume.
fn print_waybar_status(mode: Mode, device: Option<DeviceId>) {
    let config = config::load(mode);
    let explicit = config::resolve_device(device, &config);

    let output = match HeadsetControl::resolve(mode, explicit) {
        Ok((headset, initial_status)) => {
            let status = match initial_status {
                Some(status) => Ok(status),
                None => headset.status(),
            };

            match status {
                Ok(status) => waybar::status_output(&status),
                Err(_) => waybar::error_output(mode),
            }
        }
        Err(_) => waybar::error_output(mode),
    };

    println!("{}", output.to_json());
}

fn toggle_sidetone(mode: Mode, device: Option<DeviceId>) -> Result<(), Box<dyn std::error::Error>> {
    let config = config::load(mode);
    let level_path = config::level_path(mode);
    let explicit = config::resolve_device(device, &config);

    // The configured default wins, but when it is unset (0) fall back to the
    // level this app set last, so toggling keeps working after persistence.
    let level = if config.default_sidetone > 0 {
        config.default_sidetone
    } else {
        app::saved_level(&level_path).unwrap_or(0)
    };

    if level == 0 {
        return Ok(());
    }

    let (headset, _) = HeadsetControl::resolve(mode, explicit)?;
    let on = app::toggle_sidetone(&headset, level, &config::state_path(mode))?;

    if !on {
        return Ok(());
    }

    if let Err(err) = app::save_level(&level_path, level) {
        eprintln!("headset-tui: could not save sidetone level: {err}");
    }

    Ok(())
}

fn change_sidetone(
    mode: Mode,
    device: Option<DeviceId>,
    change: SidetoneChange,
) -> Result<(), Box<dyn std::error::Error>> {
    let config = config::load(mode);
    let level_path = config::level_path(mode);
    let state_path = config::state_path(mode);
    let explicit = config::resolve_device(device, &config);
    let (headset, _) = HeadsetControl::resolve(mode, explicit)?;

    app::change_sidetone(&headset, change, &config, &level_path, &state_path)?;
    Ok(())
}

fn print_profile_warnings(warnings: &[String]) {
    for warning in warnings {
        eprintln!("headset-tui: warning: {warning}");
    }
}

/// Resolve the device key used to look up profiles for `--list-eq-profiles`.
///
/// An explicit `--device` or `config.toml` device is used directly without
/// contacting HeadsetControl. Otherwise the headset status is probed for its
/// reported USB ID; probing or status failures, and statuses without a USB
/// ID, fall back to `unknown`.
fn resolve_profile_device_key(
    mode: Mode,
    device: Option<DeviceId>,
    config: &config::Config,
) -> String {
    let resolved = config::resolve_device(device, config);
    if resolved.is_some() {
        return app::device_key(resolved);
    }

    let status = HeadsetControl::resolve(mode, None).and_then(|(headset, initial_status)| {
        match initial_status {
            Some(status) => Ok(status),
            None => headset.status(),
        }
    });

    match status {
        Ok(status) => app::device_key(status.device_id),
        Err(_) => "unknown".to_string(),
    }
}

/// One `--list-eq-profiles` run: list saved profiles for the selected device.
///
/// The profiles file is only read. See [`resolve_profile_device_key`] for how
/// the device key is determined.
fn list_eq_profiles(
    mode: Mode,
    device: Option<DeviceId>,
) -> Result<(), Box<dyn std::error::Error>> {
    let config = config::read(&config::config_path(mode)).unwrap_or_default();
    let key = resolve_profile_device_key(mode, device, &config);
    let loaded = eq_profiles::load(&config::profiles_path(mode));
    print_profile_warnings(&loaded.warnings);

    if let Some(profiles) = loaded.profiles.profiles_for(&key) {
        for (name, profile) in profiles {
            println!(
                "{name}\t{}\t{} bands",
                profile.kind_label(),
                profile.band_count()
            );
        }
    }

    Ok(())
}

/// One `--eq-profile <name>` run: validate, write and cache one saved profile.
///
/// The profile is looked up and cached under the USB ID reported by the
/// headset's status (`unknown` when none is reported), like the TUI, while
/// the explicit device selection only chooses which headset is contacted.
fn apply_eq_profile(
    mode: Mode,
    device: Option<DeviceId>,
    name: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let config = config::read(&config::config_path(mode)).unwrap_or_default();
    let explicit = config::resolve_device(device, &config);
    let (headset, initial_status) = HeadsetControl::resolve(mode, explicit)?;
    let status = match initial_status {
        Some(status) => status,
        None => headset.status()?,
    };

    let active_device = status.device_id;
    let device_key = app::device_key(active_device);
    let loaded = eq_profiles::load(&config::profiles_path(mode));
    print_profile_warnings(&loaded.warnings);

    let Some(profile) = loaded.profiles.get(&device_key, name) else {
        let mut message = format!("unknown equalizer profile \"{name}\" for device {device_key}");
        if !loaded.warnings.is_empty() {
            message.push_str(" (profiles file has errors; see warnings above)");
        }
        return Err(Box::new(UsageError(message)));
    };

    let state_path = config::device_state_path(mode);
    let mut states = app::load_device_states(&state_path, active_device);
    let applied = app::apply_equalizer_profile(
        &headset,
        name,
        profile,
        &status,
        &mut states,
        active_device,
        &state_path,
    )?;

    println!(
        "Applied equalizer profile \"{name}\" ({}, {} bands)",
        applied.kind, applied.bands
    );
    Ok(())
}
