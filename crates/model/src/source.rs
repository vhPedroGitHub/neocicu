//! Structural descriptions of sources, signals and stimuli.
//!
//! A [`SourceSpec`] records what a source is (voltage/current, role) and the
//! shape of its stimulus ([`Waveform`]). File-driven sources carry a
//! [`FileSourceRef`] that names a file asset and its provenance. This module
//! does **not** evaluate a waveform, read a file, interpolate samples, generate
//! noise, or claim that any described source has been simulated. Those are
//! responsibilities of later consumers. No numeric defaults are supplied here:
//! every value is provided by the caller and checked structurally.

use serde::{Deserialize, Serialize};

use crate::error::ValidationError;
use crate::library::validate_non_empty;

/// Electrical quantity produced by a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SourceQuantity {
    /// A voltage source.
    Voltage,
    /// A current source.
    Current,
    /// Unknown quantity from a newer catalog. Structurally invalid here.
    #[default]
    #[serde(other)]
    Unspecified,
}

impl SourceQuantity {
    /// Stable serde name of this quantity.
    pub fn serde_name(self) -> &'static str {
        match self {
            Self::Voltage => "voltage",
            Self::Current => "current",
            Self::Unspecified => "unspecified",
        }
    }
}

/// Application role of a source in a design.
///
/// Roles are browsing metadata, not electrical behavior. A rail, battery or
/// solar source still declares its electrical quantity and waveform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SourceRole {
    /// A standalone signal or stimulus source.
    #[default]
    Independent,
    /// A supply rail.
    Rail,
    /// A battery source.
    Battery,
    /// A solar / photovoltaic source.
    Solar,
    /// An unclassified role, including unknown roles from newer catalogs.
    #[serde(other)]
    Other,
}

/// Stable terminal order for a two-terminal source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SourcePolarity {
    /// Positive terminal is `p`; negative terminal is `n`.
    #[default]
    Pn,
    /// Positive terminal is `n`; negative terminal is `p`.
    Np,
}

impl SourcePolarity {
    /// Stable serde name of this terminal ordering.
    pub fn serde_name(self) -> &'static str {
        match self {
            Self::Pn => "pn",
            Self::Np => "np",
        }
    }
}

impl SourceRole {
    /// Stable serde name of this role.
    pub fn serde_name(self) -> &'static str {
        match self {
            Self::Independent => "independent",
            Self::Rail => "rail",
            Self::Battery => "battery",
            Self::Solar => "solar",
            Self::Other => "other",
        }
    }
}

/// Constant level, in volts or amperes according to [`SourceQuantity`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DcWaveform {
    /// Constant level supplied by the source.
    pub level: f64,
}

impl DcWaveform {
    /// Create a DC waveform descriptor.
    pub fn new(level: f64) -> Self {
        Self { level }
    }

    fn validate(&self, prefix: &str) -> Result<(), ValidationError> {
        validate_finite(self.level, format!("{prefix}.level"))
    }
}

/// Sinusoidal phasor description for AC analysis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AcWaveform {
    /// Peak amplitude, in volts or amperes.
    pub amplitude: f64,
    /// Frequency in hertz.
    pub frequency_hz: f64,
    /// Phase in radians.
    pub phase_rad: f64,
}

impl AcWaveform {
    /// Create an AC waveform descriptor.
    pub fn new(amplitude: f64, frequency_hz: f64, phase_rad: f64) -> Self {
        Self {
            amplitude,
            frequency_hz,
            phase_rad,
        }
    }

    fn validate(&self, prefix: &str) -> Result<(), ValidationError> {
        validate_finite(self.amplitude, format!("{prefix}.amplitude"))?;
        validate_non_negative(self.amplitude, format!("{prefix}.amplitude"))?;
        validate_finite(self.frequency_hz, format!("{prefix}.frequency_hz"))?;
        validate_non_negative(self.frequency_hz, format!("{prefix}.frequency_hz"))?;
        validate_finite(self.phase_rad, format!("{prefix}.phase_rad"))
    }
}

