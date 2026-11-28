//! Simulation engine.
//!
//! Scaffold. Real engine (tasks Phase 3): modified nodal analysis, Newton-
//! Raphson, adaptive transient, AC, noise, Monte-Carlo, temperature,
//! parasitics, event-driven digital, mixed-signal, real-time scheduling.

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
