//! Conservative event/step synchronization between analog and digital engines.
//!
//! The analog solver is supplied through [`AnalogStepper`]. This coordinator
//! never fabricates an analog solve: each analog breakpoint must be advanced
//! by that implementation, and all time conversion is explicit in picoseconds.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use thiserror::Error;

use crate::digital::{
    Diagnostic, DigitalError, DigitalKernel, DigitalNetId, Drive, DriverId, Logic, RunStatus,
    Stamp, Stimulus, Strength,
};
use crate::digital_bridge::{InputThresholds, OutputDrive, OutputLevels};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnalogSample {
    pub net: u32,
    pub volts: f64,
}

/// Adapter implemented by an analog solver or circuit runner.
pub trait AnalogStepper {
    type Error;
    /// Current analog integration time, in integer picoseconds.
    fn now_ps(&self) -> u64;
    /// Next scheduled integration breakpoint, if one exists.
    fn next_breakpoint_ps(&self) -> Option<u64>;
    /// Integrate exactly to `time_ps`, returning voltages sampled at that time.
    fn advance_to(&mut self, time_ps: u64) -> Result<Vec<AnalogSample>, Self::Error>;
    /// Apply changed digital output states at a timestamp. Implementations
    /// choose output impedance and source stamping for voltage/high-Z/unknown.
    fn apply_digital_outputs(
        &mut self,
        time_ps: u64,
        outputs: &BTreeMap<u32, OutputDrive>,
    ) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnalogInputCoupling {
    pub analog_net: u32,
    pub digital_driver: DriverId,
    pub thresholds: InputThresholds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DigitalOutputCoupling {
    pub digital_net: DigitalNetId,
    pub analog_port: u32,
    pub levels: OutputLevels,
}

#[derive(Debug, Error)]
pub enum MixedSignalError<E> {
    #[error("digital kernel failed: {0}")]
    Digital(#[from] DigitalError),
    #[error("analog stepper failed")]
    Analog(E),
    #[error("analog and digital clocks or coupling configuration are invalid")]
    InvalidConfiguration,
    #[error("analog sample has no input coupling")]
    UncoupledSample,
    #[error("digital event budget was exhausted")]
    DigitalBudgetExhausted,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MixedSignalReport {
    pub digital_snapshots: Vec<(Stamp, BTreeMap<DigitalNetId, Logic>)>,
    pub diagnostics: Vec<Diagnostic>,
    pub operations: u64,
    pub now_ps: u64,
}

/// Optional wall-clock pacing for a deterministic simulation timestamp.
/// Simulation state remains integer picoseconds; this adapter only delays the
/// caller and never feeds wall-clock jitter back into solver time.
#[derive(Debug, Clone)]
pub struct RealtimePacer {
    origin: Instant,
    origin_ps: u64,
    seconds_per_simulated_second: f64,
}

impl RealtimePacer {
    pub fn new(
        origin_ps: u64,
        speed: f64,
    ) -> Result<Self, MixedSignalError<std::convert::Infallible>> {
        if !speed.is_finite() || speed <= 0.0 {
            return Err(MixedSignalError::InvalidConfiguration);
        }
        Ok(Self {
            origin: Instant::now(),
            origin_ps,
            seconds_per_simulated_second: 1.0 / speed,
        })
    }

    /// Change playback rate while preserving the current timestamp as the new
    /// wall-clock origin, avoiding a large catch-up sleep after a speed change.
    pub fn set_speed(
        &mut self,
        time_ps: u64,
        speed: f64,
    ) -> Result<(), MixedSignalError<std::convert::Infallible>> {
        if !speed.is_finite() || speed <= 0.0 {
            return Err(MixedSignalError::InvalidConfiguration);
        }
        self.origin = Instant::now();
        self.origin_ps = time_ps;
        self.seconds_per_simulated_second = 1.0 / speed;
        Ok(())
    }

    pub fn wait_until(
        &self,
        time_ps: u64,
    ) -> Result<(), MixedSignalError<std::convert::Infallible>> {
        if time_ps < self.origin_ps {
            return Err(MixedSignalError::InvalidConfiguration);
        }
        let simulated_seconds = (time_ps - self.origin_ps) as f64 * 1e-12;
        let wall_seconds = simulated_seconds * self.seconds_per_simulated_second;
        if !wall_seconds.is_finite() || wall_seconds > u64::MAX as f64 {
            return Err(MixedSignalError::InvalidConfiguration);
        }
        let seconds = wall_seconds.floor();
        let nanos = ((wall_seconds - seconds) * 1_000_000_000.0) as u32;
        let duration = Duration::new(seconds as u64, nanos.min(999_999_999));
        let deadline = self
            .origin
            .checked_add(duration)
            .ok_or(MixedSignalError::InvalidConfiguration)?;
        if let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            std::thread::sleep(remaining);
        }
        Ok(())
    }
}

/// Run the coupled design through an inclusive timestamp.
pub fn run_until<A: AnalogStepper>(
    analog: &mut A,
    digital: &mut DigitalKernel,
    inputs: &[AnalogInputCoupling],
    outputs: &[DigitalOutputCoupling],
    until_ps: u64,
) -> Result<MixedSignalReport, MixedSignalError<A::Error>> {
    if analog.now_ps() != digital.now_ps()
        || until_ps < analog.now_ps()
        || until_ps < digital.now_ps()
        || inputs.iter().any(|input| {
            inputs
                .iter()
                .filter(|other| other.digital_driver == input.digital_driver)
                .count()
                > 1
        })
        || outputs.iter().any(|output| {
            outputs
                .iter()
                .filter(|other| other.analog_port == output.analog_port)
                .count()
                > 1
        })
    {
        return Err(MixedSignalError::InvalidConfiguration);
    }
    let mut report = MixedSignalReport {
        digital_snapshots: Vec::new(),
        diagnostics: Vec::new(),
        operations: 0,
        now_ps: digital.now_ps().min(analog.now_ps()),
    };
    // Co-simulation reserves the upper half of per-timestamp stimulus orders;
    // callers scheduling external stimuli should use values below 2^31.
    let mut order_by_time = BTreeMap::<u64, u32>::new();
    loop {
        let digital_next = digital.next_time_ps().unwrap_or(until_ps).min(until_ps);
        let analog_next = analog
            .next_breakpoint_ps()
            .unwrap_or(until_ps)
            .min(until_ps);
        let time = digital_next.min(analog_next).min(until_ps);
        if time < digital.now_ps() || time < analog.now_ps() {
            return Err(MixedSignalError::InvalidConfiguration);
        }
        let digital_due = digital.next_time_ps().is_some_and(|next| next <= time);
        let analog_due = analog.next_breakpoint_ps().is_some_and(|next| next <= time);
        if digital_due
            || digital.now_ps() < time
            || digital.now_ps() == 0 && report.digital_snapshots.is_empty()
        {
            let run = digital.run_until(time)?;
            report.digital_snapshots.extend(
                run.snapshots
                    .into_iter()
                    .map(|snapshot| (snapshot.stamp, snapshot.nets)),
            );
            report.diagnostics.extend(run.diagnostics);
            report.operations = report.operations.saturating_add(run.operations);
            if run.status == RunStatus::BudgetExhausted {
                return Err(MixedSignalError::DigitalBudgetExhausted);
            }
            let mut drives = BTreeMap::new();
            for coupling in outputs {
                drives.insert(
                    coupling.analog_port,
                    coupling.levels.drive(digital.value(coupling.digital_net)?),
                );
            }
            analog
                .apply_digital_outputs(time, &drives)
                .map_err(MixedSignalError::Analog)?;
        }
        if analog_due || analog.now_ps() < time {
            let samples = analog.advance_to(time).map_err(MixedSignalError::Analog)?;
            for sample in samples {
                let mut coupled = false;
                for coupling in inputs.iter().filter(|input| input.analog_net == sample.net) {
                    coupled = true;
                    let drive =
                        Drive::new(coupling.thresholds.sample(sample.volts), Strength::Strong);
                    let order = order_by_time.entry(time).or_insert(1 << 31);
                    digital.schedule(Stimulus {
                        time_ps: time,
                        order: *order,
                        driver: coupling.digital_driver,
                        drive,
                    })?;
                    *order = order
                        .checked_add(1)
                        .ok_or(MixedSignalError::InvalidConfiguration)?;
                }
                if !coupled {
                    return Err(MixedSignalError::UncoupledSample);
                }
            }
        }
        report.now_ps = time;
        if time == until_ps {
            if digital.now_ps() < until_ps
                || digital.next_time_ps().is_some_and(|next| next <= until_ps)
            {
                let run = digital.run_until(until_ps)?;
                report.digital_snapshots.extend(
                    run.snapshots
                        .into_iter()
                        .map(|snapshot| (snapshot.stamp, snapshot.nets)),
                );
                report.diagnostics.extend(run.diagnostics);
                report.operations = report.operations.saturating_add(run.operations);
                if run.status == RunStatus::BudgetExhausted {
                    return Err(MixedSignalError::DigitalBudgetExhausted);
                }
                let mut drives = BTreeMap::new();
                for coupling in outputs {
                    drives.insert(
                        coupling.analog_port,
                        coupling.levels.drive(digital.value(coupling.digital_net)?),
                    );
                }
                analog
                    .apply_digital_outputs(until_ps, &drives)
                    .map_err(MixedSignalError::Analog)?;
            }
            return Ok(report);
        }
        if !digital_due && !analog_due && digital.now_ps() == time && analog.now_ps() == time {
            return Err(MixedSignalError::InvalidConfiguration);
        }
    }
}
