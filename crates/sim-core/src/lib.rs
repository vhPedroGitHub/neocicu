//! Simulation engine.
//!
//! Linear DC operating points are available via [`dc`] and single-frequency
//! linear phasor solving via [`ac`].

pub mod ac;
pub mod dc;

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
