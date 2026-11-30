//! Deterministic evaluation of explicit time-domain source descriptors.
//!
//! Time is expressed in seconds and values retain their signed volts/amperes.
//! This prepares an ideal-source value only; it does not perform transient
//! analysis or apply terminal polarity to a circuit.
use crate::source::{
    FileSourceRef, NoiseKind, NoiseWaveform, PulseWaveform, PwlPoint, SourceQuantity, SourceSpec,
    Waveform,
};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Evaluation failures, including invalid time and unsupported descriptors.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum EvaluationError {
    /// Time was negative or not finite.
    #[error("time must be finite and non-negative")]
    InvalidTime,
    /// The descriptor cannot be evaluated as a deterministic transient.
    #[error("waveform is not a supported deterministic transient source")]
    Unsupported,
    /// The computed result was not finite.
    #[error("evaluation overflowed")]
    Overflow,
    /// The exact file bytes did not match the declared digest.
    #[error("waveform file SHA-256 digest mismatch")]
    DigestMismatch,
    /// Caller-provided data is not a valid supported waveform CSV.
    #[error("invalid waveform CSV: {0}")]
    InvalidData(&'static str),
    /// Input exceeded a documented parser bound.
    #[error("waveform CSV exceeds parser limits")]
    LimitExceeded,
    /// Noise sampling interval was not finite and positive.
    #[error("noise sample interval must be finite and positive")]
    InvalidNoisePeriod,
}

/// Bounds for caller-provided waveform CSV.
pub const MAX_CSV_BYTES: usize = 1024 * 1024;
/// Maximum number of sample records accepted by the CSV parser.
pub const MAX_CSV_ROWS: usize = 65_536;

/// Finite prepared sample data in seconds and volts or amperes.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedWaveform {
    quantity: SourceQuantity,
    samples: Vec<PwlPoint>,
}

impl PreparedWaveform {
    /// Parse strict CSV bytes supplied by the caller. Header must be exactly
    /// `time_s,value_v` for voltage or `time_s,value_a` for current. No I/O is
    /// performed. If the reference pins a SHA-256 digest, the exact bytes
    /// must match the digest before they are parsed.
    pub fn from_csv(
        file: &FileSourceRef,
        quantity: SourceQuantity,
        bytes: &[u8],
    ) -> Result<Self, EvaluationError> {
        file.validate("waveform")
            .map_err(|_| EvaluationError::InvalidData("invalid file reference"))?;
        if file.format != "csv" || quantity == SourceQuantity::Unspecified {
            return Err(EvaluationError::InvalidData(
                "format or quantity is unsupported",
            ));
        }
        if bytes.len() > MAX_CSV_BYTES {
            return Err(EvaluationError::LimitExceeded);
        }
        if let Some(expected) = &file.sha256 {
            let actual = format!("{:x}", Sha256::digest(bytes));
            if !expected.eq_ignore_ascii_case(&actual) {
                return Err(EvaluationError::DigestMismatch);
            }
        }
        let text =
            std::str::from_utf8(bytes).map_err(|_| EvaluationError::InvalidData("not UTF-8"))?;
        let mut lines = text.lines();
        let value_header = match quantity {
            SourceQuantity::Voltage => "value_v",
            SourceQuantity::Current => "value_a",
            SourceQuantity::Unspecified => unreachable!(),
        };
        let expected_header = format!("time_s,{value_header}");
        if lines.next() != Some(expected_header.as_str()) {
            return Err(EvaluationError::InvalidData(
                "header must match time_s and quantity unit",
            ));
        }
        let mut samples = Vec::new();
        for line in lines {
            if samples.len() == MAX_CSV_ROWS {
                return Err(EvaluationError::LimitExceeded);
            }
            let Some((time, value)) = line.split_once(',') else {
                return Err(EvaluationError::InvalidData(
                    "each row must contain exactly two columns",
                ));
            };
            if value.contains(',') {
                return Err(EvaluationError::InvalidData(
                    "each row must contain exactly two columns",
                ));
            }
            let time_s = time
                .parse::<f64>()
                .map_err(|_| EvaluationError::InvalidData("invalid time"))?;
            let value = value
                .parse::<f64>()
                .map_err(|_| EvaluationError::InvalidData("invalid value"))?;
            if !time_s.is_finite() || !value.is_finite() {
                return Err(EvaluationError::InvalidData("samples must be finite"));
            }
            if samples
                .last()
                .is_some_and(|last: &PwlPoint| time_s < last.time_s)
            {
                return Err(EvaluationError::InvalidData(
                    "sample times must be non-decreasing",
                ));
            }
            samples.push(PwlPoint::new(time_s, value));
        }
        if samples.is_empty() {
            return Err(EvaluationError::InvalidData(
                "at least one sample is required",
            ));
        }
        Ok(Self { quantity, samples })
    }

