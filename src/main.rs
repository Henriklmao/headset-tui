mod app;
mod cli;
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

use std::io;
use std::process::ExitCode;

use app::SidetoneChange;
use cli::{Cli, Command, Mode};
use headset::{DeviceId, Headset, HeadsetControl};

fn main() -> ExitCode {
    match Cli::parse(std::env::args().skip(1)) {
        Ok(cli) => match run(cli) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("headset-tui: {err}");
                ExitCode::FAILURE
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
