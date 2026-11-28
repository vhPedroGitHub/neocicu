//! Core electronic design model.
//!
//! Source-of-truth data structures shared by schematic, simulation, 3D,
//! persistence, MCP and CLI. Kept dependency-light and `serde`-friendly.

/// A complete design (project) model.
#[derive(Debug, Clone, Default)]
pub struct Model {
    pub name: String,
    pub components: Vec<Component>,
}

/// Kinds of circuit elements. Extended per tasks in Phase 1/4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentKind {
    Resistor,
    Capacitor,
    Inductor,
    VoltageSource,
    CurrentSource,
    Diode,
    BjtNpn,
    BjtPnp,
    MosfetN,
    MosfetP,
    OpAmp,
    Microcontroller,
    LogicGate,
    Connector,
    Other,
}

/// A placed component instance.
#[derive(Debug, Clone)]
pub struct Component {
    pub reference: String,
    pub kind: ComponentKind,
    pub value: String,
}

impl Model {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            components: Vec::new(),
        }
    }

    pub fn add_component(&mut self, reference: &str, kind: ComponentKind, value: &str) {
        self.components.push(Component {
            reference: reference.to_string(),
            kind,
            value: value.to_string(),
        });
    }

    pub fn component_count(&self) -> usize {
        self.components.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_components() {
        let mut m = Model::new("t");
        m.add_component("R1", ComponentKind::Resistor, "1k");
        m.add_component("C1", ComponentKind::Capacitor, "100n");
        assert_eq!(m.component_count(), 2);
        assert_eq!(m.components[0].reference, "R1");
    }
}
