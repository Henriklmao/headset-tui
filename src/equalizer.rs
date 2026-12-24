use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Equalizer metadata reported by HeadsetControl.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqualizerInfo {
    pub bands: u8,
    pub baseline: f64,
    pub step: f64,
    pub min: f64,
    pub max: f64,
}

impl EqualizerInfo {
    /// Build metadata after rejecting nonsensical values.
    pub fn new(bands: u8, baseline: f64, step: f64, min: f64, max: f64) -> Option<Self> {
        if bands == 0
            || !baseline.is_finite()
            || !step.is_finite()
            || !min.is_finite()
            || !max.is_finite()
            || step <= 0.0
            || min >= max
        {
            return None;
        }
        Some(Self {
            bands,
            baseline,
            step,
            min,
            max,
        })
    }

    /// Conservative metadata for devices whose status omits the equalizer
    /// object.
    pub fn fallback(bands: u8) -> Self {
        Self {
            bands: bands.max(1),
            baseline: 0.0,
            step: 1.0,
            min: -12.0,
            max: 12.0,
        }
    }

    /// Clamp a gain reading to the supported range; non-finite values fall
    /// back to the (clamped) baseline.
    pub fn clamp_gain(&self, gain: f64) -> f64 {
        if !gain.is_finite() {
            return self.baseline.clamp(self.min, self.max);
        }
        gain.clamp(self.min, self.max)
    }

    /// Clamp a gain and snap it to the nearest step relative to the baseline.
    pub fn snap_gain(&self, gain: f64) -> f64 {
        let clamped = self.clamp_gain(gain);
        let steps = ((clamped - self.baseline) / self.step).round();
        let snapped = self.baseline + steps * self.step;
        let snapped = snapped.clamp(self.min, self.max);
        // Strip binary floating point noise such as 0.30000000000000004
        // while keeping plenty of precision for dB values.
        let normalized = if snapped.is_finite() {
            (snapped * 1e9).round() / 1e9
        } else {
            snapped
        };
        let normalized = normalized.clamp(self.min, self.max);
        if normalized == 0.0 { 0.0 } else { normalized }
    }
}

/// Which equalizer configuration is currently active on the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EqualizerMode {
    Preset,
    Custom,
    Parametric,
}

impl EqualizerMode {
    /// UI label for the mode.
    pub fn label(self) -> &'static str {
        match self {
            Self::Preset => "Preset",
            Self::Custom => "Custom",
            Self::Parametric => "Parametric",
        }
    }
}

impl fmt::Display for EqualizerMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Preset => "preset",
            Self::Custom => "custom",
            Self::Parametric => "parametric",
        })
    }
}

impl FromStr for EqualizerMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "preset" => Ok(Self::Preset),
            "custom" => Ok(Self::Custom),
            "parametric" => Ok(Self::Parametric),
            _ => Err(format!(
                "unknown equalizer mode '{value}', expected preset, custom or parametric"
            )),
        }
    }
}

/// Filter shape for a parametric equalizer band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParametricKind {
    LowShelf,
    LowPass,
    Peaking,
    HighPass,
    HighShelf,
    Notch,
}

impl ParametricKind {
    /// Argument spelling accepted by `headsetcontrol --parametric-equalizer`.
    pub fn as_arg(self) -> &'static str {
        match self {
            Self::LowShelf => "lowshelf",
            Self::LowPass => "lowpass",
            Self::Peaking => "peaking",
            Self::HighPass => "highpass",
            Self::HighShelf => "highshelf",
            Self::Notch => "notch",
        }
    }

    /// Human-readable label for the UI.
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::LowShelf => "Low shelf",
            Self::LowPass => "Low pass",
            Self::Peaking => "Peaking",
            Self::HighPass => "High pass",
            Self::HighShelf => "High shelf",
            Self::Notch => "Notch",
        }
    }

    /// Cycle through all filter types in display order.
    pub fn next(self) -> Self {
        match self {
            Self::LowShelf => Self::LowPass,
            Self::LowPass => Self::Peaking,
            Self::Peaking => Self::HighPass,
            Self::HighPass => Self::HighShelf,
            Self::HighShelf => Self::Notch,
            Self::Notch => Self::LowShelf,
        }
    }

    /// Cycle through all filter types in reverse display order.
    pub fn previous(self) -> Self {
        match self {
            Self::LowShelf => Self::Notch,
            Self::LowPass => Self::LowShelf,
            Self::Peaking => Self::LowPass,
            Self::HighPass => Self::Peaking,
            Self::HighShelf => Self::HighPass,
            Self::Notch => Self::HighShelf,
        }
    }
}

