//! Named equalizer profiles stored per device.
//!
//! Profiles live in `~/.config/headset-tui/profiles.toml` (or
//! `profiles.test.toml` in test mode) as nested tables keyed by the device's
//! canonical `vid:pid` key:
//!
//! ```toml
//! [devices."1038:12ad".profiles.Bass]
//! kind = "custom"
//! bands = [4.0, 2.0, 0.0]
//!
//! [devices."1038:12ad".profiles.Vocal]
//! kind = "parametric"
//! bands = [{ freq = 250, gain = -2.0, q = 1.0, kind = "lowshelf" }]
//! ```
//!
//! Loading is tolerant per profile entry: malformed or invalid profiles are
//! skipped and reported as warnings while the rest of the file is kept. A
//! completely unparseable file yields an empty store plus a warning. Saving
//! writes a temporary file in the same directory and atomically renames it
//! over the target.

use crate::equalizer::{
    EqualizerInfo, ParametricBand, validate_equalizer_curve, validate_parametric_bands,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

/// Maximum accepted profile name length in characters.
pub const MAX_PROFILE_NAME_CHARS: usize = 32;

/// One saved equalizer profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "bands", rename_all = "lowercase")]
pub enum EqProfile {
    Custom(Vec<f64>),
    Parametric(Vec<ParametricBand>),
}

impl EqProfile {
    /// Short kind label used in the profile list and messages.
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::Custom(_) => "custom",
            Self::Parametric(_) => "parametric",
        }
    }

    /// Number of bands stored in the profile.
    pub fn band_count(&self) -> usize {
        match self {
            Self::Custom(bands) => bands.len(),
            Self::Parametric(bands) => bands.len(),
        }
    }

    /// Compact summary such as `custom · 10 bands`.
    pub fn summary(&self) -> String {
        format!("{} · {} bands", self.kind_label(), self.band_count())
    }
}

/// Profiles stored for one device key.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceProfiles {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub profiles: BTreeMap<String, EqProfile>,
}

/// All saved profiles keyed by device (`vid:pid` or `unknown`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqProfiles {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub devices: BTreeMap<String, DeviceProfiles>,
}

impl EqProfiles {
    /// Profiles for `device_key`, if the device has any.
    pub fn profiles_for(&self, device_key: &str) -> Option<&BTreeMap<String, EqProfile>> {
        self.devices
            .get(device_key)
            .map(|device| &device.profiles)
            .filter(|profiles| !profiles.is_empty())
    }

    /// Profile named `name` for `device_key`, if present.
    pub fn get(&self, device_key: &str, name: &str) -> Option<&EqProfile> {
        self.profiles_for(device_key)?.get(name)
    }

    /// Insert or replace a profile for `device_key`.
    pub fn insert(&mut self, device_key: &str, name: String, profile: EqProfile) {
        self.devices
            .entry(device_key.to_string())
            .or_default()
            .profiles
            .insert(name, profile);
    }

    /// Remove a profile for `device_key`, returning it when it existed.
    pub fn remove(&mut self, device_key: &str, name: &str) -> Option<EqProfile> {
        let removed = self
            .devices
            .get_mut(device_key)
            .and_then(|device| device.profiles.remove(name));
        let empty = self
            .devices
            .get(device_key)
            .is_some_and(|device| device.profiles.is_empty());
        if empty {
            self.devices.remove(device_key);
        }
        removed
    }

    /// Number of saved profiles for `device_key`.
    pub fn count_for(&self, device_key: &str) -> usize {
        self.profiles_for(device_key).map_or(0, BTreeMap::len)
    }
}

/// Trim and validate a profile name.
///
/// Names must be non-empty, at most 32 characters after trimming, and contain
/// no control characters.
pub fn validate_profile_name(input: &str) -> Result<String, String> {
    if input.chars().any(char::is_control) {
        return Err("Profile name cannot contain control characters".to_string());
    }
    let name = input.trim();
    if name.is_empty() {
        return Err("Profile name cannot be empty".to_string());
    }
    if name.chars().count() > MAX_PROFILE_NAME_CHARS {
        return Err(format!(
            "Profile name must be at most {MAX_PROFILE_NAME_CHARS} characters"
        ));
    }
    Ok(name.to_string())
}

