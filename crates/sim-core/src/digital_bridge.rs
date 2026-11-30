//! Voltage/logic conversion for an external mixed-signal scheduler.
//!
//! A scheduler can submit sampled inputs as digital stimuli and use resolved
//! outputs to update analog sources. It owns time synchronization and stamping.

use crate::digital::Logic;
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
#[error("logic thresholds must be finite and low threshold must be below high threshold")]
pub struct InvalidThresholds;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputThresholds {
    low_volts: f64,
    high_volts: f64,
}

impl InputThresholds {
    pub fn new(low_volts: f64, high_volts: f64) -> Result<Self, InvalidThresholds> {
        if !low_volts.is_finite() || !high_volts.is_finite() || low_volts >= high_volts {
            return Err(InvalidThresholds);
        }
        Ok(Self {
            low_volts,
            high_volts,
        })
    }

    /// The thresholds are inclusive. An invalid sample or a voltage between
    /// the thresholds produces an unknown logic value.
    pub fn sample(self, volts: f64) -> Logic {
        if !volts.is_finite() {
            Logic::X
        } else if volts <= self.low_volts {
            Logic::Zero
        } else if volts >= self.high_volts {
            Logic::One
        } else {
            Logic::X
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
#[error("output voltages must be finite and low voltage must be below high voltage")]
pub struct InvalidOutputLevels;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutputLevels {
    low_volts: f64,
    high_volts: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OutputDrive {
    Voltage(f64),
    Unknown,
    HighImpedance,
}

impl OutputLevels {
    pub fn new(low_volts: f64, high_volts: f64) -> Result<Self, InvalidOutputLevels> {
        if !low_volts.is_finite() || !high_volts.is_finite() || low_volts >= high_volts {
            return Err(InvalidOutputLevels);
        }
        Ok(Self {
            low_volts,
            high_volts,
        })
    }

    /// Map a resolved logic value to the voltage or source state for an
    /// external analog solver. The caller supplies output impedance.
    pub fn drive(self, logic: Logic) -> OutputDrive {
        match logic {
            Logic::Zero => OutputDrive::Voltage(self.low_volts),
            Logic::One => OutputDrive::Voltage(self.high_volts),
            Logic::X => OutputDrive::Unknown,
            Logic::Z => OutputDrive::HighImpedance,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voltage_boundaries_and_undefined_samples() {
        let input = InputThresholds::new(1.0, 2.0).unwrap();
        assert_eq!(input.sample(1.0), Logic::Zero);
        assert_eq!(input.sample(1.5), Logic::X);
        assert_eq!(input.sample(2.0), Logic::One);
        assert_eq!(input.sample(f64::INFINITY), Logic::X);
        assert_eq!(InputThresholds::new(2.0, 1.0), Err(InvalidThresholds));
    }

    #[test]
    fn unknown_and_high_impedance_have_distinct_analog_actions() {
        let output = OutputLevels::new(0.0, 3.3).unwrap();
        assert_eq!(output.drive(Logic::Zero), OutputDrive::Voltage(0.0));
        assert_eq!(output.drive(Logic::One), OutputDrive::Voltage(3.3));
        assert_eq!(output.drive(Logic::X), OutputDrive::Unknown);
        assert_eq!(output.drive(Logic::Z), OutputDrive::HighImpedance);
    }
}
