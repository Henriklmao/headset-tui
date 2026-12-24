//! Interactive TUI startup and event loop.

use crate::app::{self, Outcome, UiState};
use crate::cli::Mode;
use crate::config::{self, KeyConfig};
use crate::config_editor::{ConfigEditor, EditorOutcome};
use crate::device_editor::{DeviceEditor, DeviceOutcome};
use crate::device_picker::{DevicePicker, PickerOutcome};
use crate::equalizer::EqualizerMode;
use crate::headset::{self, DeviceId, Headset, HeadsetControl};
use crate::input::{self, Action, InputEvent};
use crate::ui::{self, Theme};
use crossterm::event::{DisableMouseCapture, EnableMouseCapture, KeyEvent, MouseEvent};
use crossterm::{
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::backend::CrosstermBackend;
use ratatui::{Frame, Terminal};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

/// How often the battery is re-read while the TUI is idle.
const STATUS_REFRESH: Duration = Duration::from_secs(2);

pub fn run(mode: Mode, device: Option<DeviceId>) -> Result<(), Box<dyn std::error::Error>> {
    let config_path = config::config_path(mode);
    let config = config::load_or_create(&config_path);
    let level_path = config::level_path(mode);
    let state_path = config::state_path(mode);
    let lights_state_path = config::lights_state_path(mode);
    let device_state_path = config::device_state_path(mode);
    let profiles_path = config::profiles_path(mode);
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
        config: &config_path,
        level: &level_path,
        state: &state_path,
        lights: &lights_state_path,
        device_state: &device_state_path,
        profiles: &profiles_path,
    };

    apply_startup_sidetone(&headset, &mut state, &config, &paths, reported, saved);

    if migrated && let Err(err) = app::save_device_states(&device_state_path, &device_states) {
        state.last_error = Some(format!("could not save device state: {err}"));
    }

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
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

    // Restore terminal. Disable mouse capture first, then attempt every
    // remaining cleanup step even if an earlier one fails so raw mode, the
    // alternate screen and the cursor are restored best-effort.
    let mut cleanup_error: Option<io::Error> = None;
    if let Err(err) = execute!(terminal.backend_mut(), DisableMouseCapture) {
        cleanup_error = Some(err);
    }
    if let Err(err) = disable_raw_mode() {
        cleanup_error.get_or_insert(err);
    }
    if let Err(err) = execute!(terminal.backend_mut(), LeaveAlternateScreen) {
        cleanup_error.get_or_insert(err);
    }
    if let Err(err) = terminal.show_cursor() {
        cleanup_error.get_or_insert(err);
    }

    match (result, cleanup_error) {
        (Err(err), _) => Err(err),
        (Ok(()), Some(err)) => Err(err.into()),
        (Ok(()), None) => Ok(()),
    }
}

/// Cache file paths used by the interactive event loop.
struct CachePaths<'a> {
    config: &'a Path,
    level: &'a Path,
    state: &'a Path,
    /// Legacy lights file, read only as a fallback for older caches.
    lights: &'a Path,
    device_state: &'a Path,
    profiles: &'a Path,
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

/// Apply a device write result to the modal and UI state.
///
/// On failure the editor and state messages show the error while the editor
/// value and cache stay untouched. On success `on_success` applies the
/// outcome-specific updates before the shared cache refresh and message reset.
fn apply_device_write<F>(
    editor: &mut DeviceEditor,
    state: &mut UiState,
    device_states: &app::DeviceStates,
    result: Result<(), String>,
    on_success: F,
) where
    F: FnOnce(&mut DeviceEditor, &mut UiState),
{
    match result {
        Ok(()) => {
            on_success(editor, state);
            state.device_state = device_states
                .get(state.device_id)
                .cloned()
                .unwrap_or_default();
            editor.message = None;
            state.last_error = None;
        }
        Err(message) => {
            editor.message = Some(message.clone());
            state.last_error = Some(message);
        }
    }
}

/// Handle a device modal outcome, writing to the headset when requested.
///
/// Returns `true` when the modal should close.
fn handle_device_outcome(
    outcome: DeviceOutcome,
    editor: &mut DeviceEditor,
    state: &mut UiState,
    headset: &dyn Headset,
    paths: &CachePaths<'_>,
    device_states: &mut app::DeviceStates,
) -> bool {
    match outcome {
        DeviceOutcome::Continue => false,
        DeviceOutcome::Close => true,
        DeviceOutcome::SetLights(on) => {
            let result = app::write_lights(
                headset,
                on,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, state| {
                editor.lights_on = on;
                state.lights_on = on;
            });
            false
        }
        DeviceOutcome::SetVolume(level) => {
            let result = app::write_volume(
                headset,
                level,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, state| {
                editor.volume = level.min(headset::SIDETONE_MAX);
                state.reported_volume = None;
            });
            false
        }
        DeviceOutcome::SetVolumeLimiter(on) => {
            let result = app::write_volume_limiter(
                headset,
                on,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.volume_limiter = on;
            });
            false
        }
        DeviceOutcome::SetAnc(mode) => {
            let result = app::write_anc(
                headset,
                mode,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.anc_mode = mode;
            });
            false
        }
        DeviceOutcome::SetEqualizerPreset(index) => {
            let result = app::write_equalizer_preset(
                headset,
                index,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.equalizer_preset = index;
                editor.equalizer_mode = Some(EqualizerMode::Preset);
            });
            false
        }
        DeviceOutcome::SetEqualizerCurve(bands) => {
            let result = app::write_equalizer_curve(
                headset,
                &bands,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.equalizer_curve = Some(bands);
                editor.equalizer_mode = Some(EqualizerMode::Custom);
                editor.finish_write();
            });
            false
        }
        DeviceOutcome::SetParametricEqualizer(bands) => {
            let result = app::write_parametric_equalizer(
                headset,
                &bands,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.parametric_equalizer = Some(bands);
                editor.equalizer_mode = Some(EqualizerMode::Parametric);
                editor.finish_write();
            });
            false
        }
        DeviceOutcome::SetMicVolume(level) => {
            let result = app::write_mic_volume(
                headset,
                level,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.mic_volume = level.min(app::MIC_VOLUME_MAX);
            });
            false
        }
        DeviceOutcome::SetNoiseFilter(filter) => {
            let result = app::write_noise_filter(
                headset,
                filter,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.noise_filter = filter;
            });
            false
        }
        DeviceOutcome::SetRotateToMute(on) => {
            let result = app::write_rotate_to_mute(
                headset,
                on,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.rotate_to_mute = on;
            });
            false
        }
        DeviceOutcome::SetMicMuteLedBrightness(brightness) => {
            let result = app::write_mic_mute_led_brightness(
                headset,
                brightness,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.mic_mute_led_brightness = brightness.min(app::MIC_MUTE_LED_MAX);
            });
            false
        }
        DeviceOutcome::SetLightColor(color) => {
            let result = app::write_light_color(
                headset,
                color,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, state| {
                editor.light_color = Some(color);
                editor.lights_on = true;
                state.lights_on = true;
            });
            false
        }
        DeviceOutcome::SetNotificationSound(on) => {
            let result = app::write_notification_sound(
                headset,
                on,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.notification_sound = on;
            });
            false
        }
        DeviceOutcome::SetVoicePrompts(on) => {
            let result = app::write_voice_prompts(
                headset,
                on,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.voice_prompts = on;
            });
            false
        }
        DeviceOutcome::SetInactiveTime(minutes) => {
            let result = app::write_inactive_time(
                headset,
                minutes,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.inactive_time = minutes.min(app::INACTIVE_TIME_MAX);
            });
            false
        }
        DeviceOutcome::SetBtWhenPoweredOn(on) => {
            let result = app::write_bt_when_powered_on(
                headset,
                on,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.bt_when_powered_on = on;
            });
            false
        }
        DeviceOutcome::SetBtCallVolume(level) => {
            let result = app::write_bt_call_volume(
                headset,
                level,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.bt_call_volume = level.min(app::BT_CALL_VOLUME_MAX);
            });
            false
        }
        DeviceOutcome::SetAncStartupMode(mode) => {
            let result = app::write_anc_startup_mode(
                headset,
                mode,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.anc_startup_mode = mode;
            });
            false
        }
        DeviceOutcome::SetAncButtonModes(modes) => {
            let result = app::write_anc_button_modes(
                headset,
                modes,
                device_states,
                state.device_id,
                paths.device_state,
            );
            apply_device_write(editor, state, device_states, result, |editor, _| {
                editor.anc_button_modes = modes;
            });
            false
        }
    }
}