/// Validate and normalize a custom profile for `info`.
///
/// The curve must match the device band count and is snapped/clamped via
/// [`validate_equalizer_curve`]. Errors name the profile and reason.
pub fn validate_custom_profile(
    name: &str,
    profile: &EqProfile,
    info: &EqualizerInfo,
) -> Result<Vec<f64>, String> {
    match profile {
        EqProfile::Custom(bands) => validate_equalizer_curve(bands, info)
            .map_err(|reason| format!("Profile \"{name}\": {reason}")),
        EqProfile::Parametric(_) => Err(format!(
            "Profile \"{name}\": saved as parametric, not custom"
        )),
    }
}

/// Validate a parametric profile against the device limits.
///
/// Errors name the profile and reason.
pub fn validate_parametric_profile(
    name: &str,
    profile: &EqProfile,
    info: Option<&EqualizerInfo>,
) -> Result<Vec<ParametricBand>, String> {
    match profile {
        EqProfile::Parametric(bands) => validate_parametric_bands(bands, info)
            .map(|()| bands.clone())
            .map_err(|reason| format!("Profile \"{name}\": {reason}")),
        EqProfile::Custom(_) => Err(format!(
            "Profile \"{name}\": saved as custom, not parametric"
        )),
    }
}

fn validate_profile_shape(profile: &EqProfile) -> Result<(), String> {
    match profile {
        EqProfile::Custom(bands) => {
            if bands.is_empty() {
                return Err("custom profile needs at least one band".to_string());
            }
            if bands.iter().any(|value| !value.is_finite()) {
                return Err("equalizer gains must be finite numbers".to_string());
            }
            Ok(())
        }
        EqProfile::Parametric(bands) => {
            if bands.is_empty() {
                return Err("parametric profile needs at least one band".to_string());
            }
            if bands.len() > 16 {
                return Err(format!(
                    "parametric profile supports at most 16 bands, got {}",
                    bands.len()
                ));
            }
            for (index, band) in bands.iter().enumerate() {
                let number = index + 1;
                if !band.gain.is_finite() {
                    return Err(format!("Band {number}: gain must be a finite number"));
                }
                if !(20..=20_000).contains(&band.freq) {
                    return Err(format!(
                        "Band {number}: frequency must be between 20 and 20000 Hz"
                    ));
                }
                if !band.q.is_finite() || band.q <= 0.0 || band.q > 20.0 {
                    return Err(format!(
                        "Band {number}: Q must be greater than 0 and at most 20"
                    ));
                }
            }
            Ok(())
        }
    }
}

/// Load profiles from `path`, tolerating missing, corrupt and invalid entries.
///
/// Returns the valid profiles plus one warning per skipped entry or file
/// problem. A missing file produces an empty store without warnings.
pub fn load(path: &Path) -> (EqProfiles, Vec<String>) {
    match fs::read_to_string(path) {
        Ok(content) => parse(&content),
        Err(err) if err.kind() == io::ErrorKind::NotFound => (EqProfiles::default(), Vec::new()),
        Err(err) => (
            EqProfiles::default(),
            vec![format!("Could not read profiles {}: {err}", path.display())],
        ),
    }
}

