//! Simulation engine.
//!
//! Linear DC operating points are available via [`dc`]. An additive
//! experimental nonlinear DC slice is available via [`nonlinear`]; physical
//! transient, AC and mixed-signal analyses are not implemented yet.

pub mod dc;
#[path = "digital/lib.rs"]
pub mod digital;
pub mod nonlinear;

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
