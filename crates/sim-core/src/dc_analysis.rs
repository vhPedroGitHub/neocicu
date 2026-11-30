//! DC operating-point sweeps and numerical source sensitivity.
//!
//! These helpers reuse the nonlinear operating-point solver for every sample.
//! Sensitivities are finite-difference estimates, not analytic derivatives.

use crate::nonlinear::{self, AidOptions, Device, NonlinearError, Options, Report};
use neocicu_model::netlist::NetId;

#[derive(Clone, Debug, PartialEq)]
pub struct SweepPoint {
    pub source_value: f64,
    pub report: Report,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sensitivity {
    pub output_net: NetId,
    pub source_value: f64,
    pub output_value: f64,
    pub derivative: f64,
    pub lower_report: Report,
    pub upper_report: Report,
}

#[derive(Debug)]
pub enum AnalysisError {
    Solver(NonlinearError),
    MissingSource,
    NotIndependentSource,
    MissingOutput(NetId),
    InvalidStep,
}

/// Solve explicit DC source values in input order.
pub fn source_sweep(
    devices: &[Device],
    source_id: &str,
    values: &[f64],
    options: Options,
) -> Result<Vec<SweepPoint>, AnalysisError> {
    let mut results = Vec::with_capacity(values.len());
    for value in values {
        if !value.is_finite() {
            return Err(AnalysisError::InvalidStep);
        }
        let mut circuit = devices.to_vec();
        set_source(&mut circuit, source_id, *value)?;
        let report = nonlinear::solve(&circuit, options).map_err(AnalysisError::Solver)?;
        results.push(SweepPoint {
            source_value: *value,
            report,
        });
    }
    Ok(results)
}

/// Estimate d(V(output_net))/d(source) with an absolute central-difference step.
pub fn source_sensitivity(
    devices: &[Device],
    source_id: &str,
    source_value: f64,
    step: f64,
    output_net: NetId,
    options: Options,
) -> Result<Sensitivity, AnalysisError> {
    if !step.is_finite() || step <= 0.0 || !source_value.is_finite() {
        return Err(AnalysisError::InvalidStep);
    }
    let mut lower = devices.to_vec();
    let mut upper = devices.to_vec();
    set_source(&mut lower, source_id, source_value - step)?;
    set_source(&mut upper, source_id, source_value + step)?;
    let lower_report = nonlinear::solve(&lower, options).map_err(AnalysisError::Solver)?;
    let upper_report = nonlinear::solve(&upper, options).map_err(AnalysisError::Solver)?;
    let lo = *lower_report
        .node_voltages
        .get(&output_net)
        .ok_or_else(|| AnalysisError::MissingOutput(output_net.clone()))?;
    let hi = *upper_report
        .node_voltages
        .get(&output_net)
        .ok_or_else(|| AnalysisError::MissingOutput(output_net.clone()))?;
    Ok(Sensitivity {
        output_net,
        source_value,
        output_value: (hi + lo) * 0.5,
        derivative: (hi - lo) / (2.0 * step),
        lower_report,
        upper_report,
    })
}

/// Source sweep using the nonlinear solver's deterministic continuation aids.
pub fn aided_source_sweep(
    devices: &[Device],
    source_id: &str,
    values: &[f64],
    options: Options,
    aids: AidOptions,
) -> Result<Vec<SweepPoint>, AnalysisError> {
    let mut results = Vec::with_capacity(values.len());
    for value in values {
        if !value.is_finite() {
            return Err(AnalysisError::InvalidStep);
        }
        let mut circuit = devices.to_vec();
        set_source(&mut circuit, source_id, *value)?;
        let report = nonlinear::solve_with_aids(&circuit, options, aids)
            .map_err(|failure| AnalysisError::Solver(failure.last_error))?;
        results.push(SweepPoint {
            source_value: *value,
            report: report.operating_point,
        });
    }
    Ok(results)
}

fn set_source(devices: &mut [Device], id: &str, value: f64) -> Result<(), AnalysisError> {
    let Some(device) = devices.iter_mut().find(|device| device_id(device) == id) else {
        return Err(AnalysisError::MissingSource);
    };
    match device {
        Device::VoltageSource { voltage, .. } => *voltage = value,
        Device::CurrentSource { amperes, .. } => *amperes = value,
        _ => return Err(AnalysisError::NotIndependentSource),
    }
    Ok(())
}

fn device_id(device: &Device) -> &str {
    let reference = match device {
        Device::Resistor { id, .. }
        | Device::VoltageSource { id, .. }
        | Device::CurrentSource { id, .. }
        | Device::Diode { id, .. }
        | Device::BjtNpn { id, .. }
        | Device::BjtPnp { id, .. }
        | Device::MosfetN { id, .. }
        | Device::MosfetP { id, .. }
        | Device::JfetN { id, .. }
        | Device::JfetP { id, .. } => id,
    };
    reference.local.as_str()
}