/// Parse profile TOML text tolerantly, one profile entry at a time.
pub fn parse(content: &str) -> (EqProfiles, Vec<String>) {
    let mut loaded = EqProfiles::default();
    let mut warnings = Vec::new();
    let table: toml::Table = match content.parse() {
        Ok(table) => table,
        Err(err) => {
            warnings.push(format!("Could not parse profiles file: {err}"));
            return (loaded, warnings);
        }
    };

    let Some(devices_value) = table.get("devices") else {
        return (loaded, warnings);
    };
    let Some(devices) = devices_value.as_table() else {
        warnings.push("Profiles: 'devices' must be a table; skipped".to_string());
        return (loaded, warnings);
    };

    for (device_key, device_value) in devices {
        let Some(device_table) = device_value.as_table() else {
            warnings.push(format!(
                "Profiles: device \"{device_key}\" must be a table; skipped"
            ));
            continue;
        };
        let Some(profiles_value) = device_table.get("profiles") else {
            warnings.push(format!(
                "Profiles: device \"{device_key}\" has no profiles table; skipped"
            ));
            continue;
        };
        let Some(profile_table) = profiles_value.as_table() else {
            warnings.push(format!(
                "Profiles: device \"{device_key}\" profiles must be a table; skipped"
            ));
            continue;
        };

        for (name, value) in profile_table {
            let normalized = match validate_profile_name(name) {
                Ok(normalized) => normalized,
                Err(reason) => {
                    warnings.push(format!(
                        "Profiles: skipped \"{device_key}/{name}\": {reason}"
                    ));
                    continue;
                }
            };
            if normalized != *name {
                warnings.push(format!(
                    "Profiles: skipped \"{device_key}/{name}\": profile name has surrounding whitespace"
                ));
                continue;
            }
            let profile = match value.clone().try_into::<EqProfile>() {
                Ok(profile) => profile,
                Err(err) => {
                    warnings.push(format!("Profiles: skipped \"{device_key}/{name}\": {err}"));
                    continue;
                }
            };
            if let Err(reason) = validate_profile_shape(&profile) {
                warnings.push(format!(
                    "Profiles: skipped \"{device_key}/{name}\": {reason}"
                ));
                continue;
            }
            loaded.insert(device_key, name.clone(), profile);
        }
    }

    (loaded, warnings)
}