/// Time-domain sine with a DC offset.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SineWaveform {
    /// Peak amplitude, in volts or amperes.
    pub amplitude: f64,
    /// Frequency in hertz.
    pub frequency_hz: f64,
    /// Phase in radians.
    pub phase_rad: f64,
    /// DC offset, in volts or amperes.
    pub offset: f64,
}

impl SineWaveform {
    /// Create a sine waveform descriptor.
    pub fn new(amplitude: f64, frequency_hz: f64, phase_rad: f64, offset: f64) -> Self {
        Self {
            amplitude,
            frequency_hz,
            phase_rad,
            offset,
        }
    }

    fn validate(&self, prefix: &str) -> Result<(), ValidationError> {
        validate_finite(self.amplitude, format!("{prefix}.amplitude"))?;
        validate_non_negative(self.amplitude, format!("{prefix}.amplitude"))?;
        validate_finite(self.frequency_hz, format!("{prefix}.frequency_hz"))?;
        validate_non_negative(self.frequency_hz, format!("{prefix}.frequency_hz"))?;
        validate_finite(self.phase_rad, format!("{prefix}.phase_rad"))?;
        validate_finite(self.offset, format!("{prefix}.offset"))
    }
}

/// Rectangular pulse described by explicit timing fields.
///
/// Field names carry their units so no caller has to guess a time scale. The
/// descriptor does not define edge shapes or how a simulator samples them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PulseWaveform {
    /// Level before the first pulse, in volts or amperes.
    pub initial: f64,
    /// Level during the pulse, in volts or amperes.
    pub pulsed: f64,
    /// Delay before the first edge, in seconds.
    pub delay_s: f64,
    /// Rising edge duration in seconds.
    pub rise_s: f64,
    /// Falling edge duration in seconds.
    pub fall_s: f64,
    /// Pulse width in seconds.
    pub width_s: f64,
    /// Repetition period in seconds.
    pub period_s: f64,
}

impl PulseWaveform {
    fn validate(&self, prefix: &str) -> Result<(), ValidationError> {
        validate_finite(self.initial, format!("{prefix}.initial"))?;
        validate_finite(self.pulsed, format!("{prefix}.pulsed"))?;
        validate_finite(self.delay_s, format!("{prefix}.delay_s"))?;
        validate_finite(self.rise_s, format!("{prefix}.rise_s"))?;
        validate_finite(self.fall_s, format!("{prefix}.fall_s"))?;
        validate_finite(self.width_s, format!("{prefix}.width_s"))?;
        validate_finite(self.period_s, format!("{prefix}.period_s"))?;
        validate_non_negative(self.delay_s, format!("{prefix}.delay_s"))?;
        validate_non_negative(self.rise_s, format!("{prefix}.rise_s"))?;
        validate_non_negative(self.fall_s, format!("{prefix}.fall_s"))?;
        validate_positive(self.width_s, format!("{prefix}.width_s"))?;
        validate_positive(self.period_s, format!("{prefix}.period_s"))?;
        if self.width_s < self.rise_s {
            return Err(ValidationError::InvalidField {
                field: format!("{prefix}.width_s"),
                reason: "pulse width must include the rising ramp".into(),
            });
        }
        // Subtract only after establishing width <= period: unlike width +
        // fall, this comparison cannot overflow for finite non-negative values.
        if self.width_s > self.period_s || self.fall_s > self.period_s - self.width_s {
            return Err(ValidationError::InvalidField {
                field: format!("{prefix}.fall_s"),
                reason: "pulse fall must end no later than the period".into(),
            });
        }
        Ok(())
    }
}

/// One ordered breakpoint of a piecewise-linear waveform.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PwlPoint {
    /// Time in seconds.
    pub time_s: f64,
    /// Value in volts or amperes.
    pub value: f64,
}

impl PwlPoint {
    /// Create a piecewise-linear breakpoint.
    pub fn new(time_s: f64, value: f64) -> Self {
        Self { time_s, value }
    }
}

