//! Seeded, bounded series/parallel networks with independent analytical oracles.
use std::collections::BTreeMap;

use neocicu_model::netlist::{ComponentRef, Design, Endpoint, NetId, NetRef, Scoped, Sheet};
use neocicu_model::{Component, ComponentKind, Parameter, Pin, PinKind, Unit};
use neocicu_sim_core::dc::{self, OperatingPoint, Terminals};

const SEED: u64 = 0x0540_09dc;

fn component(id: &str) -> ComponentRef {
    Scoped {
        path: vec![],
        local: id.into(),
    }
}

fn node(id: &str) -> NetId {
    if id == "0" {
        NetId::Ground
    } else {
        NetId::Explicit(NetRef {
            path: vec![],
            local: id.into(),
        })
    }
}

#[derive(Debug)]
struct Case {
    voltage: f64,
    branches: Vec<Vec<f64>>,
}

// Fixed wrapping arithmetic ensures the cases do not depend on a random crate,
// OS entropy, or the platform's default RNG implementation.
fn next(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *state >> 32
}

fn cases() -> Vec<Case> {
    let mut state = SEED;
    (0..128)
        .map(|index| {
            let branches = (0..1 + next(&mut state) % 4)
                .map(|_| {
                    (0..1 + next(&mut state) % 5)
                        .map(|_| 100.0 + (next(&mut state) % 9901) as f64)
                        .collect()
                })
                .collect();
            let magnitude = 0.5 + (next(&mut state) % 240) as f64 / 10.0;
            Case {
                voltage: if index % 2 == 0 {
                    magnitude
                } else {
                    -magnitude
                },
                branches,
            }
        })
        .collect()
}

fn net(branch: usize, position: usize, length: usize, permuted: bool) -> String {
    if position == 0 {
        "supply".into()
    } else if position == length {
        "0".into()
    } else if permuted {
        format!("z{:02}_{:02}", 9 - branch, 9 - position)
    } else {
        format!("n{branch:02}_{position:02}")
    }
}

fn resistor_id(branch: usize, position: usize, permuted: bool) -> String {
    if permuted {
        format!("r{:02}_{:02}", 9 - branch, 9 - position)
    } else {
        format!("r{branch:02}_{position:02}")
    }
}

fn solve(case: &Case, permuted: bool, voltage_scale: f64, resistance_scale: f64) -> OperatingPoint {
    let mut sheet = Sheet::default();
    let mut roles = BTreeMap::new();
    let mut add = |id: &str, kind: ComponentKind, value: f64, ends: [&str; 2]| {
        let (name, unit) = match kind {
            ComponentKind::Resistor => ("resistance", Unit::Ohm),
            ComponentKind::VoltageSource => ("voltage", Unit::Volt),
            _ => unreachable!(),
        };
        sheet.model.add(
            Component::new(id, kind, "")
                .with_pin(Pin::new("p", PinKind::Passive))
                .with_pin(Pin::new("n", PinKind::Passive))
                .with_parameter(Parameter::quantity(name, value, unit)),
        );
        roles.insert(
            component(id),
            Terminals {
                positive: "p".into(),
                negative: "n".into(),
            },
        );
        for (pin, end) in ["p", "n"].into_iter().zip(ends) {
            let declaration = sheet.nets.entry(end.into()).or_default();
            declaration.ground = end == "0";
            declaration.endpoints.push(Endpoint::pin(id, pin));
        }
    };
    add(
        "source",
        ComponentKind::VoltageSource,
        case.voltage * voltage_scale,
        ["supply", "0"],
    );
    for (b, branch) in case.branches.iter().enumerate() {
        for (i, resistance) in branch.iter().enumerate() {
            let left = net(b, i, branch.len(), permuted);
            let right = net(b, i + 1, branch.len(), permuted);
            // Reverse resistor terminals in the permuted representation.
            let ends = if permuted {
                [right.as_str(), left.as_str()]
            } else {
                [left.as_str(), right.as_str()]
            };
            add(
                &resistor_id(b, i, permuted),
                ComponentKind::Resistor,
                resistance * resistance_scale,
                ends,
            );
        }
    }
    if permuted {
        sheet.model.components.reverse();
        for c in &mut sheet.model.components {
            c.pins.reverse();
        }
        for n in sheet.nets.values_mut() {
            n.endpoints.reverse();
        }
    }
    let design = Design {
        sheets: BTreeMap::from([("main".into(), sheet)]),
        ..Design::default()
    };
    dc::solve(&design.flatten("main").unwrap(), &roles)
        .unwrap_or_else(|error| panic!("seed {SEED:#x}, case {case:?}: {error}"))
}

