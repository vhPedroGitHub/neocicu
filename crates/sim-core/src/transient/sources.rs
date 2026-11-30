//! Bind catalog waveform descriptors to ideal voltage and current sources.

use std::cell::RefCell;
use std::collections::BTreeMap;

use neocicu_model::source::{NoiseKind, NoiseWaveform, SourceQuantity, SourceSpec, Waveform};
use neocicu_model::source_evaluator::{evaluate, EvaluationError, PreparedWaveform};
use thiserror::Error;

use super::{Element, ElementId, InitialConditions, Options, Report};

/// Maximum number of generated and explicit breakpoints in a source-bound run.
pub const MAX_BREAKPOINTS: usize = 65_536;
const MAX_EXACT_INDEX: f64 = 9_007_199_254_740_991.0;

#[derive(Debug, Clone, Copy)]
pub enum SourceData<'a> {
    /// Use the descriptor's embedded DC, sine, pulse, or PWL parameters.
    Analytic,
    /// CSV bytes resolved by the caller from the descriptor's file reference.
    Csv(&'a [u8]),
    /// Hold each seeded noise value for a fixed period in seconds, from time zero.
    SampledNoise { period_s: f64 },
}

/// Bind one descriptor to an ideal source element. Its `a` and `b` nodes
/// must already follow the descriptor's positive and negative terminal order.
#[derive(Debug, Clone, Copy)]
pub struct SourceBinding<'a> {
    pub element: ElementId,
    pub spec: &'a SourceSpec,
    pub data: SourceData<'a>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("invalid or duplicate waveform binding for element {0}")]
    InvalidBinding(ElementId),
    #[error("missing waveform binding for source element {0}")]
    MissingBinding(ElementId),
    #[error("source element {element}: {cause}")]
    Evaluation {
        element: ElementId,
        #[source]
        cause: EvaluationError,
    },
    #[error("waveform breakpoint count or timestamp precision exceeds solver limits")]
    BreakpointLimit,
    #[error(transparent)]
    Solve(#[from] super::Error),
}

enum PreparedSource<'a> {
    Analytic(&'a SourceSpec),
    File(PreparedWaveform),
    Noise {
        waveform: NoiseWaveform,
        period_s: f64,
    },
}

impl<'a> PreparedSource<'a> {
    fn new(binding: &SourceBinding<'a>) -> Result<Self, Error> {
        let SourceBinding {
            element,
            spec,
            data,
        } = *binding;
        if spec.validate("source").is_err() {
            return Err(Error::InvalidBinding(element));
        }
        match (&spec.waveform, data) {
            (
                Waveform::Dc(_) | Waveform::Sine(_) | Waveform::Pulse(_) | Waveform::Pwl(_),
                SourceData::Analytic,
            ) => Ok(Self::Analytic(spec)),
            (Waveform::FileDriven(file), SourceData::Csv(bytes)) => {
                PreparedWaveform::from_csv(&file.file, spec.quantity, bytes)
                    .map(Self::File)
                    .map_err(|cause| Error::Evaluation { element, cause })
            }
            (Waveform::Noise(waveform), SourceData::SampledNoise { period_s })
                if period_s.is_finite()
                    && period_s > 0.0
                    && matches!(
                        waveform.distribution,
                        NoiseKind::Uniform | NoiseKind::Gaussian
                    ) =>
            {
                Ok(Self::Noise {
                    waveform: *waveform,
                    period_s,
                })
            }
            _ => Err(Error::InvalidBinding(element)),
        }
    }

    fn sample(&self, time: f64) -> Result<f64, EvaluationError> {
        match self {
            Self::Analytic(spec) => evaluate(spec, time),
            Self::File(waveform) => waveform.sample(time),
            Self::Noise { waveform, period_s } => sample_noise(*waveform, *period_s, time),
        }
    }

    fn add_breakpoints(&self, points: &mut Breakpoints) -> Result<(), Error> {
        match self {
            Self::Analytic(spec) => match &spec.waveform {
                Waveform::Pulse(w) => points.periodic(
                    w.delay_s,
                    w.period_s,
                    &[0.0, w.rise_s, w.width_s, w.width_s + w.fall_s],
                ),
                Waveform::Pwl(w) => w.points.iter().try_for_each(|p| points.push(p.time_s)),
                _ => Ok(()),
            },
            Self::File(waveform) => waveform
                .samples()
                .iter()
                .try_for_each(|p| points.push(p.time_s)),
            Self::Noise { period_s, .. } => points.periodic(0.0, *period_s, &[0.0]),
        }
    }
}

