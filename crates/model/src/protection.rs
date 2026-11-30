//! Parameterized two-terminal protection behavior.
//!
//! Circuit models supply the parameters and commit state only after accepting
//! a time step. Positive voltage and current use the same terminal order.

use thiserror::Error;

use crate::library::NormalState;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("invalid protection parameters")]
    InvalidParameters,
    #[error("protection input or result is not finite, or duration is negative")]
    InvalidSample,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    normally_closed: bool,
    closed_siemens: f64,
    open_siemens: f64,
}

impl Contact {
    /// Model a contact whose position is supplied by the caller. A closed
    /// connector can use the normally closed state with inactive actuation.
    pub fn new(normal: NormalState, closed_siemens: f64, open_siemens: f64) -> Result<Self, Error> {
        let normally_closed = match normal {
            NormalState::NormallyClosed => true,
            NormalState::NormallyOpen => false,
            _ => return Err(Error::InvalidParameters),
        };
        if !closed_siemens.is_finite()
            || !open_siemens.is_finite()
            || open_siemens < 0.0
            || closed_siemens <= open_siemens
        {
            return Err(Error::InvalidParameters);
        }
        Ok(Self {
            normally_closed,
            closed_siemens,
            open_siemens,
        })
    }

    pub fn conductance(self, actuated: bool) -> f64 {
        if self.normally_closed ^ actuated {
            self.closed_siemens
        } else {
            self.open_siemens
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clamp {
    reverse_knee_volts: f64,
    forward_knee_volts: f64,
    leakage_siemens: f64,
    reverse_siemens: f64,
    forward_siemens: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OperatingPoint {
    pub current_amps: f64,
    pub differential_siemens: f64,
}

impl Clamp {
    /// Construct a continuous piecewise-linear shunt model. Knees are
    /// magnitudes. The active slope on each side includes leakage.
    pub fn new(
        reverse_knee_volts: f64,
        forward_knee_volts: f64,
        leakage_siemens: f64,
        reverse_siemens: f64,
        forward_siemens: f64,
    ) -> Result<Self, Error> {
        if [
            reverse_knee_volts,
            forward_knee_volts,
            leakage_siemens,
            reverse_siemens,
            forward_siemens,
        ]
        .iter()
        .any(|&value| !value.is_finite() || value < 0.0)
            || reverse_siemens <= leakage_siemens
            || forward_siemens <= leakage_siemens
        {
            return Err(Error::InvalidParameters);
        }
        Ok(Self {
            reverse_knee_volts,
            forward_knee_volts,
            leakage_siemens,
            reverse_siemens,
            forward_siemens,
        })
    }

    /// Evaluate current and its voltage derivative for a circuit stamp.
    /// At a knee, use the leakage-side derivative.
    pub fn at_voltage(self, volts: f64) -> Result<OperatingPoint, Error> {
        let (knee, slope) = if volts < -self.reverse_knee_volts {
            (-self.reverse_knee_volts, self.reverse_siemens)
        } else if volts > self.forward_knee_volts {
            (self.forward_knee_volts, self.forward_siemens)
        } else {
            (0.0, self.leakage_siemens)
        };
        let current_amps = self.leakage_siemens * knee + (volts - knee) * slope;
        if !current_amps.is_finite() {
            return Err(Error::InvalidSample);
        }
        Ok(OperatingPoint {
            current_amps,
            differential_siemens: slope,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TripKind {
    Fuse,
    ManualResetBreaker,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overcurrent {
    kind: TripKind,
    continuous_amps: f64,
    trip_amp_squared_seconds: f64,
    cooling_seconds: f64,
    on_siemens: f64,
    thermal_load: f64,
    open: bool,
}

impl Overcurrent {
    /// Create a closed, cold protection device. The thermal load integrates
    /// excess squared current with exponential cooling.
    pub fn new(
        kind: TripKind,
        continuous_amps: f64,
        trip_amp_squared_seconds: f64,
        cooling_seconds: f64,
        on_siemens: f64,
    ) -> Result<Self, Error> {
        if !continuous_amps.is_finite()
            || continuous_amps < 0.0
            || [trip_amp_squared_seconds, cooling_seconds, on_siemens]
                .iter()
                .any(|&value| !value.is_finite() || value <= 0.0)
        {
            return Err(Error::InvalidParameters);
        }
        Ok(Self {
            kind,
            continuous_amps,
            trip_amp_squared_seconds,
            cooling_seconds,
            on_siemens,
            thermal_load: 0.0,
            open: false,
        })
    }

    pub fn conductance(self) -> f64 {
        if self.open {
            0.0
        } else {
            self.on_siemens
        }
    }

    /// Commit one interval with the given constant branch current. Returns
    /// true when the device opens during the interval.
    pub fn advance(&mut self, current_amps: f64, seconds: f64) -> Result<bool, Error> {
        if !current_amps.is_finite() || !seconds.is_finite() || seconds < 0.0 {
            return Err(Error::InvalidSample);
        }
        if seconds == 0.0 {
            return Ok(false);
        }
        let excess_current_squared = if self.open || current_amps.abs() <= self.continuous_amps {
            0.0
        } else {
            let current = current_amps.abs();
            (current - self.continuous_amps) * (current + self.continuous_amps)
        };
        let exponent = -seconds / self.cooling_seconds;
        let load = self.thermal_load * exponent.exp()
            + excess_current_squared * (self.cooling_seconds * -exponent.exp_m1());
        if !load.is_finite() {
            return Err(Error::InvalidSample);
        }
        self.thermal_load = load;
        let tripped = !self.open && load >= self.trip_amp_squared_seconds;
        self.open |= tripped;
        Ok(tripped)
    }

    /// Reclose an open manual breaker once its thermal load drops below the
    /// trip threshold. A fuse must be replaced.
    pub fn reset(&mut self) -> bool {
        if self.kind == TripKind::ManualResetBreaker
            && self.open
            && self.thermal_load < self.trip_amp_squared_seconds
        {
            self.open = false;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actuation_reverses_the_resting_contact_position() {
        let open = Contact::new(NormalState::NormallyOpen, 4.0, 0.0).unwrap();
        let closed = Contact::new(NormalState::NormallyClosed, 6.0, 0.25).unwrap();
        assert_eq!(
            (open.conductance(false), open.conductance(true)),
            (0.0, 4.0)
        );
        assert_eq!(
            (closed.conductance(false), closed.conductance(true)),
            (6.0, 0.25)
        );
    }

    #[test]
    fn asymmetric_clamp_preserves_current_direction_and_knee_continuity() {
        let clamp = Clamp::new(6.0, 1.0, 0.25, 2.0, 4.0).unwrap();
        assert_eq!(clamp.at_voltage(-6.0).unwrap().current_amps, -1.5);
        assert_eq!(
            clamp.at_voltage(-7.0),
            Ok(OperatingPoint {
                current_amps: -3.5,
                differential_siemens: 2.0,
            })
        );
        assert_eq!(clamp.at_voltage(1.0).unwrap().current_amps, 0.25);
        assert_eq!(clamp.at_voltage(2.0).unwrap().current_amps, 4.25);
        assert_eq!(clamp.at_voltage(f64::NAN), Err(Error::InvalidSample));
    }

    #[test]
    fn fuse_latches_and_breaker_requires_cooling_before_reset() {
        for kind in [TripKind::Fuse, TripKind::ManualResetBreaker] {
            let mut device = Overcurrent::new(kind, 1.0, 2.0, 1.0, 10.0).unwrap();
            assert!(!device.advance(1.0, 10.0).unwrap());
            assert_eq!(device.conductance(), 10.0);
            assert!(device.advance(-3.0, 1.0).unwrap());
            assert_eq!(device.conductance(), 0.0);
            assert!(!device.reset());
            assert!(!device.advance(0.0, 10.0).unwrap());
            assert_eq!(device.reset(), kind == TripKind::ManualResetBreaker);
        }
    }
}