/// Scroll position of the open help overlay.
#[derive(Default)]
struct HelpState {
    scroll: usize,
}

/// Active modal or overlay above the main screen.
enum Overlay {
    None,
    Help(HelpState),
    Config(Box<ConfigEditor>),
    Device(Box<DeviceEditor>),
    Picker(DevicePicker),
}

fn draw_overlay(
    frame: &mut Frame,
    state: &UiState,
    keys: &KeyConfig,
    overlay: &Overlay,
    theme: &Theme,
) {
    match overlay {
        Overlay::None => ui::draw_with_modal(frame, state, keys, None, theme),
        Overlay::Help(help) => {
            ui::draw_with_help_scroll(frame, state, keys, None, help.scroll, theme);
        }
        Overlay::Config(editor) => {
            ui::draw_with_modal(frame, state, keys, Some(editor.as_ref()), theme)
        }
        Overlay::Device(editor) => {
            ui::draw_with_device(frame, state, keys, None, Some(editor.as_ref()), theme)
        }
        Overlay::Picker(picker) => ui::draw_with_picker(frame, state, keys, Some(picker), theme),
    }
}

/// Headset backend that can be replaced when the picker selects another device.
trait Backend: Headset {
    fn reconnect(&mut self, mode: Mode, device: Option<DeviceId>);
}

impl Backend for HeadsetControl {
    fn reconnect(&mut self, mode: Mode, device: Option<DeviceId>) {
        *self = Self::with_device(mode, device);
    }
}

/// Mutable state of the interactive event loop.
struct EventLoop {
    overlay: Overlay,
    theme: Theme,
    writer: app::SidetoneWriter,
    pending_since: Option<Instant>,
    last_change: Option<Instant>,
    last_refresh: Instant,
    terminal_size: (u16, u16),
}

impl EventLoop {
    fn new(state: &UiState) -> Self {
        Self {
            overlay: Overlay::None,
            theme: Theme::from_env(),
            writer: app::SidetoneWriter::new(state.sidetone),
            pending_since: None,
            last_change: None,
            last_refresh: Instant::now(),
            terminal_size: (120, 24),
        }
    }

    /// Flush queued sidetone changes and clear the debounce bookkeeping.
    ///
    /// Called before overlays take over the keyboard, after applying a saved
    /// default sidetone, on idle status refreshes, when a debounced write is
    /// due, and before quitting.
    fn flush_pending(&mut self, state: &mut UiState, headset: &dyn Headset) {
        self.writer.flush(state, headset);
        self.pending_since = None;
        self.last_change = None;
    }

    fn draw(&mut self, frame: &mut Frame, state: &UiState, keys: &KeyConfig) {
        let area = frame.area();
        self.terminal_size = (area.width, area.height);
        if let Overlay::Help(help) = &mut self.overlay {
            let total = ui::help_overlay_line_count(keys, &state.presets, area.width);
            let visible =
                ui::help_overlay_visible_lines(state, keys, area.width, area.height).max(1);
            let max_scroll = total.saturating_sub(visible);
            help.scroll = help.scroll.min(max_scroll);
        }
        draw_overlay(frame, state, keys, &self.overlay, &self.theme);
    }