impl fmt::Display for ParametricKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_arg())
    }
}

impl FromStr for ParametricKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "lowshelf" => Ok(Self::LowShelf),
            "lowpass" => Ok(Self::LowPass),
            "peaking" => Ok(Self::Peaking),
            "highpass" => Ok(Self::HighPass),
            "highshelf" => Ok(Self::HighShelf),
            "notch" => Ok(Self::Notch),
            _ => Err(format!(
                "unknown parametric filter type '{value}', expected lowshelf, lowpass, peaking, highpass, highshelf or notch"
            )),
        }
    }
}

/// One band of a parametric equalizer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParametricBand {
    pub freq: u16,
    pub gain: f64,
    pub q: f64,
    pub kind: ParametricKind,
}

fn json_f64(value: Option<&serde_json::Value>) -> Option<f64> {
    match value? {
        serde_json::Value::Number(number) => number.as_f64().filter(|value| value.is_finite()),
        serde_json::Value::String(text) => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite()),
        _ => None,
    }
}

fn json_bands(value: Option<&serde_json::Value>) -> Option<u8> {
    let value = json_f64(value)?;
    if value.fract() != 0.0 || value < 1.0 || value > f64::from(u8::MAX) {
        return None;
    }
    Some(value as u8)
}

/// Parse the `equalizer` metadata object. Missing or malformed fields
/// invalidate the metadata instead of rejecting the status document.
pub fn parse_equalizer_info(value: Option<&serde_json::Value>) -> Option<EqualizerInfo> {
    let object = value?.as_object()?;
    let bands = json_bands(object.get("bands"))?;
    let baseline = json_f64(object.get("baseline"))?;
    let step = json_f64(object.get("step"))?;
    let min = json_f64(object.get("min"))?;
    let max = json_f64(object.get("max"))?;
    EqualizerInfo::new(bands, baseline, step, min, max)
}

/// Parse `equalizer_presets` values in JSON object order. A malformed preset
/// entry yields an empty curve so preset names and curves stay index-aligned.
pub fn parse_equalizer_preset_curves(value: Option<&serde_json::Value>) -> Vec<Vec<f64>> {
    let Some(serde_json::Value::Object(presets)) = value else {
        return Vec::new();
    };

    presets
        .values()
        .map(|curve| match curve {
            serde_json::Value::Array(values) => {
                let parsed: Option<Vec<f64>> =
                    values.iter().map(|value| json_f64(Some(value))).collect();
                parsed.unwrap_or_default()
            }
            _ => Vec::new(),
        })
        .collect()
}

fn format_number(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        value.to_string()
    }
}

/// Format comma-separated equalizer gains for `headsetcontrol -e`.
pub fn equalizer_arg(values: &[f64]) -> String {
    values
        .iter()
        .map(|value| format_number(*value))
        .collect::<Vec<_>>()
        .join(",")
}

