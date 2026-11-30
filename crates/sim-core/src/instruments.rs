//! Virtual scope, meter and spectrum calculations over recorded samples.
//!
//! All calculations use the supplied trace. They do not interpolate missing
//! data except for threshold-crossing timestamps and do not claim bandwidth
//! beyond the sample interval.

use crate::transient::{Report, Sample};
use thiserror::Error;

#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub times_s: Vec<f64>,
    pub values: Vec<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeterReading {
    pub mean: f64,
    pub rms: f64,
    pub peak_to_peak: f64,
    pub frequency_hz: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpectrumBin {
    pub frequency_hz: f64,
    pub magnitude_peak: f64,
    pub phase_rad: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScopePoint {
    pub time_s: f64,
    pub minimum: f64,
    pub maximum: f64,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum InstrumentError {
    #[error("trace must contain finite, strictly increasing samples")]
    InvalidTrace,
    #[error("requested node is not present in every sample")]
    MissingNode,
    #[error("scope or spectrum output size is invalid")]
    InvalidResolution,
    #[error("spectrum requires uniformly spaced samples")]
    NonUniformSamples,
}

impl Trace {
    pub fn from_report(report: &Report, node_index: usize) -> Result<Self, InstrumentError> {
        let samples = report
            .samples
            .iter()
            .map(|sample| {
                sample
                    .node_volts
                    .get(node_index)
                    .copied()
                    .map(|value| (sample.time, value))
                    .ok_or(InstrumentError::MissingNode)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::from_pairs(&samples)
    }

    pub fn from_samples(samples: &[Sample], node_index: usize) -> Result<Self, InstrumentError> {
        let pairs = samples
            .iter()
            .map(|sample| {
                sample
                    .node_volts
                    .get(node_index)
                    .copied()
                    .map(|value| (sample.time, value))
                    .ok_or(InstrumentError::MissingNode)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::from_pairs(&pairs)
    }

    pub fn meter(&self) -> Result<MeterReading, InstrumentError> {
        self.validate(2)?;
        let duration = self.times_s[self.times_s.len() - 1] - self.times_s[0];
        let mut integral = 0.0;
        let mut square_integral = 0.0;
        for index in 1..self.values.len() {
            let dt = self.times_s[index] - self.times_s[index - 1];
            let a = self.values[index - 1];
            let b = self.values[index];
            integral += (a + b) * 0.5 * dt;
            square_integral += (a * a + a * b + b * b) / 3.0 * dt;
        }
        let minimum = self.values.iter().copied().fold(f64::INFINITY, f64::min);
        let maximum = self
            .values
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        Ok(MeterReading {
            mean: integral / duration,
            rms: (square_integral / duration).sqrt(),
            peak_to_peak: maximum - minimum,
            frequency_hz: estimate_frequency(&self.times_s, &self.values),
        })
    }

    /// Return min/max envelope points, preserving narrow extrema in each bin.
    pub fn scope_envelope(&self, columns: usize) -> Result<Vec<ScopePoint>, InstrumentError> {
        self.validate(2)?;
        if columns == 0 {
            return Err(InstrumentError::InvalidResolution);
        }
        let count = self.values.len();
        let bins = columns.min(count);
        let mut result = Vec::with_capacity(bins);
        for bin in 0..bins {
            let start = bin * count / bins;
            let end = ((bin + 1) * count / bins).max(start + 1);
            let values = &self.values[start..end];
            result.push(ScopePoint {
                time_s: (self.times_s[start] + self.times_s[end - 1]) * 0.5,
                minimum: values.iter().copied().fold(f64::INFINITY, f64::min),
                maximum: values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            });
        }
        Ok(result)
    }

    /// Rectangular-window DFT for the positive-frequency half-spectrum.
    pub fn spectrum(&self) -> Result<Vec<SpectrumBin>, InstrumentError> {
        self.validate(2)?;
        let n = self.values.len();
        let dt = self.times_s[1] - self.times_s[0];
        let time_scale = self
            .times_s
            .iter()
            .fold(0.0_f64, |scale, time| scale.max(time.abs()));
        let tolerance = dt.abs() * 1e-9 + time_scale * f64::EPSILON * 8.0;
        if self
            .times_s
            .windows(2)
            .any(|pair| ((pair[1] - pair[0]) - dt).abs() > tolerance)
        {
            return Err(InstrumentError::NonUniformSamples);
        }
        let mut bins = Vec::with_capacity(n / 2 + 1);
        for k in 0..=n / 2 {
            let mut re = 0.0;
            let mut im = 0.0;
            for (index, value) in self.values.iter().enumerate() {
                let angle = std::f64::consts::TAU * k as f64 * index as f64 / n as f64;
                re += value * angle.cos();
                im -= value * angle.sin();
            }
            let is_edge = k == 0 || (n.is_multiple_of(2) && k == n / 2);
            let magnitude_peak = (re.hypot(im) / n as f64) * if is_edge { 1.0 } else { 2.0 };
            bins.push(SpectrumBin {
                frequency_hz: k as f64 / (n as f64 * dt),
                magnitude_peak,
                phase_rad: im.atan2(re),
            });
        }
        Ok(bins)
    }

    fn from_pairs(pairs: &[(f64, f64)]) -> Result<Self, InstrumentError> {
        let trace = Self {
            times_s: pairs.iter().map(|pair| pair.0).collect(),
            values: pairs.iter().map(|pair| pair.1).collect(),
        };
        trace.validate(1)?;
        Ok(trace)
    }

    fn validate(&self, minimum: usize) -> Result<(), InstrumentError> {
        if self.times_s.len() < minimum
            || self.times_s.len() != self.values.len()
            || self
                .times_s
                .iter()
                .chain(&self.values)
                .any(|value| !value.is_finite())
            || self.times_s.windows(2).any(|pair| pair[1] <= pair[0])
        {
            return Err(InstrumentError::InvalidTrace);
        }
        Ok(())
    }
}

fn estimate_frequency(times: &[f64], values: &[f64]) -> Option<f64> {
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let mut crossings = Vec::new();
    for index in 1..values.len() {
        let (a, b) = (values[index - 1] - mean, values[index] - mean);
        if a <= 0.0 && b > 0.0 {
            let fraction = -a / (b - a);
            crossings.push(times[index - 1] + fraction * (times[index] - times[index - 1]));
        }
    }
    if crossings.len() < 2 {
        return None;
    }
    let periods = crossings
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .collect::<Vec<_>>();
    let average = periods.iter().sum::<f64>() / periods.len() as f64;
    (average > 0.0).then_some(1.0 / average)
}