    /// Quantity and units represented by this prepared data.
    pub fn quantity(&self) -> SourceQuantity {
        self.quantity
    }

    /// Ordered finite samples.
    pub fn samples(&self) -> &[PwlPoint] {
        &self.samples
    }

    /// Sample using linear interpolation and endpoint hold. At duplicate-time
    /// knots the last sample at that time wins.
    pub fn sample(&self, time_s: f64) -> Result<f64, EvaluationError> {
        if !time_s.is_finite() || time_s < 0.0 {
            return Err(EvaluationError::InvalidTime);
        }
        let value =
            pwl(&self.samples, time_s).ok_or(EvaluationError::InvalidData("empty samples"))?;
        if value.is_finite() {
            Ok(value)
        } else {
            Err(EvaluationError::Overflow)
        }
    }
}

/// Evaluate a DC, sine, pulse or PWL source at `time_s`.
///
/// Sine is `offset + amplitude*sin(2π f t + phase)`. PWL values hold their
/// first/last values outside the knot interval. At duplicate PWL times the
/// last value at that time wins; elsewhere interpolation is linear. Pulse
/// ramps are linear, begin at `delay_s`, and repeat at `period_s`; the high
/// interval is `[delay + rise, delay + width)`, then a fall ramp starts at
/// `delay + width`. A zero rise/fall is an instantaneous edge. Width includes
/// the rise, and width plus fall must fit in one period (checked without
/// overflowing).
pub fn evaluate(source: &SourceSpec, time_s: f64) -> Result<f64, EvaluationError> {
    if !time_s.is_finite() || time_s < 0.0 {
        return Err(EvaluationError::InvalidTime);
    }
    if source.validate("source").is_err() {
        return Err(EvaluationError::Unsupported);
    }
    let value = match &source.waveform {
        Waveform::Dc(w) => w.level,
        Waveform::Sine(w) => {
            w.offset
                + w.amplitude
                    * (std::f64::consts::TAU * w.frequency_hz * time_s + w.phase_rad).sin()
        }
        Waveform::Pulse(w) => pulse(w, time_s),
        Waveform::Pwl(w) => pwl(&w.points, time_s).ok_or(EvaluationError::Unsupported)?,
        _ => return Err(EvaluationError::Unsupported),
    };
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EvaluationError::Overflow)
    }
}

/// Evaluate a source, including seeded noise sampled on a caller-declared
/// fixed time grid. Uniform amplitude is the half-range; Gaussian amplitude
/// is the standard deviation. Repeated evaluation in one time bucket returns
/// the same sample, independent of call order.
pub fn evaluate_sampled(
    source: &SourceSpec,
    time_s: f64,
    noise_sample_period_s: f64,
) -> Result<f64, EvaluationError> {
    if !time_s.is_finite() || time_s < 0.0 {
        return Err(EvaluationError::InvalidTime);
    }
    if let Waveform::Noise(noise) = &source.waveform {
        if !noise_sample_period_s.is_finite() || noise_sample_period_s <= 0.0 {
            return Err(EvaluationError::InvalidNoisePeriod);
        }
        if source.validate("source").is_err() {
            return Err(EvaluationError::Unsupported);
        }
        let index = (time_s / noise_sample_period_s).floor();
        if !index.is_finite() || index >= u64::MAX as f64 {
            return Err(EvaluationError::Overflow);
        }
        sample_noise(*noise, index as u64)
    } else {
        evaluate(source, time_s)
    }
}

fn sample_noise(noise: NoiseWaveform, index: u64) -> Result<f64, EvaluationError> {
    let value = match noise.distribution {
        NoiseKind::Uniform => {
            (2.0 * uniform01(splitmix64(noise.seed ^ index)) - 1.0) * noise.amplitude
        }
        NoiseKind::Gaussian => {
            let first = uniform01(splitmix64(noise.seed ^ index.wrapping_mul(2)));
            let second = uniform01(splitmix64(
                noise.seed ^ index.wrapping_mul(2).wrapping_add(1),
            ));
            noise.amplitude * (-2.0 * first.ln()).sqrt() * (std::f64::consts::TAU * second).cos()
        }
        NoiseKind::Other => return Err(EvaluationError::Unsupported),
    };
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EvaluationError::Overflow)
    }
}

fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn uniform01(value: u64) -> f64 {
    // Midpoints of 2^53 buckets avoid both endpoints, needed by Box–Muller.
    ((value >> 11) as f64 + 0.5) / 9_007_199_254_740_992.0
}

