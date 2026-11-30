//! Simulation engine.
//!
//! Linear DC operating points are available via [`dc`], with an additive
//! nonlinear DC slice in [`nonlinear`] and operating-point sweeps in
//! [`dc_analysis`]. Linear small-signal AC analysis is available via [`ac`];
//! a bounded linear R/C/L transient slice is available via [`transient`].

pub mod dc;
pub mod dc_analysis;
pub mod ac;
pub mod instruments;
pub mod mixed_signal;
pub mod gpu;
#[path = "digital/lib.rs"]
pub mod digital;
pub mod digital_bridge;
pub mod nonlinear;
pub mod parasitics;
pub mod statistical;
pub mod spice;
pub mod thermal;
pub mod testbench;
pub mod transient;

/// Entry point for running simulations.
#[derive(Debug, Clone, Default)]
pub struct Simulator {
    pub realtime: bool,
}

impl Simulator {
    pub fn new() -> Self {
        Self { realtime: false }
    }

    pub fn name(&self) -> &'static str {
        "neocicu-sim-core"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructs() {
        assert_eq!(Simulator::new().name(), "neocicu-sim-core");
    }
}