/// Format parametric bands for `headsetcontrol --parametric-equalizer`.
pub fn parametric_arg(bands: &[ParametricBand]) -> String {
    bands
        .iter()
        .map(|band| {
            format!(
                "{},{},{},{}",
                band.freq,
                format_number(band.gain),
                format_number(band.q),
                band.kind.as_arg()
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Validate and normalize a custom equalizer curve against device metadata.
pub fn validate_equalizer_curve(values: &[f64], info: &EqualizerInfo) -> Result<Vec<f64>, String> {
    if values.iter().any(|value| !value.is_finite()) {
        return Err("Equalizer gains must be finite numbers".to_string());
    }
    if values.len() != info.bands as usize {
        return Err(format!(
            "Equalizer needs {} bands, got {}",
            info.bands,
            values.len()
        ));
    }
    Ok(values.iter().map(|value| info.snap_gain(*value)).collect())
}

/// Validate a parametric equalizer band list before invoking HeadsetControl.
pub fn validate_parametric_bands(
    bands: &[ParametricBand],
    info: Option<&EqualizerInfo>,
) -> Result<(), String> {
    if bands.is_empty() {
        return Err("Parametric equalizer needs at least one band".to_string());
    }
    if bands.len() > 16 {
        return Err(format!(
            "Parametric equalizer supports at most 16 bands, got {}",
            bands.len()
        ));
    }

    let (min, max) = info.map_or((-12.0, 12.0), |info| (info.min, info.max));
    for (index, band) in bands.iter().enumerate() {
        let number = index + 1;
        if !band.gain.is_finite() {
            return Err(format!("Band {number}: gain must be a finite number"));
        }
        if band.gain < min || band.gain > max {
            return Err(format!(
                "Band {number}: gain must be between {min} and {max} dB"
            ));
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

/// Validate a single parametric band.
#[allow(dead_code)]
pub fn validate_parametric_band(
    band: &ParametricBand,
    info: Option<&EqualizerInfo>,
) -> Result<(), String> {
    validate_parametric_bands(std::slice::from_ref(band), info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(freq: u16, gain: f64, q: f64, kind: ParametricKind) -> ParametricBand {
        ParametricBand {
            freq,
            gain,
            q,
            kind,
        }
    }

    #[test]
    fn equalizer_info_new_rejects_invalid_metadata() {
        assert!(EqualizerInfo::new(10, 0.0, 0.5, -12.0, 12.0).is_some());
        assert!(EqualizerInfo::new(0, 0.0, 0.5, -12.0, 12.0).is_none());
        assert!(EqualizerInfo::new(10, f64::NAN, 0.5, -12.0, 12.0).is_none());
        assert!(EqualizerInfo::new(10, f64::INFINITY, 0.5, -12.0, 12.0).is_none());
        assert!(EqualizerInfo::new(10, 0.0, 0.0, -12.0, 12.0).is_none());
        assert!(EqualizerInfo::new(10, 0.0, -0.5, -12.0, 12.0).is_none());
        assert!(EqualizerInfo::new(10, 0.0, f64::NAN, -12.0, 12.0).is_none());
        assert!(EqualizerInfo::new(10, 0.0, 0.5, f64::NAN, 12.0).is_none());
        assert!(EqualizerInfo::new(10, 0.0, 0.5, -12.0, f64::INFINITY).is_none());
        assert!(EqualizerInfo::new(10, 0.0, 0.5, 12.0, 12.0).is_none());
        assert!(EqualizerInfo::new(10, 0.0, 0.5, 12.0, -12.0).is_none());
    }

    #[test]
    fn equalizer_info_fallback_uses_defaults() {
        assert_eq!(
            EqualizerInfo::fallback(10),
            EqualizerInfo {
                bands: 10,
                baseline: 0.0,
                step: 1.0,
                min: -12.0,
                max: 12.0,
            }
        );
        assert_eq!(EqualizerInfo::fallback(0).bands, 1);
    }

    #[test]
    fn clamp_gain_handles_bounds_and_non_finite_values() {
        let info = EqualizerInfo::new(5, 0.0, 0.5, -12.0, 12.0).unwrap();
        assert_eq!(info.clamp_gain(-20.0), -12.0);
        assert_eq!(info.clamp_gain(20.0), 12.0);
        assert_eq!(info.clamp_gain(3.5), 3.5);
        assert_eq!(info.clamp_gain(f64::NAN), 0.0);
        assert_eq!(info.clamp_gain(f64::INFINITY), 0.0);
        assert_eq!(info.clamp_gain(f64::NEG_INFINITY), 0.0);

        let shifted = EqualizerInfo::new(5, 20.0, 0.5, -12.0, 12.0).unwrap();
        assert_eq!(shifted.clamp_gain(f64::NAN), 12.0);
    }

    #[test]
    fn snap_gain_rounds_to_step_relative_to_baseline() {
        let info = EqualizerInfo::new(5, 0.0, 0.5, -12.0, 12.0).unwrap();
        assert_eq!(info.snap_gain(0.0), 0.0);
        assert_eq!(info.snap_gain(0.3), 0.5);
        assert_eq!(info.snap_gain(-0.3), -0.5);
        assert_eq!(info.snap_gain(0.2), 0.0);
        assert_eq!(info.snap_gain(-0.2), 0.0);
        assert_eq!(info.snap_gain(0.75), 1.0);
        assert_eq!(info.snap_gain(12.4), 12.0);
        assert_eq!(info.snap_gain(-20.0), -12.0);
        assert_eq!(info.snap_gain(f64::NAN), 0.0);
        assert_eq!(info.snap_gain(f64::INFINITY), 0.0);

        let shifted = EqualizerInfo::new(5, 1.0, 0.5, -12.0, 12.0).unwrap();
        assert_eq!(shifted.snap_gain(1.3), 1.5);
        assert_eq!(shifted.snap_gain(1.0), 1.0);

        let tenths = EqualizerInfo::new(5, 0.0, 0.1, -12.0, 12.0).unwrap();
        assert_eq!(tenths.snap_gain(0.30000000000000004), 0.3);

        let odd_bounds = EqualizerInfo::new(5, 0.0, 2.0, -5.0, 5.0).unwrap();
        assert_eq!(odd_bounds.snap_gain(5.0), 5.0);
        assert_eq!(odd_bounds.snap_gain(-5.0), -5.0);
    }

    #[test]
    fn parametric_kind_args_labels_and_cycle() {
        let kinds = [
            ParametricKind::LowShelf,
            ParametricKind::LowPass,
            ParametricKind::Peaking,
            ParametricKind::HighPass,
            ParametricKind::HighShelf,
            ParametricKind::Notch,
        ];
        let args = [
            "lowshelf",
            "lowpass",
            "peaking",
            "highpass",
            "highshelf",
            "notch",
        ];
        let labels = [
            "Low shelf",
            "Low pass",
            "Peaking",
            "High pass",
            "High shelf",
            "Notch",
        ];

        for (index, kind) in kinds.into_iter().enumerate() {
            assert_eq!(kind.as_arg(), args[index]);
            assert_eq!(kind.to_string(), args[index]);
            assert_eq!(kind.label(), labels[index]);
            assert_eq!(kind.next(), kinds[(index + 1) % kinds.len()]);
            assert_eq!(
                kind.previous(),
                kinds[(index + kinds.len() - 1) % kinds.len()]
            );
            assert_eq!(args[index].parse::<ParametricKind>().unwrap(), kind);
        }
        assert!("bogus".parse::<ParametricKind>().is_err());
        assert!("Peaking".parse::<ParametricKind>().is_err());
    }

    #[test]
    fn parametric_kind_serde_round_trip() {
        for kind in [
            ParametricKind::LowShelf,
            ParametricKind::LowPass,
            ParametricKind::Peaking,
            ParametricKind::HighPass,
            ParametricKind::HighShelf,
            ParametricKind::Notch,
        ] {
            let encoded = serde_json::to_string(&kind).unwrap();
            assert_eq!(encoded, format!("\"{}\"", kind.as_arg()));
            let decoded: ParametricKind = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, kind);
        }
        assert!(serde_json::from_str::<ParametricKind>("\"unknown\"").is_err());
    }

    #[test]
    fn parametric_band_serde_round_trip_json_and_toml() {
        let original = band(1000, 2.0, 1.5, ParametricKind::Peaking);
        let json = serde_json::to_string(&original).unwrap();
        assert_eq!(
            serde_json::from_str::<ParametricBand>(&json).unwrap(),
            original
        );
        let toml = toml::to_string(&original).unwrap();
        assert_eq!(toml::from_str::<ParametricBand>(&toml).unwrap(), original);
    }

    #[test]
    fn equalizer_mode_serde_display_and_parse() {
        for (mode, text, label) in [
            (EqualizerMode::Preset, "preset", "Preset"),
            (EqualizerMode::Custom, "custom", "Custom"),
            (EqualizerMode::Parametric, "parametric", "Parametric"),
        ] {
            assert_eq!(mode.to_string(), text);
            assert_eq!(mode.label(), label);
            assert_eq!(text.parse::<EqualizerMode>().unwrap(), mode);
            let encoded = serde_json::to_string(&mode).unwrap();
            assert_eq!(encoded, format!("\"{text}\""));
            let decoded: EqualizerMode = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, mode);
        }
        assert!("".parse::<EqualizerMode>().is_err());
        assert!("Preset".parse::<EqualizerMode>().is_err());
        assert!("other".parse::<EqualizerMode>().is_err());
        assert!(serde_json::from_str::<EqualizerMode>("\"other\"").is_err());
        #[derive(Deserialize)]
        struct ModeDoc {
            mode: EqualizerMode,
        }
        let doc: ModeDoc = toml::from_str("mode = \"custom\"").unwrap();
        assert_eq!(doc.mode, EqualizerMode::Custom);
    }

    #[test]
    fn parse_equalizer_info_reads_numbers_and_strings() {
        let value = serde_json::json!({
            "bands": 10,
            "baseline": 0,
            "step": 0.5,
            "min": -12,
            "max": 12
        });
        assert_eq!(
            parse_equalizer_info(Some(&value)),
            Some(EqualizerInfo {
                bands: 10,
                baseline: 0.0,
                step: 0.5,
                min: -12.0,
                max: 12.0,
            })
        );

        let strings = serde_json::json!({
            "bands": "10",
            "baseline": "0",
            "step": "0.5",
            "min": "-12",
            "max": "12"
        });
        assert_eq!(
            parse_equalizer_info(Some(&strings)),
            Some(EqualizerInfo {
                bands: 10,
                baseline: 0.0,
                step: 0.5,
                min: -12.0,
                max: 12.0,
            })
        );

        let integral = serde_json::json!({
            "bands": 10.0,
            "baseline": 0,
            "step": 1,
            "min": -12,
            "max": 12
        });
        assert_eq!(parse_equalizer_info(Some(&integral)).unwrap().bands, 10);
    }

    #[test]
    fn parse_equalizer_info_rejects_invalid_or_missing_fields() {
        let valid = serde_json::json!({
            "bands": 10,
            "baseline": 0,
            "step": 0.5,
            "min": -12,
            "max": 12
        });
        for field in ["bands", "baseline", "step", "min", "max"] {
            let mut missing = valid.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert_eq!(parse_equalizer_info(Some(&missing)), None, "{field}");
        }
        for (field, bad) in [
            ("bands", serde_json::json!(0)),
            ("bands", serde_json::json!(10.5)),
            ("bands", serde_json::json!("abc")),
            ("bands", serde_json::json!(true)),
            ("baseline", serde_json::json!("NaN")),
            ("baseline", serde_json::json!(null)),
            ("step", serde_json::json!(0)),
            ("step", serde_json::json!(-0.5)),
            ("step", serde_json::json!("inf")),
            ("min", serde_json::json!(12)),
            ("max", serde_json::json!(-12)),
            ("max", serde_json::json!("also bad")),
        ] {
            let mut mutated = valid.clone();
            mutated
                .as_object_mut()
                .unwrap()
                .insert(field.to_string(), bad);
            assert_eq!(parse_equalizer_info(Some(&mutated)), None, "{field}");
        }
        assert_eq!(parse_equalizer_info(None), None);
        assert_eq!(
            parse_equalizer_info(Some(&serde_json::json!([1, 2, 3]))),
            None
        );
        assert_eq!(
            parse_equalizer_info(Some(&serde_json::json!("equalizer"))),
            None
        );
    }

    #[test]
    fn parse_equalizer_preset_curves_reads_arrays_in_order() {
        let raw = r#"{
            "zebra": [1, -2, 0.5],
            "alpha": [0.0, 0.0],
            "middle": [4, "2.5", -1]
        }"#;
        let value: serde_json::Value = serde_json::from_str(raw).unwrap();
        assert_eq!(
            parse_equalizer_preset_curves(Some(&value)),
            vec![vec![1.0, -2.0, 0.5], vec![0.0, 0.0], vec![4.0, 2.5, -1.0],]
        );
    }

    #[test]
    fn parse_equalizer_preset_curves_tolerates_malformed_entries() {
        let raw = r#"{
            "flat": [0, 0, 0],
            "bad shape": "nope",
            "missing": null,
            "mixed": [1, "bad", null, true, 2.5, "NaN"],
            "nested": [[1], 2],
            "empty": []
        }"#;
        let value: serde_json::Value = serde_json::from_str(raw).unwrap();
        assert_eq!(
            parse_equalizer_preset_curves(Some(&value)),
            vec![vec![0.0, 0.0, 0.0], vec![], vec![], vec![], vec![], vec![],]
        );

        assert_eq!(
            parse_equalizer_preset_curves(Some(&serde_json::json!(["flat"]))),
            Vec::<Vec<f64>>::new()
        );
        assert_eq!(
            parse_equalizer_preset_curves(Some(&serde_json::json!("bad"))),
            Vec::<Vec<f64>>::new()
        );
        assert_eq!(parse_equalizer_preset_curves(None), Vec::<Vec<f64>>::new());
    }

    #[test]
    fn equalizer_arg_formats_values_without_excess_zeros() {
        assert_eq!(equalizer_arg(&[]), "");
        assert_eq!(equalizer_arg(&[0.0]), "0");
        assert_eq!(equalizer_arg(&[-0.0]), "0");
        assert_eq!(equalizer_arg(&[0.5]), "0.5");
        assert_eq!(equalizer_arg(&[-0.5]), "-0.5");
        assert_eq!(equalizer_arg(&[-2.0]), "-2");
        assert_eq!(
            equalizer_arg(&[0.0, 2.0, 4.0, 2.0, 0.0, -2.0]),
            "0,2,4,2,0,-2"
        );
        assert_eq!(equalizer_arg(&[1.25, -3.75]), "1.25,-3.75");
    }

    #[test]
    fn parametric_arg_formats_bands() {
        assert_eq!(parametric_arg(&[]), "");
        assert_eq!(
            parametric_arg(&[
                band(1000, 2.0, 1.0, ParametricKind::Peaking),
                band(100, 0.0, 1.0, ParametricKind::LowShelf),
            ]),
            "1000,2,1,peaking;100,0,1,lowshelf"
        );
        assert_eq!(
            parametric_arg(&[
                band(80, 6.5, 0.75, ParametricKind::LowShelf),
                band(20_000, -2.0, 4.0, ParametricKind::HighShelf),
                band(4000, 0.0, 20.0, ParametricKind::Notch),
            ]),
            "80,6.5,0.75,lowshelf;20000,-2,4,highshelf;4000,0,20,notch"
        );
    }

    #[test]
    fn validate_equalizer_curve_checks_length_and_finiteness() {
        let info = EqualizerInfo::new(3, 0.0, 0.5, -12.0, 12.0).unwrap();
        assert_eq!(
            validate_equalizer_curve(&[0.3, 20.0, -20.0], &info),
            Ok(vec![0.5, 12.0, -12.0])
        );
        let nan_error = validate_equalizer_curve(&[0.0, f64::NAN, 0.0], &info).unwrap_err();
        assert!(nan_error.contains("finite"));
        let inf_error = validate_equalizer_curve(&[f64::INFINITY, 0.0, 0.0], &info).unwrap_err();
        assert!(inf_error.contains("finite"));
        let length_error = validate_equalizer_curve(&[0.0, 0.0], &info).unwrap_err();
        assert!(length_error.contains('3'));
        assert!(length_error.contains("2"));
    }

    #[test]
    fn validate_parametric_bands_accepts_valid_bands_and_boundaries() {
        let fallback = [
            band(20, -12.0, 0.1, ParametricKind::LowShelf),
            band(1000, 12.0, 20.0, ParametricKind::Peaking),
            band(20_000, 0.0, 1.0, ParametricKind::Notch),
        ];
        assert_eq!(validate_parametric_bands(&fallback, None), Ok(()));

        let info = EqualizerInfo::new(10, 0.0, 0.5, -6.0, 6.0).unwrap();
        // Hardware validation accepts finite values anywhere in min..max,
        // including gains that are not aligned to the device step.
        let unsnapped = [
            band(1000, 1.23, 1.5, ParametricKind::Peaking),
            band(5000, -0.37, 0.33, ParametricKind::HighShelf),
        ];
        assert_eq!(validate_parametric_bands(&unsnapped, Some(&info)), Ok(()));
        let band = band(1000, 6.0, 2.0, ParametricKind::Peaking);
        assert_eq!(
            validate_parametric_bands(std::slice::from_ref(&band), Some(&info)),
            Ok(())
        );
        assert_eq!(validate_parametric_band(&band, Some(&info)), Ok(()));

        let sixteen = vec![band; 16];
        assert_eq!(validate_parametric_bands(&sixteen, Some(&info)), Ok(()));
    }

    #[test]
    fn validate_parametric_bands_rejects_count_and_field_errors() {
        assert!(validate_parametric_bands(&[], None).is_err());

        let too_many = vec![band(1000, 0.0, 1.0, ParametricKind::Peaking); 17];
        let count_error = validate_parametric_bands(&too_many, None).unwrap_err();
        assert!(count_error.contains("16"));

        let low_gain = band(1000, -12.5, 1.0, ParametricKind::Peaking);
        assert!(validate_parametric_bands(&[low_gain], None).is_err());
        let high_gain = band(1000, 12.5, 1.0, ParametricKind::Peaking);
        assert!(validate_parametric_bands(&[high_gain], None).is_err());
        let nan_gain = band(1000, f64::NAN, 1.0, ParametricKind::Peaking);
        assert!(
            validate_parametric_bands(&[nan_gain], None)
                .unwrap_err()
                .contains("finite")
        );
        let inf_gain = band(1000, f64::INFINITY, 1.0, ParametricKind::Peaking);
        assert!(validate_parametric_bands(&[inf_gain], None).is_err());

        let info = EqualizerInfo::new(10, 0.0, 0.5, -6.0, 6.0).unwrap();
        assert!(
            validate_parametric_bands(
                &[band(1000, 6.5, 1.0, ParametricKind::Peaking)],
                Some(&info)
            )
            .is_err()
        );
        assert!(
            validate_parametric_bands(
                &[band(1000, 0.0, 1.0, ParametricKind::Peaking)],
                Some(&info)
            )
            .is_ok()
        );

        for freq in [0, 19, 20_001, u16::MAX] {
            let bad = band(freq, 0.0, 1.0, ParametricKind::Peaking);
            let error = validate_parametric_bands(&[bad], None).unwrap_err();
            assert!(error.contains("frequency"), "{freq}: {error}");
        }

        for q in [0.0, -1.0, f64::NAN, f64::INFINITY, 20.1] {
            let bad = band(1000, 0.0, q, ParametricKind::Peaking);
            let error = validate_parametric_bands(&[bad], None).unwrap_err();
            assert!(error.contains("Q"), "{q}: {error}");
        }

        let second_bad = [
            band(1000, 0.0, 1.0, ParametricKind::Peaking),
            band(1000, 0.0, 0.0, ParametricKind::Peaking),
        ];
        let error = validate_parametric_bands(&second_bad, None).unwrap_err();
        assert!(error.contains("Band 2"), "{error}");
    }
}