fn pulse(w: &PulseWaveform, t: f64) -> f64 {
    if t < w.delay_s {
        return w.initial;
    }
    let elapsed = t - w.delay_s;
    let cycle = (elapsed / w.period_s).floor();
    if cycle >= 9_007_199_254_740_992.0 {
        return pulse_in_cycle(w, elapsed % w.period_s, 0.0);
    }
    let start = |index: f64| w.delay_s + index * w.period_s;
    let mut base = start(cycle);
    // Compare against reconstructed absolute times. Division and remainder
    // can place a timestamp computed as delay + cycle*period on the old cycle.
    if base > t {
        base = start(cycle - 1.0);
    } else if start(cycle + 1.0) <= t {
        base = start(cycle + 1.0);
    }
    pulse_in_cycle(w, t, base)
}

fn pulse_in_cycle(w: &PulseWaveform, t: f64, base: f64) -> f64 {
    let delta = w.pulsed - w.initial;
    if w.rise_s > 0.0 && t < base + w.rise_s {
        return w.initial + delta * ((t - base) / w.rise_s);
    }
    let fall_start = base + w.width_s;
    if t < fall_start {
        return w.pulsed;
    }
    if w.fall_s > 0.0 && t < base + (w.width_s + w.fall_s) {
        return w.pulsed - delta * ((t - fall_start) / w.fall_s);
    }
    w.initial
}