fn close(actual: f64, expected: f64, scale: f64, context: &str) {
    // These small, well-scaled networks have at most 20 resistors, each
    // 100..10000 ohms. The 1e-10 relative-to-circuit-scale bound leaves room
    // for accumulated f64 elimination roundoff, including near-zero results.
    let tolerance = 1e-10 * scale;
    assert!(
        actual.is_finite() && (actual - expected).abs() <= tolerance,
        "{context}: actual {actual:e}, expected {expected:e}, tolerance {tolerance:e}"
    );
}

#[test]
fn seeded_resistive_networks_obey_analytic_kirchhoff_and_symmetry_properties() {
    for (index, case) in cases().iter().enumerate() {
        let context = format!("seed {SEED:#x}, case {index}: {case:?}");
        let base = solve(case, false, 1.0, 1.0);
        let permuted = solve(case, true, 1.0, 1.0);
        let inverted = solve(case, false, -2.0, 1.0);
        let scaled_r = solve(case, false, 1.0, 4.0);
        let voltage_scale = case.voltage.abs();
        // The maximum possible total current is four branches at 100 ohms.
        let current_scale = 4.0 * voltage_scale / 100.0;
        let mut total = 0.0;
        for (b, branch) in case.branches.iter().enumerate() {
            let branch_current = case.voltage / branch.iter().sum::<f64>();
            total += branch_current;
            let mut expected_voltage = case.voltage;
            let mut loop_drop = 0.0;
            for (i, resistance) in branch.iter().enumerate() {
                let label = format!("{context}, branch {b}, resistor {i}");
                let id = component(&resistor_id(b, i, false));
                let perm_id = component(&resistor_id(b, i, true));
                let left = node(&net(b, i, branch.len(), false));
                let right = node(&net(b, i + 1, branch.len(), false));
                let perm_left = node(&net(b, i, branch.len(), true));
                let current = base.branch_currents[&id];
                close(current, branch_current, current_scale, &label);
                close(
                    base.node_voltages[&left],
                    expected_voltage,
                    voltage_scale,
                    &label,
                );
                close(
                    permuted.node_voltages[&perm_left],
                    base.node_voltages[&left],
                    voltage_scale,
                    &label,
                );
                close(
                    permuted.branch_currents[&perm_id],
                    -current,
                    current_scale,
                    &label,
                );
                close(
                    inverted.node_voltages[&left],
                    -2.0 * base.node_voltages[&left],
                    2.0 * voltage_scale,
                    &label,
                );
                close(
                    inverted.branch_currents[&id],
                    -2.0 * current,
                    2.0 * current_scale,
                    &label,
                );
                close(
                    scaled_r.node_voltages[&left],
                    base.node_voltages[&left],
                    voltage_scale,
                    &label,
                );
                close(
                    scaled_r.branch_currents[&id],
                    current / 4.0,
                    current_scale,
                    &label,
                );
                let drop = base.node_voltages[&left] - base.node_voltages[&right];
                close(drop, current * resistance, voltage_scale, &label);
                loop_drop += drop;
                expected_voltage -= branch_current * resistance;
                if i + 1 < branch.len() {
                    let next_id = component(&resistor_id(b, i + 1, false));
                    close(
                        current - base.branch_currents[&next_id],
                        0.0,
                        current_scale,
                        &label,
                    );
                }
            }
            close(loop_drop, case.voltage, voltage_scale, &context);
        }
        let source = base.branch_currents[&component("source")];
        close(source, -total, current_scale, &context);
        close(source + total, 0.0, current_scale, &context);
        close(
            base.node_voltages[&NetId::Ground],
            0.0,
            voltage_scale,
            &context,
        );
        close(base.max_kcl_residual_amps, 0.0, current_scale, &context);
        close(
            base.max_voltage_residual_volts,
            0.0,
            voltage_scale,
            &context,
        );
    }
}
