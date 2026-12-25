macro_rules! modules { ($($module:ident),* $(,)?) => { $(mod $module;)* }; }
modules! { app, cli, color_picker, config, config_editor, device_editor, device_picker, eq_profiles, equalizer, headset, input, keybinding, tui, ui, waybar, waybar_config }
use app::SidetoneChange;
use cli::{Cli, Command, Mode};
use config::interactive_config;
use headset::{DeviceId, Headset, HeadsetControl, HeadsetStatus};
use std::{fmt, io, process::ExitCode};
use waybar_config::Outcome;
type CliResult<T> = Result<T, Box<dyn std::error::Error>>;
#[derive(Debug)]
struct UsageError(String);
impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for UsageError {}
fn main() -> ExitCode {
    let cli = match Cli::parse(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(err) => {
            eprintln!("headset-tui: {err}");
            eprintln!("Run 'headset-tui --help' for usage.");
            return ExitCode::from(2);
        }
    };
    let Err(err) = run(cli) else {
        return ExitCode::SUCCESS;
    };
    eprintln!("headset-tui: {err}");
    ExitCode::from(1 + u8::from(err.is::<UsageError>()))
}
fn run(cli: Cli) -> CliResult<()> {
    let (mode, device) = (cli.mode, cli.device);
    match cli.command {
        Command::Help => println!("{}", cli::help_text()),
        Command::Config => interactive_config(mode, &mut io::stdin().lock(), &mut io::stdout())?,
        Command::InstallWaybarConfig => install_waybar_config()?,
        Command::WaybarStatus => print_waybar_status(mode, device),
        Command::ToggleSidetone => toggle_sidetone(mode, device)?,
        Command::Increase(steps) => change_sidetone(mode, device, SidetoneChange::Increase(steps))?,
        Command::Decrease(steps) => change_sidetone(mode, device, SidetoneChange::Decrease(steps))?,
        Command::SetSidetone(level) => change_sidetone(mode, device, SidetoneChange::Set(level))?,
        Command::EqProfile(name) => apply_eq_profile(mode, device, &name)?,
        Command::ListEqProfiles => list_eq_profiles(mode, device)?,
        Command::Tui => tui::run(mode, device)?,
    }
    Ok(())
}
fn install_waybar_config() -> CliResult<()> {
    let Some((outcome, path)) = waybar_config::install_default()? else {
        println!(
            "No Waybar config found under ~/.config/waybar (checked config.jsonc, config.json, config)."
        );
        println!("Nothing was changed; add the custom/headsetcontrol module manually.");
        return Ok(());
    };
    let path = path.display();
    match outcome {
        Outcome::AlreadyConfigured => println!("headset-tui is already configured in {path}"),
        #[rustfmt::skip]
        Outcome::Updated { added_definition, added_to_modules_right, has_modules_right } => {
            if added_to_modules_right {
                println!("Added custom/headsetcontrol to modules-right in {path}");
            } else if added_definition {
                println!("Added the custom/headsetcontrol definition to {path}");
                if !has_modules_right {
                    println!(
                        "No modules-right array was found; add \"custom/headsetcontrol\" to a modules array manually."
                    );
                }
            }
            println!("A backup was saved next to the config. Restart Waybar to apply the change.");
        }
    }
    Ok(())
}
fn probe(mode: Mode, device: Option<DeviceId>) -> CliResult<(HeadsetControl, HeadsetStatus)> {
    let (headset, initial) = HeadsetControl::resolve(mode, device)?;
    let status = initial.map_or_else(|| headset.status(), Ok)?;
    Ok((headset, status))
}
fn print_waybar_status(mode: Mode, device: Option<DeviceId>) {
    let config = config::load(mode);
    let output = probe(mode, config::resolve_device(device, &config))
        .map(|(_, status)| waybar::status_output(&status))
        .unwrap_or_else(|_| waybar::error_output(mode));
    println!("{}", output.to_json());
}
fn toggle_sidetone(mode: Mode, device: Option<DeviceId>) -> CliResult<()> {
    let config = config::load(mode);
    let level_path = config::level_path(mode);
    let explicit = config::resolve_device(device, &config);
    let level = match config.default_sidetone {
        0 => app::saved_level(&level_path).unwrap_or(0),
        level => level,
    };
    if level == 0 {
        return Ok(());
    }
    let (headset, _) = HeadsetControl::resolve(mode, explicit)?;
    if app::toggle_sidetone(&headset, level, &config::state_path(mode))?
        && let Err(err) = app::save_level(&level_path, level)
    {
        eprintln!("headset-tui: could not save sidetone level: {err}");
    }
    Ok(())
}
fn change_sidetone(mode: Mode, device: Option<DeviceId>, change: SidetoneChange) -> CliResult<()> {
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