    /// Process one polled key (or idle tick) and return whether to quit.
    fn handle_key<H: Backend>(
        &mut self,
        key: Option<KeyEvent>,
        keys: &mut KeyConfig,
        state: &mut UiState,
        headset: &mut H,
        paths: &CachePaths<'_>,
        device_states: &mut app::DeviceStates,
    ) -> bool {
        let (terminal_width, terminal_height) = self.terminal_size;
        match &mut self.overlay {
            Overlay::Config(active) => {
                let outcome = match key {
                    Some(key) => active.handle_key(key),
                    None => EditorOutcome::Continue,
                };

                match outcome {
                    EditorOutcome::Continue => {}
                    EditorOutcome::Cancel => {
                        self.overlay = Overlay::None;
                        self.last_refresh = Instant::now();
                    }
                    EditorOutcome::Save(config) => {
                        let default_changed =
                            active.original.default_sidetone != config.default_sidetone;

                        match config::save_to_path(paths.config, &config) {
                            Ok(()) => {
                                *keys = config.keys.clone();
                                app::apply_saved_config(state, &config);
                                self.overlay = Overlay::None;

                                // A changed default is an explicit choice, so make
                                // it visible immediately instead of only on the
                                // next start. This includes 0 (sidetone off).
                                if default_changed && state.has_sidetone {
                                    app::set_sidetone_level(
                                        state,
                                        &mut self.writer,
                                        config.default_sidetone,
                                    );
                                    self.flush_pending(state, &*headset);

                                    if let Err(err) = app::save_sidetone_state(
                                        paths.level,
                                        paths.state,
                                        state.sidetone,
                                    ) {
                                        state.last_error =
                                            Some(format!("could not save sidetone state: {err}"));
                                    }
                                }

                                self.last_refresh = Instant::now();
                            }
                            Err(err) => {
                                active.message = Some(format!("Could not save: {err}"));
                            }
                        }
                    }
                }

                return false;
            }
            Overlay::Device(active) => {
                let outcome = match key {
                    Some(key) => active.handle_key(key),
                    None => DeviceOutcome::Continue,
                };
                let close =
                    handle_device_outcome(outcome, active, state, &*headset, paths, device_states);

                if close {
                    self.overlay = Overlay::None;
                    self.last_refresh = Instant::now();
                }

                return false;
            }
            Overlay::Picker(active) => {
                let outcome = match key {
                    Some(key) => active.handle_key(key),
                    None => PickerOutcome::Continue,
                };

                match outcome {
                    PickerOutcome::Continue => {}
                    PickerOutcome::Cancel => {
                        self.overlay = Overlay::None;
                        self.last_refresh = Instant::now();
                    }
                    PickerOutcome::Select(id) => {
                        let (new_config, config_error) =
                            config::persist_device_selection(paths.config, id);

                        headset.reconnect(state.mode, Some(id));

                        let saved = app::saved_level(paths.level);
                        let status = headset.status();
                        let reported = status
                            .as_ref()
                            .ok()
                            .and_then(|status| status.sidetone_level);
                        let initial =
                            app::initial_level(reported, saved, new_config.default_sidetone);
                        state.sidetone = initial;
                        match &status {
                            Ok(_) => state.last_error = None,
                            Err(err) => state.last_error = Some(err.to_string()),
                        }
                        app::apply_status(state, status);
                        apply_startup_sidetone(
                            &*headset,
                            state,
                            &new_config,
                            paths,
                            reported,
                            saved,
                        );

                        let (mut loaded_states, migrated) =
                            app::load_device_states_migrating(paths.device_state, state.device_id);
                        state.lights_on = app::apply_legacy_lights(
                            &mut loaded_states,
                            state.device_id,
                            paths.lights,
                        );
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
                        self.writer.sync_baseline(state.sidetone);
                        self.pending_since = None;
                        self.last_change = None;
                        self.last_refresh = Instant::now();

                        let mut errors = Vec::new();
                        if let Some(err) = config_error {
                            errors.push(err);
                        }
                        if let Some(err) = cache_error {
                            state.last_error = Some(err.clone());
                            errors.push(err);
                        }
                        if errors.is_empty() {
                            self.overlay = Overlay::None;
                        } else {
                            active.active = Some(id);
                            active.message = Some(errors.join("; "));
                        }
                    }
                }

                return false;
            }
            Overlay::Help(help) => {
                // The help overlay owns the keyboard while open: closing
                // keys and scrolling have an effect, everything else is
                // ignored.
                if let Some(key) = key {
                    if input::help_overlay_closes(key, keys) {
                        self.overlay = Overlay::None;
                        self.last_refresh = Instant::now();
                    } else if let Some(action) = input::help_overlay_scroll(key) {
                        let total =
                            ui::help_overlay_line_count(keys, &state.presets, terminal_width);
                        let visible = ui::help_overlay_visible_lines(
                            state,
                            keys,
                            terminal_width,
                            terminal_height,
                        )
                        .max(1);
                        let max_scroll = total.saturating_sub(visible);
                        let current = help.scroll.min(max_scroll);
                        help.scroll = match action {
                            input::HelpScrollAction::Up => current.saturating_sub(1),
                            input::HelpScrollAction::Down => {
                                current.saturating_add(1).min(max_scroll)
                            }
                            input::HelpScrollAction::PageUp => current.saturating_sub(visible),
                            input::HelpScrollAction::PageDown => {
                                current.saturating_add(visible).min(max_scroll)
                            }
                        };
                    }
                }
                return false;
            }
            Overlay::None => {}
        }

        let action = key
            .map(|key| input::key_to_action(key, keys))
            .unwrap_or(Action::None);

        // Idle ticks refresh the battery display. Polling that often would run
        // headsetcontrol several times per second, so throttle it.
        if action == Action::None && self.last_refresh.elapsed() >= STATUS_REFRESH {
            // A pending write must reach the device before a read could
            // overwrite the level shown locally.
            self.flush_pending(state, &*headset);

            let before = state.sidetone;
            app::apply_status(state, headset.status());
            self.writer.sync_baseline(state.sidetone);

            // A device that can report its level may have been changed
            // elsewhere; remember the new value.
            if state.sidetone != before {
                remember_sidetone(state, paths);
            }

            self.last_refresh = Instant::now();
        }

        let before = state.sidetone;

        match app::apply_action(action, state, &mut self.writer) {
            Outcome::Quit => {
                self.flush_pending(state, &*headset);

                if state.sidetone != before {
                    remember_sidetone(state, paths);
                }
                return true;
            }
            Outcome::Continue => {}
            Outcome::OpenConfig => {
                // Make queued changes visible before the modal opens; nothing
                // can flush while the modal owns the keyboard.
                self.flush_pending(state, &*headset);
                self.overlay = Overlay::Config(Box::new(ConfigEditor::new(
                    config::load_or_create(paths.config),
                )));
            }
            Outcome::OpenDevice => {
                self.flush_pending(state, &*headset);
                let mut editor = DeviceEditor::from_state(state);
                let warnings =
                    editor.configure_profiles(app::device_key(state.device_id), paths.profiles);
                if !warnings.is_empty() {
                    editor.message = Some(warnings.join("; "));
                }
                self.overlay = Overlay::Device(Box::new(editor));
            }
            Outcome::OpenPicker => {
                self.flush_pending(state, &*headset);
                let mut new_picker = DevicePicker::new(Vec::new(), state.device_id);
                match headset.devices() {
                    Ok(entries) => new_picker.entries = entries,
                    Err(err) => new_picker.message = Some(err.to_string()),
                }
                self.overlay = Overlay::Picker(new_picker);
            }
            Outcome::OpenHelp => {
                self.flush_pending(state, &*headset);
                self.overlay = Overlay::Help(HelpState::default());
            }
        }

        if state.sidetone != before {
            remember_sidetone(state, paths);

            let now = Instant::now();
            self.last_change = Some(now);
            if self.pending_since.is_none() {
                self.pending_since = Some(now);
            }
        }

        if self.writer.has_pending() {
            let now = Instant::now();
            let first = self.pending_since.unwrap_or(now);
            let last = self.last_change.unwrap_or(now);
            if app::write_due(first, last, now) {
                self.flush_pending(state, &*headset);
            }
        }

        false
    }

    /// Process one mouse event, then run the normal idle tick fallback.
    ///
    /// Continuous mouse motion is delivered while mouse capture is active.
    /// Routing it through the same `handle_key(None)` path keeps debounced
    /// sidetone writes and status refreshes alive on the main screen; modal
    /// overlays return early there and are not refreshed twice.
    fn handle_mouse_or_idle<H: Backend>(
        &mut self,
        mouse: MouseEvent,
        keys: &mut KeyConfig,
        state: &mut UiState,
        headset: &mut H,
        paths: &CachePaths<'_>,
        device_states: &mut app::DeviceStates,
    ) -> bool {
        if self.handle_mouse(mouse, state, headset, paths, device_states) {
            return true;
        }
        self.handle_key(None, keys, state, headset, paths, device_states)
    }

