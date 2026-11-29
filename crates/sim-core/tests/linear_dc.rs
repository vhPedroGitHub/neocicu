use std::collections::BTreeMap;

use neocicu_model::netlist::{
    ComponentRef, Design, Endpoint, NetId, NetRef, Scoped, Sheet, Terminal,
};
use neocicu_model::{Component, ComponentKind, Parameter, ParameterValue, Pin, PinKind, Unit};
use neocicu_sim_core::dc::{self, Backend, DcError, OperatingPoint, Terminals};

use ComponentKind::{CurrentSource, Resistor, VoltageSource};

#[derive(Default)]
struct Circuit {
    sheet: Sheet,
    roles: BTreeMap<ComponentRef, Terminals>,
}

impl Circuit {
    fn add(&mut self, id: &str, kind: ComponentKind, value: f64, to: [&str; 2]) {
        let (parameter, unit) = match kind {
            Resistor => ("resistance", Unit::Ohm),
            VoltageSource => ("voltage", Unit::Volt),
            CurrentSource => ("current", Unit::Ampere),
            _ => unreachable!(),
        };
        self.sheet.model.add(
            Component::new(id, kind, "ignored display value")
                .with_pin(Pin::new("a", PinKind::Passive))
                .with_pin(Pin::new("z", PinKind::Passive))
                .with_parameter(Parameter::quantity(parameter, value, unit)),
        );
        // The positive role is intentionally neither first on the component
        // nor first lexicographically.
        self.roles.insert(
            component(id),
            Terminals {
                positive: "z".into(),
                negative: "a".into(),
            },
        );
        for (pin, name) in ["z", "a"].into_iter().zip(to) {
            if !name.is_empty() {
                let entry = self.sheet.nets.entry(name.into()).or_default();
                entry.ground = name == "0";
                entry.endpoints.push(Endpoint::pin(id, pin));
            }
        }
    }

    fn ground_only_net(&mut self) {
        self.sheet.junctions.insert("ref".into());
        let ground = self.sheet.nets.entry("0".into()).or_default();
        ground.ground = true;
        ground
            .endpoints
            .push(Terminal::Junction("ref".into()).into());
    }

    fn solve(&self) -> Result<OperatingPoint, DcError> {
        let design = design(self.sheet.clone());
        dc::solve(&design.flatten("main").unwrap(), &self.roles)
    }
}

fn design(sheet: Sheet) -> Design {
    Design {
        sheets: BTreeMap::from([("main".into(), sheet)]),
        ..Design::default()
    }
}

fn component(id: &str) -> ComponentRef {
    Scoped {
        path: vec![],
        local: id.into(),
    }
}

fn node(id: &str) -> NetId {
    NetId::Explicit(NetRef {
        path: vec![],
        local: id.into(),
    })
}

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "actual {actual:e}, expected {expected:e} ± {tolerance:e}"
    );
}