/// Atomically write profiles to `path`, creating parent directories.
///
/// The content is written to a temporary file in the same directory, synced,
/// and renamed over the target. On failure the temporary file is removed and
/// any existing target is left untouched.
pub fn save_to_path(path: &Path, profiles: &EqProfiles) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let content = toml::to_string_pretty(profiles).map_err(io::Error::other)?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid profiles path"))?;
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(file_name);
    temp_name.push(format!(".tmp.{}", std::process::id()));
    let temp_path = parent.join(temp_name);

    let result = (|| -> io::Result<()> {
        let mut file = fs::File::create(&temp_path)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, path)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Mode;
    use crate::equalizer::ParametricKind;
    use tempfile::tempdir;

    fn band(freq: u16, gain: f64, q: f64, kind: ParametricKind) -> ParametricBand {
        ParametricBand {
            freq,
            gain,
            q,
            kind,
        }
    }

    fn info(bands: u8) -> EqualizerInfo {
        EqualizerInfo::new(bands, 0.0, 0.5, -12.0, 12.0).unwrap()
    }

    #[test]
    fn custom_profile_serializes_to_the_documented_toml_shape() {
        let mut profiles = EqProfiles::default();
        profiles.insert(
            "1038:12ad",
            "Bass".to_string(),
            EqProfile::Custom(vec![4.0, 2.0, 0.0]),
        );
        let text = toml::to_string_pretty(&profiles).unwrap();

        assert!(
            text.contains("[devices.\"1038:12ad\".profiles.Bass]"),
            "{text}"
        );
        assert!(text.contains("kind = \"custom\""), "{text}");
        assert!(text.contains("bands = ["), "{text}");
    }

    #[test]
    fn parametric_profile_roundtrips_with_device_limits() {
        let mut profiles = EqProfiles::default();
        profiles.insert(
            "1038:12ad",
            "Vocal".to_string(),
            EqProfile::Parametric(vec![band(250, -2.0, 1.0, ParametricKind::LowShelf)]),
        );
        let text = toml::to_string_pretty(&profiles).unwrap();
        let (parsed, warnings) = parse(&text);

        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(parsed, profiles);
    }

    #[test]
    fn profile_names_with_spaces_and_quotes_roundtrip() {
        let mut profiles = EqProfiles::default();
        for name in ["Bass Boost", "Rock \"n\" Roll", "Vocal [live]"] {
            profiles.insert(
                "1038:12ad",
                name.to_string(),
                EqProfile::Custom(vec![1.0, 2.0, 3.0]),
            );
        }
        let text = toml::to_string_pretty(&profiles).unwrap();
        assert!(
            text.contains("[devices.\"1038:12ad\".profiles.\"Bass Boost\"]"),
            "{text}"
        );
        let (parsed, warnings) = parse(&text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(parsed, profiles);
    }

    #[test]
    fn invalid_profile_names_are_skipped_with_warnings() {
        let content = r#"
[devices."1038:12ad".profiles." Bass"]
kind = "custom"
bands = [0.0, 0.0]

[devices."1038:12ad".profiles."Good"]
kind = "custom"
bands = [0.0, 0.0]
"#;
        let (profiles, warnings) = parse(content);

        assert_eq!(profiles.count_for("1038:12ad"), 1);
        assert!(profiles.get("1038:12ad", "Good").is_some());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].contains("surrounding whitespace"),
            "{warnings:?}"
        );
    }

    #[test]
    fn profiles_are_stored_separately_per_device() {
        let mut profiles = EqProfiles::default();
        profiles.insert(
            "1038:12ad",
            "Bass".to_string(),
            EqProfile::Custom(vec![4.0]),
        );
        profiles.insert(
            "f00b:a00c",
            "Bass".to_string(),
            EqProfile::Custom(vec![-2.0]),
        );

        assert_eq!(profiles.count_for("1038:12ad"), 1);
        assert_eq!(profiles.count_for("f00b:a00c"), 1);
        assert_eq!(profiles.count_for("unknown"), 0);
        assert_eq!(
            profiles.get("1038:12ad", "Bass"),
            Some(&EqProfile::Custom(vec![4.0]))
        );
        assert_eq!(
            profiles.get("f00b:a00c", "Bass"),
            Some(&EqProfile::Custom(vec![-2.0]))
        );
        assert_eq!(
            profiles.remove("1038:12ad", "Bass"),
            Some(EqProfile::Custom(vec![4.0]))
        );
        assert_eq!(profiles.count_for("1038:12ad"), 0);
        assert_eq!(profiles.count_for("f00b:a00c"), 1);
    }

    #[test]
    fn profile_name_validation_trims_and_rejects_bad_names() {
        assert_eq!(validate_profile_name("  Bass  "), Ok("Bass".to_string()));
        assert_eq!(validate_profile_name(&"x".repeat(32)), Ok("x".repeat(32)));
        assert!(validate_profile_name("").unwrap_err().contains("empty"));
        assert!(validate_profile_name("   ").unwrap_err().contains("empty"));
        assert!(
            validate_profile_name(&"x".repeat(33))
                .unwrap_err()
                .contains("32")
        );
        assert!(
            validate_profile_name("Bad\nName")
                .unwrap_err()
                .contains("control")
        );
        assert!(
            validate_profile_name("Bad\tName")
                .unwrap_err()
                .contains("control")
        );
    }

    #[test]
    fn validation_names_the_profile_and_reason() {
        let info = info(3);
        let wrong_length = EqProfile::Custom(vec![0.0, 0.0]);
        let error = validate_custom_profile("Bass", &wrong_length, &info).unwrap_err();
        assert!(error.contains("Profile \"Bass\""), "{error}");
        assert!(error.contains("needs 3 bands"), "{error}");

        let parametric_in_custom =
            EqProfile::Parametric(vec![band(1000, 0.0, 1.0, ParametricKind::Peaking)]);
        let error = validate_custom_profile("Vocal", &parametric_in_custom, &info).unwrap_err();
        assert!(error.contains("Profile \"Vocal\""), "{error}");
        assert!(error.contains("parametric"), "{error}");

        let out_of_range =
            EqProfile::Parametric(vec![band(1000, 20.0, 1.0, ParametricKind::Peaking)]);
        let error = validate_parametric_profile("Loud", &out_of_range, Some(&info)).unwrap_err();
        assert!(error.contains("Profile \"Loud\""), "{error}");
        assert!(error.contains("gain"), "{error}");

        let custom_in_parametric = EqProfile::Custom(vec![0.0, 0.0, 0.0]);
        let error =
            validate_parametric_profile("Bass", &custom_in_parametric, Some(&info)).unwrap_err();
        assert!(error.contains("saved as custom"), "{error}");
    }

    #[test]
    fn custom_validation_snaps_and_clamps_gains() {
        let info = info(3);
        let profile = EqProfile::Custom(vec![0.3, 20.0, -20.0]);
        let normalized = validate_custom_profile("Bass", &profile, &info).unwrap();
        assert_eq!(normalized, vec![0.5, 12.0, -12.0]);
    }

    #[test]
    fn load_missing_file_is_empty_without_warnings() {
        let dir = tempdir().unwrap();
        let (profiles, warnings) = load(&dir.path().join("missing.toml"));
        assert_eq!(profiles, EqProfiles::default());
        assert!(warnings.is_empty());
    }

    #[test]
    fn unparseable_file_is_empty_with_warning() {
        let (profiles, warnings) = parse("this is = [not toml");
        assert_eq!(profiles, EqProfiles::default());
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].contains("Could not parse profiles"),
            "{warnings:?}"
        );
    }

    #[test]
    fn invalid_profile_entries_are_skipped_without_discarding_valid_ones() {
        let content = r#"
[devices."1038:12ad".profiles.Bass]
kind = "custom"
bands = [4.0, 2.0]

[devices."1038:12ad".profiles.Broken]
kind = "custom"
bands = ["not", "numbers"]

[devices."1038:12ad".profiles.Empty]
kind = "custom"
bands = []

[devices."1038:12ad".profiles.BadQ]
kind = "parametric"
bands = [{ freq = 1000, gain = 0.0, q = 0.0, kind = "peaking" }]

[devices."1038:12ad".profiles.Vocal]
kind = "parametric"
bands = [{ freq = 250, gain = -2.0, q = 1.0, kind = "lowshelf" }]
"#;
        let (profiles, warnings) = parse(content);

        assert_eq!(profiles.count_for("1038:12ad"), 2);
        assert!(profiles.get("1038:12ad", "Bass").is_some());
        assert!(profiles.get("1038:12ad", "Vocal").is_some());
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        assert!(warnings.iter().any(|warning| warning.contains("Broken")));
        assert!(warnings.iter().any(|warning| warning.contains("Empty")));
        assert!(warnings.iter().any(|warning| warning.contains("BadQ")));
    }

    #[test]
    fn malformed_device_sections_are_skipped_with_warnings() {
        let content = r#"
devices = "nope"
"#;
        let (profiles, warnings) = parse(content);
        assert_eq!(profiles, EqProfiles::default());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("devices"), "{warnings:?}");

        let content = r#"