/// Piecewise-linear waveform stored as ordered breakpoints.
///
/// Equal consecutive times may represent a step. Interpolation and event
/// handling are left to consumers; this crate only checks the descriptor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PwlWaveform {
    /// Breakpoints in non-decreasing time order.
    pub points: Vec<PwlPoint>,
}

impl PwlWaveform {
    /// Create a piecewise-linear waveform from breakpoints.
    pub fn new(points: Vec<PwlPoint>) -> Self {
        Self { points }
    }

    fn validate(&self, prefix: &str) -> Result<(), ValidationError> {
        if self.points.is_empty() {
            return Err(ValidationError::EmptyField {
                field: format!("{prefix}.points"),
            });
        }
        let mut previous = None;
        for (index, point) in self.points.iter().enumerate() {
            validate_finite(point.time_s, format!("{prefix}.points[{index}].time_s"))?;
            validate_finite(point.value, format!("{prefix}.points[{index}].value"))?;
            if let Some(prev_time) = previous {
                if point.time_s < prev_time {
                    return Err(ValidationError::InvalidField {
                        field: format!("{prefix}.points[{index}].time_s"),
                        reason: "piecewise-linear times must be non-decreasing".into(),
                    });
                }
            }
            previous = Some(point.time_s);
        }
        Ok(())
    }
}

/// Noise distribution label. No samples are generated here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum NoiseKind {
    /// Uniformly distributed noise.
    Uniform,
    /// Gaussian / normal noise.
    Gaussian,
    /// Unknown distribution, including newer catalog values.
    #[default]
    #[serde(other)]
    Other,
}

impl NoiseKind {
    /// Stable serde name of this distribution.
    pub fn serde_name(self) -> &'static str {
        match self {
            Self::Uniform => "uniform",
            Self::Gaussian => "gaussian",
            Self::Other => "other",
        }
    }
}

/// Structural noise description with a seed for reproducible future consumers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NoiseWaveform {
    /// Distribution label. Named `distribution` to avoid colliding with the
    /// `kind` tag on [`Waveform`].
    pub distribution: NoiseKind,
    /// Nonnegative amplitude descriptor, in volts or amperes.
    pub amplitude: f64,
    /// Seed a consumer can use to reproduce generated samples.
    pub seed: u64,
}

impl NoiseWaveform {
    /// Create a noise waveform descriptor.
    pub fn new(distribution: NoiseKind, amplitude: f64, seed: u64) -> Self {
        Self {
            distribution,
            amplitude,
            seed,
        }
    }

    fn validate(&self, prefix: &str) -> Result<(), ValidationError> {
        validate_finite(self.amplitude, format!("{prefix}.amplitude"))?;
        validate_non_negative(self.amplitude, format!("{prefix}.amplitude"))
    }
}

/// Provenance of a waveform file asset.
///
/// The reference names an asset in a catalog; it never opens or parses a file.
/// `version` is an exact release label, matching the versioning model used by
/// [`crate::library::Bundle`] and the persistence catalog.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileSourceRef {
    /// Stable file asset name.
    pub name: String,
    /// Optional catalog namespace / library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// File format label, for example `csv` or `wav`.
    pub format: String,
    /// Exact catalog release label for this file.
    pub version: String,
    /// Optional SHA-256 digest of the exact file contents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

