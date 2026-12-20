mod app;
mod cli;
mod config;
mod config_editor;
mod device_editor;
mod device_picker;
mod equalizer;
mod headset;
mod input;
mod keybinding;
mod ui;
mod waybar;
mod waybar_config;

use crossterm::{
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use app::{Outcome, SidetoneChange, UiState};
use cli::{Cli, Command, Mode};
use config::KeyConfig;
use config_editor::{ConfigEditor, EditorOutcome};
use device_editor::{DeviceEditor, DeviceOutcome};
use device_picker::{DevicePicker, PickerOutcome};
use equalizer::EqualizerMode;
use headset::{DeviceId, Headset, HeadsetControl};
use input::Action;

/// How often the battery is re-read while the TUI is idle.
const STATUS_REFRESH: Duration = Duration::from_secs(2);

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
        Command::Tui => run_tui(mode, device),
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

fn run_tui(mode: Mode, device: Option<DeviceId>) -> Result<(), Box<dyn std::error::Error>> {
    let config = config::load(mode);
    let level_path = config::level_path(mode);
    let state_path = config::state_path(mode);
    let lights_state_path = config::lights_state_path(mode);
    let device_state_path = config::device_state_path(mode);
    let explicit = config::resolve_device(device, &config);
    let (mut headset, initial_status) = HeadsetControl::resolve(mode, explicit)?;

    let status = match initial_status {
        Some(status) => Ok(status),
        None => headset.status(),
    };
    let reported = status
        .as_ref()
        .ok()
        .and_then(|status| status.sidetone_level);
    let saved = app::saved_level(&level_path);
    let initial = app::initial_level(reported, saved, config.default_sidetone);

    let mut state = UiState::new(initial, mode);
    app::apply_saved_config(&mut state, &config);
    app::apply_status(&mut state, status);
    let (mut device_states, migrated) =
        app::load_device_states_migrating(&device_state_path, state.device_id);
    state.lights_on =
        app::apply_legacy_lights(&mut device_states, state.device_id, &lights_state_path);
    state.device_state = device_states
        .get(state.device_id)
        .cloned()
        .unwrap_or_default();

    let paths = CachePaths {
        level: &level_path,
        state: &state_path,
        lights: &lights_state_path,
        device_state: &device_state_path,
    };

    apply_startup_sidetone(&headset, &mut state, &config, &paths, reported, saved);

    if migrated && let Err(err) = app::save_device_states(&device_state_path, &device_states) {
        state.last_error = Some(format!("could not save device state: {err}"));
    }

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut keys = config.keys.clone();
    let result = run_app(
        &mut terminal,
        &mut keys,
        &mut state,
        &mut headset,
        &paths,
        &mut device_states,
    );

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

/// Cache file paths used by the interactive event loop.
struct CachePaths<'a> {
    level: &'a Path,
    state: &'a Path,
    /// Legacy lights file, read only as a fallback for older caches.
    lights: &'a Path,
    device_state: &'a Path,
}

/// Adopt or re-apply the sidetone level when the TUI starts or switches devices.
///
/// A level reported by the device wins and is remembered; otherwise devices
/// with sidetone support get the remembered/default level applied so it
/// survives a headset power cycle or a new session.
fn apply_startup_sidetone(
    headset: &dyn Headset,
    state: &mut UiState,
    config: &config::Config,
    paths: &CachePaths<'_>,
    reported: Option<u8>,
    saved: Option<u8>,
) {
    let initial = app::initial_level(reported, saved, config.default_sidetone);

    match reported {
        // The device can report its level, so trust it and keep the local
        // memory in sync with what is actually configured.
        Some(level) => {
            if let Err(err) = app::save_sidetone_state(paths.level, paths.state, level) {
                state.last_error = Some(format!("could not save sidetone state: {err}"));
            }
        }
        // The device cannot report its level. Re-apply the remembered level so
        // the sidetone survives a headset power cycle or a new TUI session.
        None if state.has_sidetone && (saved.is_some() || config.default_sidetone > 0) => {
            match headset.set_sidetone(initial) {
                Ok(()) => {
                    if let Err(err) = app::save_sidetone_state(paths.level, paths.state, initial) {
                        state.last_error = Some(format!("could not save sidetone state: {err}"));
                    }
                }
                Err(err) => state.last_error = Some(err.to_string()),
            }
        }
        None => {}
    }
}

fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    keys: &mut KeyConfig,
    state: &mut UiState,
    headset: &mut HeadsetControl,
    paths: &CachePaths<'_>,
    device_states: &mut app::DeviceStates,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut last_refresh = Instant::now();
    let mut editor: Option<ConfigEditor> = None;
    let mut device_editor: Option<DeviceEditor> = None;
    let mut picker: Option<DevicePicker> = None;
    let mut help_open = false;
    let mut writer = app::SidetoneWriter::new(state.sidetone);
    let mut pending_since: Option<Instant> = None;
    let mut last_change: Option<Instant> = None;

    loop {
        terminal.draw(|frame| {
            if help_open {
                ui::draw_with_help(frame, state, keys, editor.as_ref(), true);
            } else if device_editor.is_some() {
                ui::draw_with_device(frame, state, keys, editor.as_ref(), device_editor.as_ref());
            } else if picker.is_some() {
                ui::draw_with_picker(frame, state, keys, picker.as_ref());
            } else {
                ui::draw_with_modal(frame, state, keys, editor.as_ref());
            }
        })?;

        let poll_timeout = if writer.has_pending() {
            Duration::from_millis(25)
        } else {
            Duration::from_millis(100)
        };
        let key = input::poll_key(poll_timeout);

        // While the modal is open it owns the keyboard.
        if editor.is_some() {
            let outcome = match (editor.as_mut(), key) {
                (Some(active), Some(key)) => active.handle_key(key),
                _ => EditorOutcome::Continue,
            };

            match outcome {
                EditorOutcome::Continue => {}
                EditorOutcome::Cancel => {
                    editor = None;
                    last_refresh = Instant::now();
                }
                EditorOutcome::Save(config) => {
                    let path = config::config_path(state.mode);

                    match config::save_to_path(&path, &config) {
                        Ok(()) => {
                            let default_changed = editor
                                .as_ref()
                                .map(|active| {
                                    active.original.default_sidetone != config.default_sidetone
                                })
                                .unwrap_or(false);

                            *keys = config.keys.clone();
                            app::apply_saved_config(state, &config);
                            editor = None;

                            // A changed default is an explicit choice, so make
                            // it visible immediately instead of only on the
                            // next start. This includes 0 (sidetone off).
                            if default_changed && state.has_sidetone {
                                app::set_sidetone_level(
                                    state,
                                    &mut writer,
                                    config.default_sidetone,
                                );
                                writer.flush(state, &*headset);
                                pending_since = None;
                                last_change = None;

                                if let Err(err) = app::save_sidetone_state(
                                    paths.level,
                                    paths.state,
                                    state.sidetone,
                                ) {
                                    state.last_error =
                                        Some(format!("could not save sidetone state: {err}"));
                                }
                            }

                            last_refresh = Instant::now();
                        }
                        Err(err) => {
                            if let Some(active) = editor.as_mut() {
                                active.message = Some(format!("Could not save: {err}"));
                            }
                        }
                    }
                }
            }

            continue;
        }

        // The device controls modal owns the keyboard like the config modal.
        // Status refreshes are paused until it closes.
        if device_editor.is_some() {
            let outcome = match (device_editor.as_mut(), key) {
                (Some(active), Some(key)) => active.handle_key(key),
                _ => DeviceOutcome::Continue,
            };

            match outcome {
                DeviceOutcome::Continue => {}
                DeviceOutcome::Close => {
                    device_editor = None;
                    last_refresh = Instant::now();
                }
                DeviceOutcome::SetLights(on) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_lights(
                            &*headset,
                            on,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.lights_on = on;
                                active.message = None;
                                state.lights_on = on;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetVolume(level) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_volume(
                            &*headset,
                            level,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.volume = level.min(headset::SIDETONE_MAX);
                                active.message = None;
                                state.reported_volume = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetVolumeLimiter(on) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_volume_limiter(
                            &*headset,
                            on,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.volume_limiter = on;
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetAnc(mode) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_anc(
                            &*headset,
                            mode,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.anc_mode = mode;
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetEqualizerPreset(index) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_equalizer_preset(
                            &*headset,
                            index,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.equalizer_preset = index;
                                active.equalizer_mode = Some(EqualizerMode::Preset);
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetEqualizerCurve(bands) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_equalizer_curve(
                            &*headset,
                            &bands,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.equalizer_curve = Some(bands);
                                active.equalizer_mode = Some(EqualizerMode::Custom);
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                                active.finish_write();
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetParametricEqualizer(bands) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_parametric_equalizer(
                            &*headset,
                            &bands,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.parametric_equalizer = Some(bands);
                                active.equalizer_mode = Some(EqualizerMode::Parametric);
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                                active.finish_write();
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetMicVolume(level) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_mic_volume(
                            &*headset,
                            level,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.mic_volume = level.min(app::MIC_VOLUME_MAX);
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetNoiseFilter(filter) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_noise_filter(
                            &*headset,
                            filter,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.noise_filter = filter;
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetRotateToMute(on) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_rotate_to_mute(
                            &*headset,
                            on,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.rotate_to_mute = on;
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetMicMuteLedBrightness(brightness) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_mic_mute_led_brightness(
                            &*headset,
                            brightness,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.mic_mute_led_brightness =
                                    brightness.min(app::MIC_MUTE_LED_MAX);
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetLightColor(color) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_light_color(
                            &*headset,
                            color,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.light_color = Some(color);
                                active.lights_on = true;
                                active.message = None;
                                state.lights_on = true;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetNotificationSound(on) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_notification_sound(
                            &*headset,
                            on,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.notification_sound = on;
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetVoicePrompts(on) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_voice_prompts(
                            &*headset,
                            on,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.voice_prompts = on;
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetInactiveTime(minutes) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_inactive_time(
                            &*headset,
                            minutes,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.inactive_time = minutes.min(app::INACTIVE_TIME_MAX);
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetBtWhenPoweredOn(on) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_bt_when_powered_on(
                            &*headset,
                            on,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.bt_when_powered_on = on;
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetBtCallVolume(level) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_bt_call_volume(
                            &*headset,
                            level,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.bt_call_volume = level.min(app::BT_CALL_VOLUME_MAX);
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetAncStartupMode(mode) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_anc_startup_mode(
                            &*headset,
                            mode,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.anc_startup_mode = mode;
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
                DeviceOutcome::SetAncButtonModes(modes) => {
                    if let Some(active) = device_editor.as_mut() {
                        match app::write_anc_button_modes(
                            &*headset,
                            modes,
                            device_states,
                            state.device_id,
                            paths.device_state,
                        ) {
                            Ok(()) => {
                                active.anc_button_modes = modes;
                                active.message = None;
                                state.device_state = device_states
                                    .get(state.device_id)
                                    .cloned()
                                    .unwrap_or_default();
                                state.last_error = None;
                            }
                            Err(message) => {
                                active.message = Some(message.clone());
                                state.last_error = Some(message);
                            }
                        }
                    }
                }
            }

            continue;
        }

        // The headset picker owns the keyboard and pauses status refreshes.
        if picker.is_some() {
            let outcome = match (picker.as_mut(), key) {
                (Some(active), Some(key)) => active.handle_key(key),
                _ => PickerOutcome::Continue,
            };

            match outcome {
                PickerOutcome::Continue => {}
                PickerOutcome::Cancel => {
                    picker = None;
                    last_refresh = Instant::now();
                }
                PickerOutcome::Select(id) => {
                    let config_path = config::config_path(state.mode);
                    let (new_config, config_error) =
                        match config::persist_device_selection(&config_path, id) {
                            Ok(config) => (config, None),
                            Err(err) => (config::Config::default(), Some(err)),
                        };

                    *headset = HeadsetControl::with_device(state.mode, Some(id));

                    let saved = app::saved_level(paths.level);
                    let status = headset.status();
                    let reported = status
                        .as_ref()
                        .ok()
                        .and_then(|status| status.sidetone_level);
                    let initial = app::initial_level(reported, saved, new_config.default_sidetone);
                    state.sidetone = initial;
                    match &status {
                        Ok(_) => state.last_error = None,
                        Err(err) => state.last_error = Some(err.to_string()),
                    }
                    app::apply_status(state, status);
                    apply_startup_sidetone(&*headset, state, &new_config, paths, reported, saved);

                    let (mut loaded_states, migrated) =
                        app::load_device_states_migrating(paths.device_state, state.device_id);
                    state.lights_on =
                        app::apply_legacy_lights(&mut loaded_states, state.device_id, paths.lights);
                    state.device_state = loaded_states
                        .get(state.device_id)
                        .cloned()
                        .unwrap_or_default();
                    let cache_error = if migrated {
                        match app::save_device_states(paths.device_state, &loaded_states) {
                            Ok(()) => None,
                            Err(err) => Some(format!("could not save device state: {err}")),
                        }
                    } else {
                        None
                    };
                    *device_states = loaded_states;
                    writer.sync_baseline(state.sidetone);
                    pending_since = None;
                    last_change = None;
                    last_refresh = Instant::now();

                    let mut errors = Vec::new();
                    if let Some(err) = config_error {
                        errors.push(err);
                    }
                    if let Some(err) = cache_error {
                        state.last_error = Some(err.clone());
                        errors.push(err);
                    }
                    if errors.is_empty() {
                        picker = None;
                    } else if let Some(active) = picker.as_mut() {
                        active.active = Some(id);
                        active.message = Some(errors.join("; "));
                    }
                }
            }

            continue;
        }

        // The help overlay owns the keyboard while open: only the closing
        // keys have an effect, everything else is ignored.
        if help_open {
            if let Some(key) = key
                && input::help_overlay_closes(key, keys)
            {
                help_open = false;
                last_refresh = Instant::now();
            }
            continue;
        }

        let action = key
            .map(|key| input::key_to_action(key, keys))
            .unwrap_or(Action::None);

        // Idle ticks refresh the battery display. Polling that often would run
        // headsetcontrol several times per second, so throttle it.
        if action == Action::None && last_refresh.elapsed() >= STATUS_REFRESH {
            // A pending write must reach the device before a read could
            // overwrite the level shown locally.
            writer.flush(state, &*headset);
            pending_since = None;
            last_change = None;

            let before = state.sidetone;
            app::apply_status(state, headset.status());
            writer.sync_baseline(state.sidetone);

            // A device that can report its level may have been changed
            // elsewhere; remember the new value.
            if state.sidetone != before {
                remember_sidetone(state, paths);
            }

            last_refresh = Instant::now();
        }

        let before = state.sidetone;

        match app::apply_action(action, state, &mut writer) {
            Outcome::Quit => {
                writer.flush(state, &*headset);

                if state.sidetone != before {
                    remember_sidetone(state, paths);
                }
                break;
            }
            Outcome::Continue => {}
            Outcome::OpenConfig => {
                // Make queued changes visible before the modal opens; nothing
                // can flush while the modal owns the keyboard.
                writer.flush(state, &*headset);
                pending_since = None;
                last_change = None;
                editor = Some(ConfigEditor::new(config::load(state.mode)));
            }
            Outcome::OpenDevice => {
                writer.flush(state, &*headset);
                pending_since = None;
                last_change = None;
                device_editor = Some(DeviceEditor::from_state(state));
            }
            Outcome::OpenPicker => {
                writer.flush(state, &*headset);
                pending_since = None;
                last_change = None;
                let mut new_picker = DevicePicker::new(Vec::new(), state.device_id);
                match headset.devices() {
                    Ok(entries) => new_picker.entries = entries,
                    Err(err) => new_picker.message = Some(err.to_string()),
                }
                picker = Some(new_picker);
            }
            Outcome::OpenHelp => {
                writer.flush(state, &*headset);
                pending_since = None;
                last_change = None;
                help_open = true;
            }
        }

        if state.sidetone != before {
            remember_sidetone(state, paths);

            let now = Instant::now();
            last_change = Some(now);
            if pending_since.is_none() {
                pending_since = Some(now);
            }
        }

        if writer.has_pending() {
            let now = Instant::now();
            let first = pending_since.unwrap_or(now);
            let last = last_change.unwrap_or(now);
            if app::write_due(first, last, now) {
                writer.flush(state, &*headset);
                pending_since = None;
                last_change = None;
            }
        }
    }

    Ok(())
}

/// Persist the level shown in the TUI and record any write error on the state.
fn remember_sidetone(state: &mut UiState, paths: &CachePaths<'_>) {
    if let Err(err) = app::save_sidetone_state(paths.level, paths.state, state.sidetone) {
        state.last_error = Some(format!("could not save sidetone state: {err}"));
    }
}
