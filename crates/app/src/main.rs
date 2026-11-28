//! Neocicu desktop app entry point.
//!
//! Scaffold: a real egui/wgpu app is wired in task T-101. For now this binary
//! proves the workspace links against the core crates and reports version info.

fn main() {
    println!(
        "Neocicu {} — open-source, agent-native electronics design",
        version()
    );
    println!("GUI (egui + wgpu) is added in task T-101. See tasks/ and PLAN.md.");

    // Touch the core crates so the scaffold proves cross-crate linkage.
    let mut model = neocicu_model::Model::new("demo");
    model.add_component("R1", neocicu_model::ComponentKind::Resistor, "1k");
    let project = neocicu_schematic::Schematic::from_model(&model);
    println!("scaffold components: {}", project.component_count());

    let sim = neocicu_sim_core::Simulator::new();
    println!("simulator ready: {}", sim.name());
    println!("persistence format: {}", neocicu_persistence::FORMAT_ID);
    println!("mcu backends: {}", neocicu_mcu::backend_count());
    println!("3d units: {}", neocicu_d3::units_label());
}

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::version;

    #[test]
    fn version_is_non_empty() {
        assert!(!version().is_empty());
    }
}