impl FileSourceRef {
    /// Reference a file asset by name, format, and exact release label.
    pub fn new(
        name: impl Into<String>,
        format: impl Into<String>,
        version: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            library: None,
            format: format.into(),
            version: version.into(),
            sha256: None,
        }
    }

    /// Builder: set the catalog namespace / library.
    pub fn with_library(mut self, library: impl Into<String>) -> Self {
        self.library = Some(library.into());
        self
    }

    /// Builder: pin the exact file contents by SHA-256 digest.
    pub fn with_sha256(mut self, digest: impl Into<String>) -> Self {
        self.sha256 = Some(digest.into());
        self
    }

    /// Structural validation. No file is opened or resolved here.
    ///
    /// # Errors
    /// [`ValidationError::EmptyField`] for blank required fields, or
    /// [`ValidationError::InvalidField`] for a malformed SHA-256 digest.
    pub fn validate(&self, prefix: &str) -> Result<(), ValidationError> {
        validate_non_empty(prefix, "name", &self.name)?;
        validate_non_empty(prefix, "format", &self.format)?;
        validate_non_empty(prefix, "version", &self.version)?;
        if let Some(library) = &self.library {
            validate_non_empty(prefix, "library", library)?;
        }
        if let Some(digest) = &self.sha256 {
            let valid = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
            if !valid {
                return Err(ValidationError::InvalidField {
                    field: format!("{prefix}.sha256"),
                    reason: "expected 64 hexadecimal characters".into(),
                });
            }
        }
        Ok(())
    }
}

/// Waveform-driven stimulus from a named file asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileDrivenWaveform {
    /// File asset and provenance.
    pub file: FileSourceRef,
}

impl FileDrivenWaveform {
    /// Create a file-driven waveform descriptor.
    pub fn new(file: FileSourceRef) -> Self {
        Self { file }
    }

    fn validate(&self, prefix: &str) -> Result<(), ValidationError> {
        self.file.validate(&format!("{prefix}.file"))
    }
}

/// Shape of a source stimulus.
///
/// Serde uses an internally tagged `kind` field. Unknown kinds read as
/// [`Waveform::Unknown`] so newer catalogs remain loadable; validation rejects
/// that placeholder rather than pretending to understand it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Waveform {
    /// Constant DC level.
    Dc(DcWaveform),
    /// Sinusoidal phasor for AC analysis.
    Ac(AcWaveform),
    /// Time-domain sine with offset.
    Sine(SineWaveform),
    /// Rectangular pulse train.
    Pulse(PulseWaveform),
    /// Ordered piecewise-linear breakpoints.
    Pwl(PwlWaveform),
    /// Noise descriptor with a deterministic seed.
    Noise(NoiseWaveform),
    /// Samples supplied by a named file asset.
    FileDriven(FileDrivenWaveform),
    /// Unknown waveform from a newer catalog.
    #[serde(other)]
    Unknown,
}

impl Waveform {
    /// Stable serde name of this waveform shape.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Dc(_) => "dc",
            Self::Ac(_) => "ac",
            Self::Sine(_) => "sine",
            Self::Pulse(_) => "pulse",
            Self::Pwl(_) => "pwl",
            Self::Noise(_) => "noise",
            Self::FileDriven(_) => "file_driven",
            Self::Unknown => "unknown",
        }
    }

    /// Structural validation of the waveform descriptor.
    ///
    /// # Errors
    /// Returns the first [`ValidationError`] found in the descriptor.
    pub fn validate(&self, prefix: &str) -> Result<(), ValidationError> {
        match self {
            Self::Dc(wave) => wave.validate(&format!("{prefix}.dc")),
            Self::Ac(wave) => wave.validate(&format!("{prefix}.ac")),
            Self::Sine(wave) => wave.validate(&format!("{prefix}.sine")),
            Self::Pulse(wave) => wave.validate(&format!("{prefix}.pulse")),
            Self::Pwl(wave) => wave.validate(&format!("{prefix}.pwl")),
            Self::Noise(wave) => wave.validate(&format!("{prefix}.noise")),
            Self::FileDriven(wave) => wave.validate(&format!("{prefix}.file_driven")),
            Self::Unknown => Err(ValidationError::InvalidField {
                field: prefix.to_string(),
                reason: "unknown waveform kind".into(),
            }),
        }
    }

    /// Metadata terms contributed to [`crate::library::Bundle::search_text`].
    pub fn search_terms(&self) -> Vec<String> {
        let mut terms = vec![self.kind_name().to_string()];
        if let Self::Noise(wave) = self {
            terms.push(wave.distribution.serde_name().to_string());
        }
        if let Self::FileDriven(wave) = self {
            push_file_terms(&mut terms, &wave.file);
        }
        terms
    }
}