#[test]
fn solves_divider_fixture_with_kirchhoff_and_reproducible_order() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/divider/expected.json"
    ))
    .unwrap();
    let number = |group: &str, key: &str| fixture[group][key]["value"].as_f64().unwrap();
    let tol = &fixture["tolerances"]["analytic_vs_numeric"];
    let voltage_tol = tol["voltage_abs"].as_f64().unwrap();
    let current_tol = tol["current_abs"].as_f64().unwrap();
    let mut c = Circuit::default();
    // Topology transcribed from divider.cir; the test is not a SPICE parser.
    c.add("V1", VoltageSource, number("parameters", "V1"), ["in", "0"]);
    c.add("R2", Resistor, number("parameters", "R2"), ["out", "0"]);
    c.add("R1", Resistor, number("parameters", "R1"), ["in", "out"]);
    c.sheet.junctions.insert("unattached".into());
    c.sheet.nets.entry("unused".into()).or_default().endpoints =
        vec![Terminal::Junction("unattached".into()).into()];

    let point = c.solve().unwrap();
    assert_eq!(
        point.node_voltages.keys().cloned().collect::<Vec<_>>(),
        [NetId::Ground, node("in"), node("out")]
    );
    assert_eq!(
        point.branch_currents.keys().cloned().collect::<Vec<_>>(),
        [component("R1"), component("R2"), component("V1")]
    );
    assert_eq!(point.node_voltages[&NetId::Ground], 0.0);
    let vi = point.node_voltages[&node("in")];
    let vo = point.node_voltages[&node("out")];
    let i1 = point.branch_currents[&component("R1")];
    let i2 = point.branch_currents[&component("R2")];
    let iv = point.branch_currents[&component("V1")];
    close(vi, number("analytical", "V(in)"), voltage_tol);
    close(vo, number("analytical", "V(out)"), voltage_tol);
    close(i1, number("analytical", "I(R1)"), current_tol);
    close(i2, number("analytical", "I(R2)"), current_tol);
    close(iv, -number("analytical", "I_source"), current_tol);
    close(iv + i1, 0.0, current_tol); // KCL, input node
    close(i2 - i1, 0.0, current_tol); // KCL, output node
    close(
        i1 * number("parameters", "R1") + i2 * number("parameters", "R2"),
        vi,
        voltage_tol,
    ); // KVL, closed loop
    close(point.max_kcl_residual_amps, 0.0, current_tol);
    close(point.max_voltage_residual_volts, 0.0, voltage_tol);

    c.sheet.model.components.reverse();
    for instance in &mut c.sheet.model.components {
        instance.pins.reverse();
    }
    for declaration in c.sheet.nets.values_mut() {
        declaration.endpoints.reverse();
        declaration.name = Some("renamed".into());
    }
    assert_eq!(c.solve().unwrap(), point);
}

#[test]
fn solves_norton_fixture_with_independent_analytic_reference() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/norton/expected.json")).unwrap();
    let number = |group: &str, key: &str| fixture[group][key]["value"].as_f64().unwrap();
    let tol = &fixture["tolerances"]["analytic_vs_numeric"];
    let voltage_tol = tol["voltage_abs"].as_f64().unwrap();
    let current_tol = tol["current_abs"].as_f64().unwrap();
    let power_tol = tol["power_abs"].as_f64().unwrap();
    let mut c = Circuit::default();
    // Topology and polarities transcribed from norton.cir; this test is not a
    // SPICE parser, and the expected values are independent nodal analysis.
    c.add("I1", CurrentSource, number("parameters", "I1"), ["0", "a"]);
    c.add("R1", Resistor, number("parameters", "R1"), ["a", "b"]);
    c.add("R2", Resistor, number("parameters", "R2"), ["a", "0"]);
    c.add("R3", Resistor, number("parameters", "R3"), ["b", "0"]);

    let design = design(c.sheet.clone());
    let flat = design.flatten("main").unwrap();
    let r1 = number("parameters", "R1");
    let r2 = number("parameters", "R2");
    let r3 = number("parameters", "R3");
    for backend in [Backend::Sparse, Backend::Dense] {
        let point = dc::solve_with_backend(&flat, &c.roles, backend).unwrap();
        let va = point.node_voltages[&node("a")];
        let vb = point.node_voltages[&node("b")];
        let i1 = point.branch_currents[&component("R1")];
        let i2 = point.branch_currents[&component("R2")];
        let i3 = point.branch_currents[&component("R3")];
        let source = point.branch_currents[&component("I1")];
        close(va, number("analytical", "V(a)"), voltage_tol);
        close(vb, number("analytical", "V(b)"), voltage_tol);
        close(i1, number("analytical", "I(R1)"), current_tol);
        close(i2, number("analytical", "I(R2)"), current_tol);
        close(i3, number("analytical", "I(R3)"), current_tol);
        close(source, number("analytical", "I_source"), current_tol);
        close(i1 + i2 - source, 0.0, current_tol); // KCL, node a (source injects)
        close(i3 - i1, 0.0, current_tol); // KCL, node b
        close(i1 * r1 + i3 * r3 - va, 0.0, voltage_tol); // KVL, a -> b -> 0
        close(i2 * r2 - va, 0.0, voltage_tol); // KVL, a -> 0
        close(
            i1 * i1 * r1 + i2 * i2 * r2 + i3 * i3 * r3,
            number("analytical", "P_total"),
            power_tol,
        );
        close(va * source, number("analytical", "P_total"), power_tol);
        close(point.max_kcl_residual_amps, 0.0, current_tol);
        close(point.max_voltage_residual_volts, 0.0, voltage_tol);
    }
}