fn pwl(points: &[crate::source::PwlPoint], t: f64) -> Option<f64> {
    let first = points.first()?;
    if t < first.time_s {
        return Some(first.value);
    }
    let upper = points.partition_point(|p| p.time_s <= t);
    if upper == points.len() {
        return Some(points.last()?.value);
    }
    let left = points.get(upper.checked_sub(1)?)?;
    let right = &points[upper];
    if right.time_s == left.time_s {
        return Some(right.value);
    }
    Some(
        left.value
            + (right.value - left.value) * ((t - left.time_s) / (right.time_s - left.time_s)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{
        DcWaveform, FileSourceRef, PulseWaveform, PwlPoint, PwlWaveform, SineWaveform,
        SourcePolarity, SourceQuantity, SourceRole,
    };

    fn spec(w: Waveform) -> SourceSpec {
        SourceSpec::new(SourceQuantity::Current, SourceRole::Independent, w)
    }
    #[test]
    fn dc_sine_and_signed_current_are_evaluated() {
        assert_eq!(
            evaluate(&spec(Waveform::Dc(DcWaveform::new(-2.0))), 7.0),
            Ok(-2.0)
        );
        assert_eq!(
            evaluate(
                &spec(Waveform::Sine(SineWaveform::new(2.0, 0.25, 0.0, -1.0))),
                1.0
            ),
            Ok(1.0)
        );
    }
    #[test]
    fn pwl_knots_duplicate_steps_and_extrapolation_are_defined() {
        let w = Waveform::Pwl(PwlWaveform::new(vec![
            PwlPoint::new(1., 2.),
            PwlPoint::new(2., 4.),
            PwlPoint::new(2., 8.),
            PwlPoint::new(3., 10.),
        ]));
        let s = spec(w);
        assert_eq!(evaluate(&s, 0.), Ok(2.));
        assert_eq!(evaluate(&s, 1.), Ok(2.));
        assert_eq!(evaluate(&s, 1.5), Ok(3.));
        assert_eq!(evaluate(&s, 2.), Ok(8.));
        assert_eq!(evaluate(&s, 4.), Ok(10.));
    }
    #[test]
    fn invalid_time_and_overflow_are_rejected() {
        let s = spec(Waveform::Dc(DcWaveform::new(1.)));
        assert_eq!(evaluate(&s, f64::NAN), Err(EvaluationError::InvalidTime));
        let s = spec(Waveform::Sine(SineWaveform::new(1., f64::MAX, 0., 0.)));
        assert_eq!(evaluate(&s, 2.), Err(EvaluationError::Overflow));
    }
    #[test]
    fn pulse_delay_ramps_period_and_voltage_orientation_metadata() {
        let pulse = PulseWaveform {
            initial: -1.,
            pulsed: 3.,
            delay_s: 1.,
            rise_s: 1.,
            fall_s: 1.,
            width_s: 3.,
            period_s: 5.,
        };
        let mut s = spec(Waveform::Pulse(pulse));
        s.quantity = SourceQuantity::Voltage;
        s.polarity = SourcePolarity::Np;
        assert_eq!(evaluate(&s, 0.5), Ok(-1.));
        assert_eq!(evaluate(&s, 1.), Ok(-1.));
        assert_eq!(evaluate(&s, 1.5), Ok(1.));
        assert_eq!(evaluate(&s, 2.), Ok(3.));
        assert_eq!(evaluate(&s, 4.), Ok(3.));
        assert_eq!(evaluate(&s, 5.), Ok(-1.));
        assert_eq!(evaluate(&s, 6.), Ok(-1.));
    }

    #[test]
    fn pulse_exact_edges_and_zero_ramps_are_defined() {
        let pulse = PulseWaveform {
            initial: 0.,
            pulsed: 10.,
            delay_s: 2.,
            rise_s: 1.,
            fall_s: 1.,
            width_s: 3.,
            period_s: 5.,
        };
        let s = spec(Waveform::Pulse(pulse));
        assert_eq!(evaluate(&s, 2.), Ok(0.));
        assert_eq!(evaluate(&s, 3.), Ok(10.));
        assert_eq!(evaluate(&s, 5.), Ok(10.));
        assert_eq!(evaluate(&s, 6.), Ok(0.));
        assert_eq!(evaluate(&s, 7.), Ok(0.));

        let instantaneous = PulseWaveform {
            initial: 0.,
            pulsed: 10.,
            delay_s: 1.,
            rise_s: 0.,
            fall_s: 0.,
            width_s: 2.,
            period_s: 3.,
        };
        let s = spec(Waveform::Pulse(instantaneous));
        assert_eq!(evaluate(&s, 1.), Ok(10.));
        assert_eq!(evaluate(&s, 3.), Ok(0.));
        assert_eq!(evaluate(&s, 4.), Ok(10.));
    }

    #[test]
    fn pulse_rejects_finite_timing_whose_sum_overflows() {
        let pulse = PulseWaveform {
            initial: 0.,
            pulsed: 1.,
            delay_s: 0.,
            rise_s: 0.,
            fall_s: f64::MAX,
            width_s: f64::MAX,
            period_s: f64::MAX,
        };
        assert_eq!(
            evaluate(&spec(Waveform::Pulse(pulse)), 1.),
            Err(EvaluationError::Unsupported)
        );
    }

    #[test]
    fn csv_samples_units_knots_edges_and_signed_values() {
        let file = FileSourceRef::new("wave.csv", "csv", "v1");
        let voltage = PreparedWaveform::from_csv(
            &file,
            SourceQuantity::Voltage,
            b"time_s,value_v\n1,2\n2,4\n2,8\n3,10\n",
        )
        .unwrap();
        assert_eq!(voltage.quantity(), SourceQuantity::Voltage);
        assert_eq!(voltage.sample(0.), Ok(2.));
        assert_eq!(voltage.sample(1.5), Ok(3.));
        assert_eq!(voltage.sample(2.), Ok(8.));
        assert_eq!(voltage.sample(4.), Ok(10.));
        let current = PreparedWaveform::from_csv(
            &file,
            SourceQuantity::Current,
            b"time_s,value_a\n0,-2\n1,2\n",
        )
        .unwrap();
        assert_eq!(current.quantity(), SourceQuantity::Current);
        assert_eq!(current.sample(0.5), Ok(0.));
        assert!(PreparedWaveform::from_csv(
            &file,
            SourceQuantity::Voltage,
            b"time_s,value_a\n0,1\n"
        )
        .is_err());
    }

    #[test]
    fn csv_rejects_bad_utf8_malformed_nonfinite_and_decreasing_rows() {
        let file = FileSourceRef::new("wave.csv", "csv", "v1");
        for bytes in [
            &b"time_s,value_v\n0,NaN\n"[..],
            &b"time_s,value_v\n1,2,3\n"[..],
            &b"time_s,value_v\n1,2\n0,3\n"[..],
            &[0xff][..],
            &b"time_s,value_v\n"[..],
        ] {
            assert!(PreparedWaveform::from_csv(&file, SourceQuantity::Voltage, bytes).is_err());
        }
        assert_eq!(
            PreparedWaveform::from_csv(
                &file,
                SourceQuantity::Voltage,
                &vec![b'x'; MAX_CSV_BYTES + 1]
            ),
            Err(EvaluationError::LimitExceeded)
        );
        let mut too_many = String::from("time_s,value_v\n");
        for _ in 0..=MAX_CSV_ROWS {
            too_many.push_str("0,1\n");
        }
        assert_eq!(
            PreparedWaveform::from_csv(&file, SourceQuantity::Voltage, too_many.as_bytes()),
            Err(EvaluationError::LimitExceeded)
        );
    }

    #[test]
    fn csv_verifies_the_exact_bytes_of_pinned_files() {
        let file = FileSourceRef::new("wave.csv", "csv", "v1")
            .with_sha256("ED66023DBB380761E442C2D919DE25FE8557B642D297EFB8F16F574D2437FFD4");
        assert_eq!(
            PreparedWaveform::from_csv(&file, SourceQuantity::Voltage, b"time_s,value_v\n0,1\n")
                .unwrap()
                .sample(0.0),
            Ok(1.0)
        );
        assert_eq!(
            PreparedWaveform::from_csv(&file, SourceQuantity::Voltage, b"time_s,value_v\n0,2\n"),
            Err(EvaluationError::DigestMismatch)
        );
    }
}