/// Structural description carried by a source [`crate::library::Bundle`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceSpec {
    /// Electrical quantity produced by the source.
    pub quantity: SourceQuantity,
    /// Application role of the source.
    pub role: SourceRole,
    /// Stable positive/negative terminal ordering.
    #[serde(default)]
    pub polarity: SourcePolarity,
    /// Shape of the stimulus.
    pub waveform: Waveform,
}

impl SourceSpec {
    /// Create a source description.
    pub fn new(quantity: SourceQuantity, role: SourceRole, waveform: Waveform) -> Self {
        Self {
            quantity,
            role,
            polarity: SourcePolarity::default(),
            waveform,
        }
    }

    /// Builder: set the stable terminal ordering.
    pub fn with_polarity(mut self, polarity: SourcePolarity) -> Self {
        self.polarity = polarity;
        self
    }

    /// Structural validation of quantity, role, and waveform.
    ///
    /// # Errors
    /// Returns an error for an unknown quantity or an invalid waveform
    /// descriptor. Nothing is resolved or evaluated.
    pub fn validate(&self, prefix: &str) -> Result<(), ValidationError> {
        if self.quantity == SourceQuantity::Unspecified {
            return Err(ValidationError::InvalidField {
                field: format!("{prefix}.quantity"),
                reason: "source quantity is not recognized".into(),
            });
        }
        self.waveform.validate(&format!("{prefix}.waveform"))
    }

    /// Metadata terms contributed to [`crate::library::Bundle::search_text`].
    pub fn search_terms(&self) -> Vec<String> {
        let mut terms = vec![
            self.quantity.serde_name().to_string(),
            self.role.serde_name().to_string(),
            self.polarity.serde_name().to_string(),
        ];
        terms.extend(self.waveform.search_terms());
        terms
    }
}

fn push_file_terms(terms: &mut Vec<String>, file: &FileSourceRef) {
    terms.push(file.name.clone());
    terms.push(file.format.clone());
    terms.push(file.version.clone());
    if let Some(library) = &file.library {
        terms.push(library.clone());
    }
}

fn validate_finite(value: f64, field: impl Into<String>) -> Result<(), ValidationError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(ValidationError::NonFiniteNumber {
            field: field.into(),
        })
    }
}

fn validate_non_negative(value: f64, field: impl Into<String>) -> Result<(), ValidationError> {
    if value >= 0.0 {
        Ok(())
    } else {
        Err(ValidationError::InvalidField {
            field: field.into(),
            reason: "value must not be negative".into(),
        })
    }
}