#[test]
fn current_source_with_two_live_terminals_and_voltage_source() {
    let mut c = Circuit::default();
    c.add("I", CurrentSource, 0.003, ["b", "a"]);
    c.add("V", VoltageSource, -2.0, ["b", "a"]);
    c.add("Ra", Resistor, 1000.0, ["a", "0"]);
    c.add("Rb", Resistor, 1000.0, ["b", "0"]);
    let point = c.solve().unwrap();
    close(point.node_voltages[&node("a")], 1.0, 1e-12);
    close(point.node_voltages[&node("b")], -1.0, 1e-12);
    close(point.branch_currents[&component("I")], 0.003, 1e-14);
    close(point.branch_currents[&component("V")], -0.002, 1e-14);
    close(point.max_kcl_residual_amps, 0.0, 1e-14);
    close(point.max_voltage_residual_volts, 0.0, 1e-12);
}

#[test]
fn ideal_sources_with_no_conductance_require_pivoting() {
    let mut c = Circuit::default();
    c.add("V2", VoltageSource, 5.0, ["0", "b"]);
    c.add("V1", VoltageSource, 3.0, ["a", "0"]);
    c.add("I", CurrentSource, -0.002, ["b", "a"]);
    let p = c.solve().unwrap();
    assert_eq!(p.node_voltages[&node("a")], 3.0);
    assert_eq!(p.node_voltages[&node("b")], -5.0);
    assert_eq!(p.branch_currents[&component("V1")], -0.002);
    assert_eq!(p.branch_currents[&component("V2")], -0.002);
}

#[test]
fn current_source_and_small_conductance_do_not_need_absolute_pivot_floor() {
    let mut c = Circuit::default();
    c.add("I", CurrentSource, 2e-20, ["0", "a"]);
    c.add("R", Resistor, 1e20, ["a", "0"]);
    let p = c.solve().unwrap();
    close(p.node_voltages[&node("a")], 2.0, 1e-12);
    close(p.branch_currents[&component("R")], 2e-20, 1e-32);
}

#[test]
fn reports_the_measured_kcl_roundoff() {
    let mut c = Circuit::default();
    c.add("V", VoltageSource, 1.0, ["in", "0"]);
    c.add("R1", Resistor, 1.0, ["in", "out"]);
    c.add("R2", Resistor, 2.0, ["out", "0"]);
    let p = c.solve().unwrap();
    let i1 = p.branch_currents[&component("R1")];
    let i2 = p.branch_currents[&component("R2")];
    let source = p.branch_currents[&component("V")];
    let imbalance = (i1 + source)
        .abs()
        .max((i2 - i1).abs())
        .max((i2 + source).abs());
    assert!(imbalance > 0.0 && imbalance < 1e-14);
    assert_eq!(p.max_kcl_residual_amps, imbalance);
}

#[test]
fn diagnoses_missing_ground_and_unconnected_pin() {
    let mut c = Circuit::default();
    c.add("R", Resistor, 1.0, ["a", "0"]);
    let ground = c.sheet.nets.get_mut("0").unwrap();
    ground.ground = false;
    ground.name = Some("GND".into());
    assert_eq!(c.solve(), Err(DcError::MissingGround));

    c.sheet.nets.remove("0");
    c.ground_only_net();
    assert_eq!(
        c.solve(),
        Err(DcError::UnconnectedPin {
            component: component("R"),
            pin: "a".into(),
        })
    );
}

#[test]
fn diagnoses_invalid_adapter_inputs() {
    let mut c = Circuit::default();
    c.add("R", Resistor, 0.0, ["a", "0"]);
    assert_eq!(c.solve(), Err(DcError::InvalidResistance(component("R"))));
    c.sheet.model.components[0].parameters[0].unit = Unit::Volt;
    assert_eq!(
        c.solve(),
        Err(DcError::InvalidParameter {
            component: component("R"),
            parameter: "resistance",
            unit: Unit::Ohm,
        })
    );
    c.roles.get_mut(&component("R")).unwrap().positive = "a".into();
    assert_eq!(c.solve(), Err(DcError::InvalidTerminals(component("R"))));
    let pair = c.roles.remove(&component("R")).unwrap();
    c.roles.insert(component("typo"), pair);
    assert_eq!(c.solve(), Err(DcError::UnknownComponent(component("typo"))));
    c.roles.clear();
    assert_eq!(c.solve(), Err(DcError::MissingTerminals(component("R"))));
    c.sheet.model.components[0].kind = ComponentKind::Capacitor;
    assert_eq!(
        c.solve(),
        Err(DcError::UnsupportedKind {
            component: component("R"),
            kind: ComponentKind::Capacitor,
        })
    );
}