    /// Process one mouse event, routing it to the light color picker when the
    /// device modal has the popup open.
    fn handle_mouse<H: Backend>(
        &mut self,
        mouse: MouseEvent,
        state: &mut UiState,
        headset: &mut H,
        paths: &CachePaths<'_>,
        device_states: &mut app::DeviceStates,
    ) -> bool {
        let Overlay::Device(active) = &mut self.overlay else {
            return false;
        };
        if !active.is_color_picker_open() {
            return false;
        }
        let (width, height) = self.terminal_size;
        if width < ui::MIN_TERMINAL_WIDTH || height < ui::MIN_TERMINAL_HEIGHT {
            return false;
        }
        let overlay_area = ui::device_overlay_area(active, state, width, height);
        let outcome = active.handle_picker_mouse(mouse, overlay_area);
        let close = handle_device_outcome(outcome, active, state, &*headset, paths, device_states);
        if close {
            self.overlay = Overlay::None;
            self.last_refresh = Instant::now();
        }
        false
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
    let mut events = EventLoop::new(state);

    loop {
        terminal.draw(|frame| events.draw(frame, state, keys))?;

        let poll_timeout = if events.writer.has_pending() {
            Duration::from_millis(25)
        } else {
            Duration::from_millis(100)
        };
        let quit = match input::poll_event(poll_timeout) {
            Some(InputEvent::Key(key)) => {
                events.handle_key(Some(key), keys, state, headset, paths, device_states)
            }
            Some(InputEvent::Mouse(mouse)) => {
                events.handle_mouse_or_idle(mouse, keys, state, headset, paths, device_states)
            }
            None => events.handle_key(None, keys, state, headset, paths, device_states),
        };

        if quit {
            break;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::device_editor::{DeviceRow, DeviceView};
    use crate::equalizer::{ParametricBand, ParametricKind};
    use crate::headset::mock::MockHeadset;
    use crate::headset::{BatteryState, DeviceSummary};
    use crossterm::event::{KeyCode, KeyModifiers};
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;

    impl Backend for MockHeadset {
        fn reconnect(&mut self, mode: Mode, device: Option<DeviceId>) {
            self.reconnect_calls.borrow_mut().push((mode, device));
        }
    }

    struct TestPaths {
        config: PathBuf,
        level: PathBuf,
        state: PathBuf,
        lights: PathBuf,
        device_state: PathBuf,
        profiles: PathBuf,
    }

    impl TestPaths {
        fn new(dir: &Path) -> Self {
            Self {
                config: config::config_path_in(dir, Mode::Normal),
                level: config::level_path_in(dir, Mode::Normal),
                state: config::state_path_in(dir, Mode::Normal),
                lights: config::lights_state_path_in(dir, Mode::Normal),
                device_state: config::device_state_path_in(dir, Mode::Normal),
                profiles: config::profiles_path_in(dir, Mode::Normal),
            }
        }

        fn cache(&self) -> CachePaths<'_> {
            CachePaths {
                config: &self.config,
                level: &self.level,
                state: &self.state,
                lights: &self.lights,
                device_state: &self.device_state,
                profiles: &self.profiles,
            }
        }
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn state() -> UiState {
        let mut state = UiState::new(50, Mode::Normal);
        state.device_id = Some(DeviceId::new(0xf00b, 0xa00c));
        state.has_sidetone = true;
        state
    }

    fn summary(device_id: DeviceId, product: &str) -> DeviceSummary {
        DeviceSummary {
            device_id: Some(device_id),
            product: product.to_string(),
            vendor: "Vendor".to_string(),
            status: "success".to_string(),
            battery_level: Some(42),
            battery_state: Some(BatteryState::Medium),
        }
    }

    fn band(freq: u16, gain: f64, q: f64) -> ParametricBand {
        ParametricBand {
            freq,
            gain,
            q,
            kind: ParametricKind::Peaking,
        }
    }

    #[test]
    fn device_write_success_updates_editor_state_and_cache() {
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let headset = MockHeadset::available();
        let mut state = state();
        state.last_error = Some("old error".to_string());
        let mut device_states = app::DeviceStates::default();
        let mut editor = DeviceEditor::from_state(&state);
        editor.lights_on = false;
        editor.message = Some("old message".to_string());

        let close = handle_device_outcome(
            DeviceOutcome::SetLights(true),
            &mut editor,
            &mut state,
            &headset,
            &paths,
            &mut device_states,
        );

        assert!(!close);
        assert!(editor.lights_on);
        assert!(state.lights_on);
        assert_eq!(state.device_state.lights_on, Some(true));
        assert_eq!(editor.message, None);
        assert_eq!(state.last_error, None);
        assert_eq!(*headset.lights_calls.borrow(), vec![true]);
        assert_eq!(
            device_states.get(state.device_id).and_then(|s| s.lights_on),
            Some(true)
        );
        assert!(paths.device_state.exists());
    }

    #[test]
    fn device_volume_write_updates_editor_and_clears_reported_volume() {
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let headset = MockHeadset::available();
        let mut state = state();
        state.reported_volume = Some(30);
        let mut device_states = app::DeviceStates::default();
        let mut editor = DeviceEditor::from_state(&state);

        let close = handle_device_outcome(
            DeviceOutcome::SetVolume(80),
            &mut editor,
            &mut state,
            &headset,
            &paths,
            &mut device_states,
        );

        assert!(!close);
        assert_eq!(editor.volume, 80);
        assert_eq!(state.reported_volume, None);
        assert_eq!(state.device_state.volume, Some(80));
        assert_eq!(*headset.volume_calls.borrow(), vec![80]);
    }

    #[test]
    fn device_write_failure_keeps_editor_and_cache_and_sets_messages() {
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut headset = MockHeadset::available();
        headset.fail_set = true;
        let mut state = state();
        let mut device_states = app::DeviceStates::default();
        device_states.entry(state.device_id).volume = Some(40);
        state.device_state = device_states
            .get(state.device_id)
            .cloned()
            .unwrap_or_default();
        app::save_device_states(paths.device_state, &device_states).unwrap();
        let cache_before = std::fs::read(paths.device_state).unwrap();
        let mut editor = DeviceEditor::from_state(&state);

        let close = handle_device_outcome(
            DeviceOutcome::SetVolume(80),
            &mut editor,
            &mut state,
            &headset,
            &paths,
            &mut device_states,
        );

        assert!(!close);
        assert_eq!(editor.volume, 40);
        assert_eq!(state.device_state.volume, Some(40));
        assert_eq!(
            device_states.get(state.device_id).and_then(|s| s.volume),
            Some(40)
        );
        assert_eq!(std::fs::read(paths.device_state).unwrap(), cache_before);
        assert_eq!(editor.message, state.last_error);
        assert!(
            editor
                .message
                .as_deref()
                .is_some_and(|message| message.contains("headsetcontrol"))
        );
        assert_eq!(*headset.volume_calls.borrow(), vec![80]);
    }

    #[test]
    fn modals_block_main_keys() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = EventLoop::new(&state);

        events.overlay = Overlay::Config(Box::new(ConfigEditor::new(Config::default())));
        assert!(!events.handle_key(
            Some(key(KeyCode::Char('a'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));
        assert_eq!(state.sidetone, 50);
        assert!(matches!(events.overlay, Overlay::Config(_)));

        events.overlay = Overlay::Device(Box::new(DeviceEditor::from_state(&state)));
        assert!(!events.handle_key(
            Some(key(KeyCode::Char('a'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));
        assert_eq!(state.sidetone, 50);
        assert!(matches!(events.overlay, Overlay::Device(_)));

        events.overlay = Overlay::Picker(DevicePicker::new(Vec::new(), state.device_id));
        assert!(!events.handle_key(
            Some(key(KeyCode::Char('a'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));
        assert_eq!(state.sidetone, 50);
        assert!(matches!(events.overlay, Overlay::Picker(_)));

        events.overlay = Overlay::Help(HelpState::default());
        assert!(!events.handle_key(
            Some(key(KeyCode::Char('a'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));
        assert_eq!(state.sidetone, 50);
        assert!(matches!(events.overlay, Overlay::Help(_)));
    }

    #[test]
    fn escape_closes_the_active_overlay() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = EventLoop::new(&state);

        events.overlay = Overlay::Config(Box::new(ConfigEditor::new(Config::default())));
        events.handle_key(
            Some(key(KeyCode::Esc)),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert!(matches!(events.overlay, Overlay::None));

        events.overlay = Overlay::Device(Box::new(DeviceEditor::from_state(&state)));
        events.handle_key(
            Some(key(KeyCode::Esc)),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert!(matches!(events.overlay, Overlay::None));

        events.overlay = Overlay::Picker(DevicePicker::new(Vec::new(), state.device_id));
        events.handle_key(
            Some(key(KeyCode::Esc)),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert!(matches!(events.overlay, Overlay::None));

        events.overlay = Overlay::Help(HelpState::default());
        events.handle_key(
            Some(key(KeyCode::Esc)),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert!(matches!(events.overlay, Overlay::None));
        assert_eq!(state.sidetone, 50);
    }

    #[test]
    fn main_keys_open_overlays_and_work_again_after_closing() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = EventLoop::new(&state);

        events.handle_key(
            Some(key(KeyCode::Char('?'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert!(matches!(events.overlay, Overlay::Help(_)));

        events.handle_key(
            Some(key(KeyCode::Char('m'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert!(matches!(events.overlay, Overlay::Help(_)));

        events.handle_key(
            Some(key(KeyCode::Esc)),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert!(matches!(events.overlay, Overlay::None));

        events.handle_key(
            Some(key(KeyCode::Char('a'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert_eq!(state.sidetone, 49);
    }
    #[test]
    fn help_overlay_scrolls_clamps_and_resets_when_reopened() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = EventLoop::new(&state);
        events.terminal_size = (80, 16);

        let press = |events: &mut EventLoop,
                     key: KeyEvent,
                     keys: &mut KeyConfig,
                     state: &mut UiState,
                     headset: &mut MockHeadset,
                     device_states: &mut app::DeviceStates|
         -> bool {
            events.handle_key(Some(key), keys, state, headset, &paths, device_states)
        };
        let scroll = |events: &EventLoop| match &events.overlay {
            Overlay::Help(help) => help.scroll,
            _ => panic!("expected help overlay"),
        };

        assert!(!press(
            &mut events,
            key(KeyCode::Char('?')),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states
        ));
        assert_eq!(scroll(&events), 0);

        press(
            &mut events,
            key(KeyCode::Down),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), 1);
        press(
            &mut events,
            key(KeyCode::Up),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), 0);
        press(
            &mut events,
            key(KeyCode::Up),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), 0);

        press(
            &mut events,
            key(KeyCode::PageDown),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        let visible_80_16 = ui::help_overlay_visible_lines(&state, &keys, 80, 16).max(1);
        let max_scroll_80_16 = 22 - visible_80_16;
        assert_eq!(scroll(&events), max_scroll_80_16);
        press(
            &mut events,
            key(KeyCode::Down),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), max_scroll_80_16);
        press(
            &mut events,
            key(KeyCode::PageUp),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), 0);

        // Scrolling and ignored keys must not quit or change the sidetone.
        let before = state.sidetone;
        for ignored in [
            key(KeyCode::Char('q')),
            key(KeyCode::Char('a')),
            key(KeyCode::Left),
        ] {
            assert!(!press(
                &mut events,
                ignored,
                &mut keys,
                &mut state,
                &mut headset,
                &mut device_states
            ));
            assert_eq!(state.sidetone, before);
            assert!(matches!(events.overlay, Overlay::Help(_)));
        }

        press(
            &mut events,
            key(KeyCode::Down),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), 1);
        assert!(!press(
            &mut events,
            key(KeyCode::Esc),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states
        ));
        assert!(matches!(events.overlay, Overlay::None));

        press(
            &mut events,
            key(KeyCode::Char('?')),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert!(matches!(events.overlay, Overlay::Help(_)));
        assert_eq!(scroll(&events), 0);

        assert!(!press(
            &mut events,
            key(KeyCode::Enter),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states
        ));
        assert!(matches!(events.overlay, Overlay::None));
    }

    #[test]
    fn help_scroll_clamps_before_moving_after_terminal_resize() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = EventLoop::new(&state);
        events.terminal_size = (80, 16);

        let press = |events: &mut EventLoop,
                     key: KeyEvent,
                     keys: &mut KeyConfig,
                     state: &mut UiState,
                     headset: &mut MockHeadset,
                     device_states: &mut app::DeviceStates|
         -> bool {
            events.handle_key(Some(key), keys, state, headset, &paths, device_states)
        };
        let scroll = |events: &EventLoop| match &events.overlay {
            Overlay::Help(help) => help.scroll,
            _ => panic!("expected help overlay"),
        };

        press(
            &mut events,
            key(KeyCode::Char('?')),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        press(
            &mut events,
            key(KeyCode::PageDown),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        let visible_80_16 = ui::help_overlay_visible_lines(&state, &keys, 80, 16).max(1);
        assert_eq!(scroll(&events), 11.min(22 - visible_80_16));

        // Resizing taller shrinks the maximum scroll offset; Up must clamp the
        // stale offset first and move the visible position immediately.
        events.terminal_size = (80, 18);
        let visible_80_18 = ui::help_overlay_visible_lines(&state, &keys, 80, 18).max(1);
        let max_scroll_80_18 = 22 - visible_80_18;
        press(
            &mut events,
            key(KeyCode::Up),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), max_scroll_80_18 - 1);

        press(
            &mut events,
            key(KeyCode::PageDown),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), max_scroll_80_18);

        // When every line fits there is no scroll offset left.
        events.terminal_size = (120, 24);
        press(
            &mut events,
            key(KeyCode::PageUp),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), 0);

        // PageUp from a stale bottom offset also moves to the top immediately.
        events.terminal_size = (80, 16);
        press(
            &mut events,
            key(KeyCode::PageDown),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), 11.min(22 - visible_80_16));
        events.terminal_size = (80, 18);
        press(
            &mut events,
            key(KeyCode::PageUp),
            &mut keys,
            &mut state,
            &mut headset,
            &mut device_states,
        );
        assert_eq!(scroll(&events), 0);
        assert_eq!(state.sidetone, 50);
    }

    #[test]
    fn main_keys_open_device_and_config_overlays() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = EventLoop::new(&state);

        assert!(!events.handle_key(
            Some(key(KeyCode::Char('m'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));
        assert!(matches!(events.overlay, Overlay::Device(_)));

        events.handle_key(
            Some(key(KeyCode::Esc)),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        events.handle_key(
            Some(key(KeyCode::Char('c'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert!(matches!(events.overlay, Overlay::Config(_)));
        assert!(paths.config.exists());
    }

    #[test]
    fn picker_shows_devices_success_and_error() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let first = DeviceId::new(0x1038, 0x12ad);
        let second = DeviceId::new(0x046d, 0x0a38);
        let mut headset = MockHeadset::available()
            .with_devices(vec![summary(first, "Arctis"), summary(second, "Nova")]);
        let mut events = EventLoop::new(&state);

        events.handle_key(
            Some(key(KeyCode::Char('p'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        let Overlay::Picker(picker) = &events.overlay else {
            panic!("expected picker overlay");
        };
        assert_eq!(picker.entries.len(), 2);
        assert_eq!(picker.entries[0].product, "Arctis");
        assert_eq!(picker.entries[1].product, "Nova");
        assert_eq!(picker.message, None);

        let mut missing = MockHeadset::missing();
        let mut events = EventLoop::new(&state);
        events.handle_key(
            Some(key(KeyCode::Char('p'))),
            &mut keys,
            &mut state,
            &mut missing,
            &paths,
            &mut device_states,
        );
        let Overlay::Picker(picker) = &events.overlay else {
            panic!("expected picker overlay");
        };
        assert!(picker.entries.is_empty());
        assert_eq!(
            picker.message.as_deref(),
            Some("no supported headset found")
        );
    }

    #[test]
    fn picker_selection_reconnects_and_persists_to_injected_config() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let selected = DeviceId::new(0x1038, 0x12ad);
        let mut headset = MockHeadset::available().with_devices(vec![summary(selected, "Arctis")]);
        let mut events = EventLoop::new(&state);

        events.handle_key(
            Some(key(KeyCode::Char('p'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert!(matches!(events.overlay, Overlay::Picker(_)));

        events.handle_key(
            Some(key(KeyCode::Enter)),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );

        assert!(matches!(events.overlay, Overlay::None));
        assert_eq!(
            *headset.reconnect_calls.borrow(),
            vec![(Mode::Normal, Some(selected))]
        );
        assert_eq!(
            config::read(paths.config).and_then(|config| config.device),
            Some(selected)
        );
    }

    #[test]
    fn custom_equalizer_write_finishes_subview_and_stays_open_on_failure() {
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut state = state();
        let mut device_states = app::DeviceStates::default();
        let mut headset = MockHeadset::available();
        let old = vec![0.0, 1.0, 2.0];
        let new = vec![2.0, 1.0, 0.0];
        let mut editor = DeviceEditor::new(
            "EQ Device",
            vec!["equalizer".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_curve = Some(old.clone());
        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));
        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerCurve(_)));

        assert!(!handle_device_outcome(
            DeviceOutcome::SetEqualizerCurve(new.clone()),
            &mut editor,
            &mut state,
            &headset,
            &paths,
            &mut device_states,
        ));
        assert!(matches!(editor.view(), DeviceView::List));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Equalizer));
        assert_eq!(editor.equalizer_curve, Some(new.clone()));
        assert_eq!(editor.equalizer_mode, Some(EqualizerMode::Custom));
        assert_eq!(*headset.equalizer_calls.borrow(), vec![new.clone()]);
        assert_eq!(state.device_state.equalizer_curve, Some(new));

        editor.equalizer_curve = Some(old.clone());
        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));
        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerCurve(_)));
        editor.handle_key(key(KeyCode::Up));
        headset.fail_set = true;
        let attempted = vec![3.0, 2.0, 1.0];
        assert!(!handle_device_outcome(
            DeviceOutcome::SetEqualizerCurve(attempted.clone()),
            &mut editor,
            &mut state,
            &headset,
            &paths,
            &mut device_states,
        ));
        let DeviceView::EqualizerCurve(custom) = editor.view() else {
            panic!("expected custom editor to stay open");
        };
        assert!(custom.is_dirty());
        assert_eq!(editor.equalizer_curve, Some(old));
        assert_eq!(editor.message, state.last_error);
        assert!(editor.message.is_some());
    }

    #[test]
    fn parametric_equalizer_write_finishes_subview_and_stays_open_on_failure() {
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut state = state();
        let mut device_states = app::DeviceStates::default();
        let mut headset = MockHeadset::available();
        let old = vec![band(250, -2.0, 1.0)];
        let new = vec![band(1000, 3.0, 1.5)];
        let mut editor = DeviceEditor::new(
            "EQ Device",
            vec!["parametric equalizer".to_string()],
            None,
            None,
            false,
        );
        editor.parametric_equalizer = Some(old.clone());
        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));
        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::Parametric(_)));

        assert!(!handle_device_outcome(
            DeviceOutcome::SetParametricEqualizer(new.clone()),
            &mut editor,
            &mut state,
            &headset,
            &paths,
            &mut device_states,
        ));
        assert!(matches!(editor.view(), DeviceView::List));
        assert_eq!(editor.selected_row(), Some(DeviceRow::Equalizer));
        assert_eq!(editor.parametric_equalizer, Some(new.clone()));
        assert_eq!(editor.equalizer_mode, Some(EqualizerMode::Parametric));
        assert_eq!(
            *headset.parametric_equalizer_calls.borrow(),
            vec![new.clone()]
        );
        assert_eq!(state.device_state.parametric_equalizer, Some(new.clone()));

        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));
        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::Parametric(_)));
        editor.handle_key(key(KeyCode::Tab));
        editor.handle_key(key(KeyCode::Up));
        headset.fail_set = true;
        let attempted = vec![band(500, 1.0, 2.0)];
        assert!(!handle_device_outcome(
            DeviceOutcome::SetParametricEqualizer(attempted.clone()),
            &mut editor,
            &mut state,
            &headset,
            &paths,
            &mut device_states,
        ));
        let DeviceView::Parametric(param) = editor.view() else {
            panic!("expected parametric editor to stay open");
        };
        assert!(param.is_dirty());
        assert_eq!(editor.parametric_equalizer, Some(new));
        assert_eq!(editor.message, state.last_error);
        assert!(editor.message.is_some());
    }

    #[test]
    fn equalizer_hub_preset_write_updates_mode_and_stays_in_hub() {
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut state = state();
        let mut device_states = app::DeviceStates::default();
        let headset = MockHeadset::available();
        let mut editor = DeviceEditor::new(
            "EQ Device",
            vec!["equalizer preset".to_string(), "equalizer".to_string()],
            None,
            None,
            false,
        );
        editor.equalizer_presets = vec!["flat".to_string()];
        editor.equalizer_presets_count = Some(1);
        editor.equalizer_mode = Some(EqualizerMode::Custom);

        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));
        editor.handle_key(key(KeyCode::Home));
        let outcome = editor.handle_key(key(KeyCode::Enter));
        assert_eq!(outcome, DeviceOutcome::SetEqualizerPreset(0));

        assert!(!handle_device_outcome(
            outcome,
            &mut editor,
            &mut state,
            &headset,
            &paths,
            &mut device_states,
        ));
        assert!(matches!(editor.view(), DeviceView::EqualizerHub(_)));
        assert_eq!(editor.equalizer_mode, Some(EqualizerMode::Preset));
        assert_eq!(editor.equalizer_preset, 0);
        assert_eq!(*headset.equalizer_preset_calls.borrow(), vec![0]);
        assert_eq!(
            state.device_state.equalizer_mode,
            Some(EqualizerMode::Preset)
        );
    }

    #[test]
    fn pending_sidetone_write_is_flushed_before_opening_overlay() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = EventLoop::new(&state);

        events.handle_key(
            Some(key(KeyCode::Char('d'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert_eq!(state.sidetone, 51);
        assert!(events.writer.has_pending());
        assert!(events.pending_since.is_some());

        events.handle_key(
            Some(key(KeyCode::Char('m'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );

        assert!(matches!(events.overlay, Overlay::Device(_)));
        assert_eq!(headset.calls(), vec![51]);
        assert!(!events.writer.has_pending());
        assert!(events.pending_since.is_none());
        assert!(events.last_change.is_none());
        assert_eq!(state.last_error, None);
    }

    #[test]
    fn pending_sidetone_write_is_flushed_on_quit() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = EventLoop::new(&state);

        events.handle_key(
            Some(key(KeyCode::Char('d'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );
        assert!(events.writer.has_pending());

        let quit = events.handle_key(
            Some(key(KeyCode::Char('q'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );

        assert!(quit);
        assert_eq!(headset.calls(), vec![51]);
        assert!(!events.writer.has_pending());
        assert!(events.pending_since.is_none());
        assert!(events.last_change.is_none());
    }

    fn mouse_event(kind: crossterm::event::MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn picker_overlay(light_color: Option<crate::headset::Rgb>) -> EventLoop {
        let mut state = state();
        state.capabilities = vec!["light color".to_string()];
        let mut editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );
        editor.light_color = light_color;
        assert_eq!(
            editor.handle_key(key(KeyCode::Enter)),
            DeviceOutcome::Continue
        );
        assert!(editor.is_color_picker_open());
        let mut events = EventLoop::new(&state);
        events.terminal_size = (40, 12);
        events.overlay = Overlay::Device(Box::new(editor));
        events
    }

    fn picker_layout(events: &EventLoop) -> crate::color_picker::ColorPickerLayout {
        let Overlay::Device(editor) = &events.overlay else {
            panic!("expected device overlay");
        };
        let (width, height) = events.terminal_size;
        let state = state();
        let area = ui::device_overlay_area(editor, &state, width, height);
        crate::color_picker::ColorPickerLayout::new(area)
    }

    #[test]
    fn picker_mouse_hover_updates_highlight_and_preview_without_writing() {
        use crossterm::event::MouseEventKind;

        let mut state = state();
        state.capabilities = vec!["light color".to_string()];
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = picker_overlay(None);
        let layout = picker_layout(&events);
        let column = layout.grid_x + 1 + 4;
        let row = layout.grid_y + 2;
        assert!(!events.handle_mouse(
            mouse_event(MouseEventKind::Moved, column, row),
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));

        assert!(headset.light_color_calls.borrow().is_empty());
        assert!(state.device_state.light_color.is_none());
        assert!(!state.lights_on);
        let Overlay::Device(editor) = &events.overlay else {
            panic!("expected device overlay");
        };
        assert!(editor.is_color_picker_open());
        assert_eq!(
            editor.color_picker().unwrap().highlighted_color(),
            crate::headset::Rgb::new(255, 128, 0)
        );
    }

    #[test]
    fn picker_hex_mode_ignores_mouse_hover_and_click() {
        use crossterm::event::{MouseButton, MouseEventKind};

        let mut keys = KeyConfig::default();
        let mut state = state();
        state.capabilities = vec!["light color".to_string()];
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = picker_overlay(None);
        assert!(!events.handle_key(
            Some(key(KeyCode::Tab)),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));
        let layout = picker_layout(&events);
        let column = layout.grid_x + 1;
        let row = layout.grid_y + 2;
        for kind in [
            MouseEventKind::Moved,
            MouseEventKind::Down(MouseButton::Left),
        ] {
            assert!(!events.handle_mouse(
                mouse_event(kind, column, row),
                &mut state,
                &mut headset,
                &paths,
                &mut device_states,
            ));
        }
        assert!(headset.light_color_calls.borrow().is_empty());
        assert!(state.device_state.light_color.is_none());
        assert!(!state.lights_on);
        let Overlay::Device(editor) = &events.overlay else {
            panic!("expected device overlay");
        };
        assert!(editor.is_color_picker_open());
        let picker = editor.color_picker().unwrap();
        assert!(picker.is_hex_mode());
        assert_eq!(picker.hex_buffer(), "ffffff");
        assert_eq!(
            picker.highlighted_color(),
            crate::headset::Rgb::new(255, 255, 255)
        );
    }

    #[test]
    fn picker_mouse_tracks_state_dependent_footer_geometry() {
        use crossterm::event::MouseEventKind;

        for (width, height) in [(40u16, 12u16), (50, 24), (55, 24), (60, 24), (62, 24)] {
            let mut state = state();
            state.capabilities = vec!["light color".to_string()];
            let mut headset = MockHeadset::available();
            let mut device_states = app::DeviceStates::default();
            let dir = TempDir::new().unwrap();
            let test_paths = TestPaths::new(dir.path());
            let paths = test_paths.cache();
            let mut events = picker_overlay(None);
            events.terminal_size = (width, height);
            let layout = picker_layout(&events);
            let column = layout.grid_x + 1 + 4;
            let row = layout.grid_y + 2;
            assert!(!events.handle_mouse(
                mouse_event(MouseEventKind::Moved, column, row),
                &mut state,
                &mut headset,
                &paths,
                &mut device_states,
            ));
            let Overlay::Device(editor) = &events.overlay else {
                panic!("expected device overlay");
            };
            assert_eq!(
                editor.color_picker().unwrap().highlighted_color(),
                crate::headset::Rgb::new(255, 128, 0),
                "{width}x{height}"
            );
        }
    }

    #[test]
    fn picker_mouse_left_click_applies_writes_cache_and_turns_lights_on() {
        use crossterm::event::{MouseButton, MouseEventKind};

        let mut state = state();
        state.capabilities = vec!["light color".to_string()];
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = picker_overlay(None);
        let layout = picker_layout(&events);
        let column = layout.grid_x + 1;
        let row = layout.grid_y + 2;
        assert!(!events.handle_mouse(
            mouse_event(MouseEventKind::Down(MouseButton::Left), column, row),
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));

        let red = crate::headset::Rgb::new(255, 0, 0);
        assert_eq!(*headset.light_color_calls.borrow(), vec![red]);
        assert_eq!(state.device_state.light_color, Some(red));
        assert!(state.lights_on);
        assert!(paths.device_state.exists());
        assert_eq!(
            device_states
                .get(state.device_id)
                .and_then(|entry| entry.light_color),
            Some(red)
        );
        let Overlay::Device(editor) = &events.overlay else {
            panic!("expected device overlay");
        };
        assert!(!editor.is_color_picker_open());
        assert_eq!(editor.light_color, Some(red));
        assert!(editor.lights_on);
        assert_eq!(editor.message, None);
    }

    #[test]
    fn picker_mouse_click_on_unchanged_color_closes_without_write() {
        use crossterm::event::{MouseButton, MouseEventKind};

        let mut state = state();
        state.capabilities = vec!["light color".to_string()];
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = picker_overlay(None);
        let layout = picker_layout(&events);
        // Row 0, column 7 is white, the default displayed color.
        let column = layout.grid_x + 1 + 7 * 4;
        let row = layout.grid_y;
        assert!(!events.handle_mouse(
            mouse_event(MouseEventKind::Down(MouseButton::Left), column, row),
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));

        assert!(headset.light_color_calls.borrow().is_empty());
        assert!(state.device_state.light_color.is_none());
        assert!(!state.lights_on);
        assert!(!paths.device_state.exists());
        let Overlay::Device(editor) = &events.overlay else {
            panic!("expected device overlay");
        };
        assert!(!editor.is_color_picker_open());
        assert_eq!(editor.light_color, None);
    }

    #[test]
    fn picker_mouse_ignores_outside_clicks_and_other_buttons() {
        use crossterm::event::{MouseButton, MouseEventKind};

        let mut state = state();
        state.capabilities = vec!["light color".to_string()];
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = picker_overlay(None);
        let layout = picker_layout(&events);
        let column = layout.grid_x + 1;
        let row = layout.grid_y + 2;

        for (kind, column, row) in [
            (MouseEventKind::Down(MouseButton::Left), 0, 0),
            (
                MouseEventKind::Down(MouseButton::Left),
                column,
                layout.inner.y,
            ),
            (MouseEventKind::Down(MouseButton::Left), layout.grid_x, row),
            (MouseEventKind::Down(MouseButton::Right), column, row),
            (MouseEventKind::Down(MouseButton::Middle), column, row),
            (MouseEventKind::Up(MouseButton::Left), column, row),
            (MouseEventKind::Drag(MouseButton::Left), column, row),
            (MouseEventKind::ScrollUp, column, row),
            (MouseEventKind::ScrollDown, column, row),
            (MouseEventKind::ScrollLeft, column, row),
            (MouseEventKind::ScrollRight, column, row),
        ] {
            assert!(!events.handle_mouse(
                mouse_event(kind, column, row),
                &mut state,
                &mut headset,
                &paths,
                &mut device_states,
            ));
        }

        assert!(headset.light_color_calls.borrow().is_empty());
        assert!(state.device_state.light_color.is_none());
        let Overlay::Device(editor) = &events.overlay else {
            panic!("expected device overlay");
        };
        assert!(editor.is_color_picker_open());
        assert_eq!(
            editor.color_picker().unwrap().highlighted_color(),
            crate::headset::Rgb::new(255, 255, 255)
        );
    }

    #[test]
    fn mouse_motion_does_not_starve_idle_writes_and_refreshes() {
        use crossterm::event::MouseEventKind;

        let mut keys = KeyConfig::default();
        let mut state = state();
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = EventLoop::new(&state);

        assert!(!events.handle_key(
            Some(key(KeyCode::Char('d'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));
        assert_eq!(state.sidetone, 51);
        assert!(events.writer.has_pending());
        let old = Instant::now() - Duration::from_secs(5);
        events.pending_since = Some(old);
        events.last_change = Some(old);
        events.last_refresh = Instant::now();
        assert_eq!(state.battery, None);

        assert!(!events.handle_mouse_or_idle(
            mouse_event(MouseEventKind::Moved, 0, 0),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));
        assert_eq!(headset.calls(), vec![51]);
        assert!(!events.writer.has_pending());
        assert_eq!(state.battery, None);

        events.last_refresh = old;
        assert!(!events.handle_mouse_or_idle(
            mouse_event(MouseEventKind::Moved, 0, 0),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));
        assert_eq!(state.battery, Some(42));
        assert!(events.last_refresh.elapsed() < Duration::from_secs(1));

        // Modal overlays own the keyboard and must not be double-refreshed by
        // mouse motion routed through the idle fallback.
        events.overlay = Overlay::Device(Box::new(DeviceEditor::from_state(&state)));
        state.battery = None;
        events.last_refresh = old;
        let refresh_before = events.last_refresh;
        assert!(!events.handle_mouse_or_idle(
            mouse_event(MouseEventKind::Moved, 0, 0),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        ));
        assert_eq!(state.battery, None);
        assert_eq!(events.last_refresh, refresh_before);
    }

    #[test]
    fn mouse_events_are_ignored_without_an_open_picker() {
        use crossterm::event::{MouseButton, MouseEventKind};

        let mut state = state();
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        let mut events = EventLoop::new(&state);
        events.terminal_size = (40, 12);
        let layout = picker_layout(&picker_overlay(None));
        let click = mouse_event(
            MouseEventKind::Down(MouseButton::Left),
            layout.grid_x + 1,
            layout.grid_y + 2,
        );

        assert!(!events.handle_mouse(click, &mut state, &mut headset, &paths, &mut device_states));
        assert!(matches!(events.overlay, Overlay::None));

        let editor = DeviceEditor::new(
            "Test Device",
            vec!["light color".to_string()],
            None,
            None,
            false,
        );
        events.overlay = Overlay::Device(Box::new(editor));
        assert!(!events.handle_mouse(click, &mut state, &mut headset, &paths, &mut device_states));
        assert!(headset.light_color_calls.borrow().is_empty());
        let Overlay::Device(editor) = &events.overlay else {
            panic!("expected device overlay");
        };
        assert!(!editor.is_color_picker_open());

        events.overlay = Overlay::Config(Box::new(ConfigEditor::new(Config::default())));
        assert!(!events.handle_mouse(click, &mut state, &mut headset, &paths, &mut device_states));
        assert!(headset.light_color_calls.borrow().is_empty());
    }

    #[test]
    fn opening_device_modal_loads_device_profiles_and_surfaces_warnings() {
        let mut keys = KeyConfig::default();
        let mut state = state();
        state.capabilities = vec!["equalizer".to_string()];
        let mut headset = MockHeadset::available();
        let mut device_states = app::DeviceStates::default();
        let dir = TempDir::new().unwrap();
        let test_paths = TestPaths::new(dir.path());
        let paths = test_paths.cache();
        std::fs::write(
            paths.profiles,
            r#"
[devices."f00b:a00c".profiles.Bass]
kind = "custom"
bands = [1.0, 2.0]

[devices."f00b:a00c".profiles.Broken]
kind = "custom"
bands = "not numbers"
"#,
        )
        .unwrap();
        let mut events = EventLoop::new(&state);

        events.handle_key(
            Some(key(KeyCode::Char('m'))),
            &mut keys,
            &mut state,
            &mut headset,
            &paths,
            &mut device_states,
        );

        let Overlay::Device(editor) = &events.overlay else {
            panic!("expected device editor overlay");
        };
        assert_eq!(editor.profile_count(), 1);
        let message = editor.message.as_deref().expect("load warning");
        assert!(message.contains("Profiles: skipped"), "{message}");
        assert!(message.contains("Broken"), "{message}");
    }
}