fn validate_positive(value: f64, field: impl Into<String>) -> Result<(), ValidationError> {
    if value > 0.0 {
        Ok(())
    } else {
        Err(ValidationError::InvalidField {
            field: field.into(),
            reason: "value must be positive".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_kind_and_signal_serde_names_are_stable() {
        assert_eq!(SourceQuantity::Voltage.serde_name(), "voltage");
        assert_eq!(SourceRole::Rail.serde_name(), "rail");
        assert_eq!(NoiseKind::Gaussian.serde_name(), "gaussian");
        assert_eq!(Waveform::Pwl(PwlWaveform::new(vec![])).kind_name(), "pwl");
        assert_eq!(
            serde_json::to_string(&Waveform::Dc(DcWaveform::new(1.5))).unwrap(),
            r#"{"kind":"dc","level":1.5}"#
        );
        let unknown: Waveform = serde_json::from_str(r#"{"kind":"future_wave"}"#).unwrap();
        assert_eq!(unknown, Waveform::Unknown);
        assert!(unknown.validate("source.waveform").is_err());
    }

    #[test]
    fn pwl_validation_uses_independent_order_oracle() {
        let valid = PwlWaveform::new(vec![
            PwlPoint::new(0.0, 1.0),
            PwlPoint::new(1.0, 1.0),
            PwlPoint::new(1.0, 2.0),
            PwlPoint::new(2.0, 2.0),
        ]);
        assert!(valid.validate("wave").is_ok());

        let reversed = PwlWaveform::new(vec![PwlPoint::new(2.0, 0.0), PwlPoint::new(1.0, 1.0)]);
        assert!(matches!(
            reversed.validate("wave"),
            Err(ValidationError::InvalidField { field, .. }) if field == "wave.points[1].time_s"
        ));

        let empty = PwlWaveform::new(vec![]);
        assert!(matches!(
            empty.validate("wave"),
            Err(ValidationError::EmptyField { field }) if field == "wave.points"
        ));
    }

    #[test]
    fn pulse_validation_rejects_non_finite_and_impossible_timing() {
        let mut pulse = PulseWaveform {
            initial: 0.0,
            pulsed: 1.0,
            delay_s: 0.0,
            rise_s: 0.0,
            fall_s: 0.0,
            width_s: 1.0,
            period_s: 2.0,
        };
        assert!(pulse.validate("wave").is_ok());

        pulse.period_s = 0.0;
        assert!(matches!(
            pulse.validate("wave"),
            Err(ValidationError::InvalidField { field, .. }) if field == "wave.period_s"
        ));

        pulse.period_s = f64::NAN;
        assert!(matches!(
            pulse.validate("wave"),
            Err(ValidationError::NonFiniteNumber { field }) if field == "wave.period_s"
        ));

        pulse.period_s = f64::MAX;
        pulse.width_s = f64::MAX;
        pulse.fall_s = f64::MAX;
        assert!(matches!(
            pulse.validate("wave"),
            Err(ValidationError::InvalidField { field, .. }) if field == "wave.fall_s"
        ));
    }

    #[test]
    fn file_provenance_uses_exact_digest_and_rejects_bad_input() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let file = FileSourceRef::new("drive.csv", "csv", "v3")
            .with_library("waveforms")
            .with_sha256(digest);
        assert!(file.validate("source.file").is_ok());

        let mut truncated = file.clone();
        truncated.sha256 = Some("0123".into());
        assert!(matches!(
            truncated.validate("source.file"),
            Err(ValidationError::InvalidField { field, .. }) if field == "source.file.sha256"
        ));

        let mut blank_format = file;
        blank_format.format = " ".into();
        assert!(matches!(
            blank_format.validate("source.file"),
            Err(ValidationError::EmptyField { field }) if field == "source.file.format"
        ));
    }

    #[test]
    fn source_validation_rejects_unknown_quantity() {
        let source = SourceSpec::new(
            SourceQuantity::Unspecified,
            SourceRole::Independent,
            Waveform::Dc(DcWaveform::new(1.0)),
        );
        assert!(matches!(
            source.validate("source"),
            Err(ValidationError::InvalidField { field, .. }) if field == "source.quantity"
        ));
    }

    #[test]
    fn ac_and_sine_magnitudes_and_frequencies_are_non_negative() {
        assert!(AcWaveform::new(0.0, 0.0, 0.0).validate("ac").is_ok());
        assert!(SineWaveform::new(0.0, 0.0, 0.0, -1.0)
            .validate("sine")
            .is_ok());
        assert!(matches!(
            AcWaveform::new(-1.0, 1.0, 0.0).validate("ac"),
            Err(ValidationError::InvalidField { field, .. }) if field == "ac.amplitude"
        ));
        assert!(matches!(
            SineWaveform::new(1.0, -1.0, 0.0, 0.0).validate("sine"),
            Err(ValidationError::InvalidField { field, .. }) if field == "sine.frequency_hz"
        ));
    }

    #[test]
    fn noise_magnitude_must_be_non_negative_but_seed_is_metadata() {
        assert!(NoiseWaveform::new(NoiseKind::Uniform, 0.0, u64::MAX)
            .validate("noise")
            .is_ok());
        assert!(matches!(
            NoiseWaveform::new(NoiseKind::Uniform, -0.1, 17).validate("noise"),
            Err(ValidationError::InvalidField { field, .. }) if field == "noise.amplitude"
        ));
    }
}