#[test]
fn rejects_nonfinite_input_and_arithmetic_overflow() {
    let mut c = Circuit::default();
    c.add("I", CurrentSource, f64::NAN, ["0", "a"]);
    assert!(matches!(c.solve(), Err(DcError::InvalidParameter { .. })));
    c.sheet.model.components[0].parameters[0].value = ParameterValue::Number(f64::MAX);
    c.add("R", Resistor, 1000.0, ["a", "0"]);
    assert_eq!(c.solve(), Err(DcError::NonFiniteArithmetic));
}

#[test]
fn diagnoses_floating_networks_and_redundant_or_conflicting_constraints() {
    let mut floating = Circuit::default();
    floating.ground_only_net();
    floating.add("R", Resistor, 100.0, ["a", "b"]);
    assert!(matches!(floating.solve(), Err(DcError::Singular { .. })));
    floating.add("Rleak", Resistor, 1e20, ["b", "0"]);
    assert!(matches!(floating.solve(), Err(DcError::Singular { .. })));

    for second_voltage in [1.0, 2.0] {
        let mut parallel = Circuit::default();
        parallel.add("V1", VoltageSource, 1.0, ["a", "0"]);
        parallel.add("V2", VoltageSource, second_voltage, ["a", "0"]);
        assert!(matches!(parallel.solve(), Err(DcError::Singular { .. })));
    }
}

#[test]
fn ground_only_and_same_net_branches() {
    let mut c = Circuit::default();
    c.ground_only_net();
    assert_eq!(
        c.solve().unwrap().node_voltages,
        BTreeMap::from([(NetId::Ground, 0.0)])
    );
    c.add("R", Resistor, 1.0, ["0", "0"]);
    c.add("I", CurrentSource, 1.0, ["0", "0"]);
    let p = c.solve().unwrap();
    assert_eq!(p.branch_currents[&component("R")], 0.0);
    assert_eq!(p.branch_currents[&component("I")], 1.0);
    assert_eq!(p.max_kcl_residual_amps, 0.0);
    c.add("V", VoltageSource, 0.0, ["0", "0"]);
    assert_eq!(c.solve(), Err(DcError::Singular { column: 0 }));
}

#[test]
#[ignore = "manual release-mode timing; run with --ignored --nocapture"]
fn ladder_baseline() {
    use std::{hint::black_box, time::Instant};

    for (nodes, samples) in [(64, 31), (256, 21), (1024, 11)] {
        let mut c = Circuit::default();
        c.add("V1", VoltageSource, 1.0, ["n0000", "0"]);
        for i in 0..nodes {
            let left = format!("n{i:04}");
            let right = if i + 1 == nodes {
                "0".into()
            } else {
                format!("n{:04}", i + 1)
            };
            c.add(&format!("R{i:04}"), Resistor, 1000.0, [&left, &right]);
        }
        let design = design(c.sheet);
        let flat = design.flatten("main").unwrap();
        let warmup = dc::solve(&flat, &c.roles).unwrap();
        close(
            warmup.node_voltages[&node(&format!("n{:04}", nodes / 2))],
            0.5,
            1e-9,
        );
        let mut times: Vec<_> = (0..samples)
            .map(|_| {
                let start = Instant::now();
                let point = black_box(dc::solve(black_box(&flat), black_box(&c.roles)).unwrap());
                let elapsed = start.elapsed();
                drop(point);
                elapsed
            })
            .collect();
        times.sort_unstable();
        println!(
            "{nodes} non-ground nodes + 1 source: median {:?} ({samples} solves)",
            times[samples / 2]
        );
    }
}
