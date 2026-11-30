//! Reproducible tolerance, Monte Carlo, and corner analysis helpers.
//!
//! Circuit-specific solvers are supplied by the caller. This module owns the
//! sampling plan and statistics, so failed samples remain visible and seeded
//! runs are independent of iteration scheduling.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Variation {
    Uniform { half_range: f64 },
    Gaussian { sigma: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParameterVariation {
    pub mean: f64,
    pub variation: Variation,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trial<T> {
    pub index: usize,
    pub parameters: Vec<f64>,
    pub result: Result<T, String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Statistics {
    pub successful: usize,
    pub failed: usize,
    pub mean: f64,
    pub standard_deviation: f64,
    pub minimum: f64,
    pub maximum: f64,
    pub yield_fraction: f64,
    pub lower_quantile: f64,
    pub median: f64,
    pub upper_quantile: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidPlan,
    NoSuccessfulSamples,
}

/// Execute a fixed Monte Carlo plan. The `seed` and trial index uniquely
/// determine every parameter sample; solver invocation order cannot change it.
pub fn monte_carlo<T>(
    parameters: &[ParameterVariation],
    trials: usize,
    seed: u64,
    mut solve: impl FnMut(&[f64]) -> Result<T, String>,
) -> Result<Vec<Trial<T>>, Error> {
    if trials == 0
        || trials > 10_000_000
        || parameters.is_empty()
        || parameters.iter().any(|p| {
            !p.mean.is_finite()
                || match p.variation {
                    Variation::Uniform { half_range } => {
                        !half_range.is_finite() || half_range < 0.0
                    }
                    Variation::Gaussian { sigma } => !sigma.is_finite() || sigma < 0.0,
                }
        })
    {
        return Err(Error::InvalidPlan);
    }
    Ok((0..trials)
        .map(|index| {
            let values: Vec<_> = parameters
                .iter()
                .enumerate()
                .map(|(parameter, spec)| {
                    let key = seed
                        ^ (index as u64).wrapping_mul(0xd6e8_feb8_6659_fd93)
                        ^ (parameter as u64).wrapping_mul(0xa5a3_564e_27f8_862d);
                    let u1 = uniform(splitmix64(key));
                    let u2 = uniform(splitmix64(key ^ 0x9e37_79b9_7f4a_7c15));
                    let delta = match spec.variation {
                        Variation::Uniform { half_range } => (2.0 * u1 - 1.0) * half_range,
                        Variation::Gaussian { sigma } => {
                            sigma * (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
                        }
                    };
                    spec.mean + delta
                })
                .collect();
            let result = if values.iter().all(|value| value.is_finite()) {
                solve(&values)
            } else {
                Err("parameter sample overflowed".to_owned())
            };
            Trial {
                index,
                parameters: values,
                result,
            }
        })
        .collect())
}

/// Summarize finite scalar outputs. Yield counts successful results meeting
/// `lower_limit <= value <= upper_limit`, divided by all attempted trials.
pub fn statistics<T>(
    trials: &[Trial<T>],
    measure: impl Fn(&T) -> f64,
    lower_limit: f64,
    upper_limit: f64,
) -> Result<Statistics, Error> {
    if trials.is_empty()
        || !lower_limit.is_finite()
        || !upper_limit.is_finite()
        || lower_limit > upper_limit
    {
        return Err(Error::InvalidPlan);
    }
    let mut values = Vec::new();
    let mut failed = 0;
    for trial in trials {
        match &trial.result {
            Ok(value) => {
                let scalar = measure(value);
                if scalar.is_finite() {
                    values.push(scalar);
                } else {
                    failed += 1;
                }
            }
            Err(_) => failed += 1,
        }
    }
    if values.is_empty() {
        return Err(Error::NoSuccessfulSamples);
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    let mean = values.iter().sum::<f64>() / n as f64;
    let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
    Ok(Statistics {
        successful: n,
        failed,
        mean,
        standard_deviation: variance.sqrt(),
        minimum: values[0],
        maximum: values[n - 1],
        yield_fraction: values
            .iter()
            .filter(|v| **v >= lower_limit && **v <= upper_limit)
            .count() as f64
            / trials.len() as f64,
        lower_quantile: quantile(&values, 0.05),
        median: quantile(&values, 0.5),
        upper_quantile: quantile(&values, 0.95),
    })
}

/// Return minimum/nominal/maximum corner combinations for each parameter.
pub fn corners(parameters: &[ParameterVariation]) -> Result<Vec<Vec<f64>>, Error> {
    if parameters.is_empty()
        || parameters.len() > 16
        || parameters.iter().any(|p| {
            !p.mean.is_finite()
                || match p.variation {
                    Variation::Uniform { half_range } => {
                        !half_range.is_finite() || half_range < 0.0
                    }
                    Variation::Gaussian { sigma } => !sigma.is_finite() || sigma < 0.0,
                }
        })
    {
        return Err(Error::InvalidPlan);
    }
    let mut output = Vec::with_capacity(1usize << parameters.len());
    for mask in 0..(1usize << parameters.len()) {
        output.push(
            parameters
                .iter()
                .enumerate()
                .map(|(index, parameter)| {
                    let spread = match parameter.variation {
                        Variation::Uniform { half_range } => half_range,
                        Variation::Gaussian { sigma } => 3.0 * sigma,
                    };
                    parameter.mean
                        + if mask & (1 << index) == 0 {
                            -spread
                        } else {
                            spread
                        }
                })
                .collect(),
        );
    }
    Ok(output)
}

/// One-sided thermal noise voltage density of a resistor in V/sqrt(Hz).
/// `temperature_kelvin` is absolute temperature and `boltzmann` is explicit,
/// avoiding hidden constants or an implied temperature convention.
pub fn resistor_thermal_noise_density(
    resistance_ohms: f64,
    temperature_kelvin: f64,
    boltzmann: f64,
) -> Option<f64> {
    if !resistance_ohms.is_finite()
        || resistance_ohms <= 0.0
        || !temperature_kelvin.is_finite()
        || temperature_kelvin < 0.0
        || !boltzmann.is_finite()
        || boltzmann <= 0.0
    {
        return None;
    }
    Some((4.0 * boltzmann * temperature_kelvin * resistance_ohms).sqrt())
}

/// Flicker-noise spectral density `K / f^alpha` in caller-defined units²/Hz.
/// `coefficient` and `exponent` must come from a component model or measurement.
pub fn flicker_noise_density(coefficient: f64, frequency_hz: f64, exponent: f64) -> Option<f64> {
    if !coefficient.is_finite()
        || coefficient < 0.0
        || !frequency_hz.is_finite()
        || frequency_hz <= 0.0
        || !exponent.is_finite()
        || exponent < 0.0
    {
        return None;
    }
    let density = coefficient / frequency_hz.powf(exponent);
    density.is_finite().then_some(density)
}

fn quantile(sorted: &[f64], probability: f64) -> f64 {
    let position = probability * (sorted.len() - 1) as f64;
    let low = position.floor() as usize;
    let high = position.ceil() as usize;
    sorted[low] + (sorted[high] - sorted[low]) * (position - low as f64)
}

fn uniform(value: u64) -> f64 {
    ((value >> 11) as f64 + 0.5) / 9_007_199_254_740_992.0
}
fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}