[devices."1038:12ad"]
profiles = 4
"#;
        let (profiles, warnings) = parse(content);
        assert_eq!(profiles, EqProfiles::default());
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].contains("profiles must be a table"),
            "{warnings:?}"
        );
    }

    #[test]
    fn save_and_load_roundtrip_creates_parent_directories() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("nested/config/profiles.toml");
        let mut profiles = EqProfiles::default();
        profiles.insert(
            "1038:12ad",
            "Bass".to_string(),
            EqProfile::Custom(vec![4.0, 2.0, 0.0]),
        );

        save_to_path(&path, &profiles).unwrap();
        let (loaded, warnings) = load(&path);

        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(loaded, profiles);
        assert!(path.exists());
        let entries: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().collect();
        assert_eq!(entries.len(), 1, "no temporary file should remain");
    }

    #[test]
    fn save_failure_leaves_existing_file_and_cleans_up_temp_file() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("profiles.toml");
        std::fs::create_dir(&target).unwrap();
        let profiles = EqProfiles::default();

        let error = save_to_path(&target, &profiles).unwrap_err();
        assert!(!error.to_string().is_empty());
        assert!(target.is_dir());
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(leftovers.len(), 1, "{leftovers:?}");
    }

    #[test]
    fn test_mode_uses_profiles_test_toml() {
        let dir = tempdir().unwrap();
        assert_eq!(
            crate::config::profiles_path_in(dir.path(), Mode::Normal),
            dir.path().join("profiles.toml")
        );
        assert_eq!(
            crate::config::profiles_path_in(dir.path(), Mode::Test),
            dir.path().join("profiles.test.toml")
        );
        assert!(crate::config::profiles_path(Mode::Normal).ends_with("profiles.toml"));
        assert!(crate::config::profiles_path(Mode::Test).ends_with("profiles.test.toml"));
    }
}