/// Solve a bound linear transient using descriptors and caller-supplied file bytes.
/// Embedded PWL and CSV knots, pulse edges, and sampled-noise ticks are included
/// as breakpoints. The caller can also add strictly increasing interior events.
#[allow(clippy::too_many_arguments)]
pub fn solve_with_sources(
    node_count: usize,
    elements: &[Element],
    initial: &InitialConditions,
    bindings: &[SourceBinding<'_>],
    breakpoints: &[f64],
    start: f64,
    stop: f64,
    options: Options,
) -> Result<Report, Error> {
    if !start.is_finite()
        || start < 0.0
        || !stop.is_finite()
        || stop <= start
        || breakpoints
            .iter()
            .any(|&t| !t.is_finite() || t <= start || t >= stop)
        || breakpoints.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(super::Error::InvalidInput.into());
    }
    if breakpoints.len() > MAX_BREAKPOINTS {
        return Err(Error::BreakpointLimit);
    }
    let mut expected: BTreeMap<_, _> = elements
        .iter()
        .filter_map(|element| match *element {
            Element::CurrentSource { id, .. } => Some((id, SourceQuantity::Current)),
            Element::VoltageSource { id, .. } => Some((id, SourceQuantity::Voltage)),
            _ => None,
        })
        .collect();
    let mut prepared = BTreeMap::new();
    let mut events = Breakpoints {
        start,
        stop,
        times: breakpoints.to_vec(),
    };
    for binding in bindings {
        if expected.remove(&binding.element) != Some(binding.spec.quantity) {
            return Err(Error::InvalidBinding(binding.element));
        }
        let waveform = PreparedSource::new(binding)?;
        waveform.add_breakpoints(&mut events)?;
        prepared.insert(binding.element, waveform);
    }
    if let Some((&id, _)) = expected.first_key_value() {
        return Err(Error::MissingBinding(id));
    }
    events.times.sort_by(f64::total_cmp);
    events.times.dedup();

    let failed = RefCell::new(None);
    let report = super::solve(
        node_count,
        elements,
        initial,
        &|id, time| match prepared[&id].sample(time) {
            Ok(sample) => sample,
            Err(cause) => {
                failed
                    .borrow_mut()
                    .get_or_insert(Error::Evaluation { element: id, cause });
                f64::NAN
            }
        },
        &events.times,
        start,
        stop,
        options,
    );
    match failed.into_inner() {
        Some(error) => Err(error),
        None => Ok(report?),
    }
}

struct Breakpoints {
    start: f64,
    stop: f64,
    times: Vec<f64>,
}

impl Breakpoints {
    fn push(&mut self, time: f64) -> Result<(), Error> {
        if time > self.start && time < self.stop {
            if self.times.len() == MAX_BREAKPOINTS {
                return Err(Error::BreakpointLimit);
            }
            self.times.push(time);
        }
        Ok(())
    }

    fn periodic(&mut self, first: f64, period: f64, offsets: &[f64]) -> Result<(), Error> {
        if first >= self.stop {
            return Ok(());
        }
        let relative_start = (self.start - first).max(0.0);
        let mut index = (relative_start / period).floor();
        if index > MAX_EXACT_INDEX {
            return Err(Error::BreakpointLimit);
        }
        // Include the previous cycle in case a boundary rounded to the right
        // of the estimated cycle division.
        index = (index - 1.0).max(0.0);
        loop {
            let base = first + index * period;
            if base >= self.stop {
                return Ok(());
            }
            for (i, &offset) in offsets.iter().enumerate() {
                let time = base + offset;
                if i == 0 || time != base + offsets[i - 1] {
                    self.push(time)?;
                }
            }
            if index == MAX_EXACT_INDEX || first + (index + 1.0) * period <= base {
                return Err(Error::BreakpointLimit);
            }
            index += 1.0;
        }
    }
}

fn sample_noise(waveform: NoiseWaveform, period: f64, time: f64) -> Result<f64, EvaluationError> {
    let mut index = (time / period).floor();
    if index > MAX_EXACT_INDEX {
        return Err(EvaluationError::Overflow);
    }
    // Use the same timestamp rounding as breakpoint generation.
    if index * period > time {
        index -= 1.0;
    } else if index < MAX_EXACT_INDEX && (index + 1.0) * period <= time {
        index += 1.0;
    }
    let key = waveform
        .seed
        .wrapping_add((index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let first = open_unit(key);
    let value = waveform.amplitude
        * match waveform.distribution {
            NoiseKind::Uniform => 2.0 * first - 1.0,
            NoiseKind::Gaussian => {
                let second = open_unit(key ^ 0xd1b5_4a32_d192_ed03);
                (-2.0 * first.ln()).sqrt() * (std::f64::consts::TAU * second).cos()
            }
            _ => return Err(EvaluationError::Unsupported),
        };
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EvaluationError::Overflow)
    }
}

fn open_unit(mut key: u64) -> f64 {
    // SplitMix64 finalizer; the top 52 bits map to bin midpoints in (0, 1).
    key = (key ^ (key >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    key = (key ^ (key >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    let bits = (key ^ (key >> 31)) >> 12;
    (bits as f64 + 0.5) * (1.0 / 4_503_599_627_370_496.0)
}
