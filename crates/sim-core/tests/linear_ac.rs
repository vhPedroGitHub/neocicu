use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::hint::black_box;
use std::time::Instant;

use neocicu_model::netlist::{ComponentRef, Design, Endpoint, NetId, NetRef, Scoped, Sheet};
use neocicu_model::{Component, ComponentKind, Pin, PinKind};
use neocicu_sim_core::ac::{self, AcError, Complex, Prepared, Solution, Value};
use neocicu_sim_core::dc::{DcError, Terminals};

use ComponentKind::{Capacitor, CurrentSource, Inductor, Resistor, VoltageSource};

#[derive(Default)]
struct Circuit {
    sheet: Sheet,
    terminals: BTreeMap<ComponentRef, Terminals>,
    values: BTreeMap<ComponentRef, Value>,
}

impl Circuit {
    fn add(&mut self, id: &str, kind: ComponentKind, p: &str, m: &str, value: Value) {
        self.sheet.model.add(
            Component::new(id, kind, "unused")
                .with_pin(Pin::new("m", PinKind::Passive))
                .with_pin(Pin::new("p", PinKind::Passive)),
        );
        self.terminals.insert(
            component(id),
            Terminals {
                positive: "p".into(),
                negative: "m".into(),
            },
        );
        self.values.insert(component(id), value);
        for (pin, net) in [("p", p), ("m", m)] {
            let entry = self.sheet.nets.entry(net.into()).or_default();
            entry.ground = net == "g";
            entry.endpoints.push(Endpoint::pin(id, pin));
        }
    }

    fn design(&self) -> Design {
        Design {
            sheets: BTreeMap::from([("main".into(), self.sheet.clone())]),
            ..Design::default()
        }
    }

    fn prepare(&self) -> Prepared {
        Prepared::new(&self.design().flatten("main").unwrap(), &self.terminals).unwrap()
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

fn close(actual: Complex, re: f64, im: f64) {
    let expected = Complex::new(re, im);
    assert!(
        (actual - expected).norm() < 1e-12,
        "{actual:?} vs {expected:?}"
    );
}

fn residuals(result: &Solution) {
    assert_eq!(result.node_voltages[&NetId::Ground], Complex::default());
    assert!(result.max_kcl_residual_amps < 1e-12);
    assert!(result.max_voltage_residual_volts < 1e-12);
}

#[test]
fn series_rlc_reuses_topology_across_frequency_and_all_value_kinds() {
    let mut c = Circuit::default();
    c.add(
        "v",
        VoltageSource,
        "in",
        "g",
        Value::Voltage(Complex::new(3.0, 4.0)),
    );
    c.add("r", Resistor, "in", "a", Value::Resistance(2.0));
    c.add("l", Inductor, "a", "out", Value::Inductance(2.0));
    c.add("c", Capacitor, "out", "g", Value::Capacitance(1.0));
    let prepared = c.prepare();

    // At 1 rad/s, Z = 2 + j(2 - 1) = 2 + j and I = (3 + 4j)/Z = 2 + j.
    let frequency = 1.0 / TAU;
    let first = prepared.solve(frequency, &c.values).unwrap();
    for id in ["r", "l", "c"] {
        close(first.branch_currents[&component(id)], 2.0, 1.0);
    }
    close(first.branch_currents[&component("v")], -2.0, -1.0);
    close(first.node_voltages[&node("a")], -1.0, 2.0);
    close(first.node_voltages[&node("out")], 1.0, -2.0);
    residuals(&first);

    // At 2 rad/s, Z = 4 + j(1 - 2) = 4 - j and I = (7 - 6j)/Z = 2 - j.
    let mut changed = c.values.clone();
    changed.insert(component("r"), Value::Resistance(4.0));
    changed.insert(component("c"), Value::Capacitance(0.25));
    changed.insert(component("l"), Value::Inductance(0.5));
    changed.insert(component("v"), Value::Voltage(Complex::new(7.0, -6.0)));
    let second = prepared.solve(2.0 * frequency, &changed).unwrap();
    close(second.branch_currents[&component("l")], 2.0, -1.0);
    close(second.node_voltages[&node("out")], -2.0, -4.0);
    residuals(&second);

    // At DC the series capacitor opens, current vanishes, and the
    // inductor imposes zero voltage drop.
    let dc = prepared.solve(0.0, &c.values).unwrap();
    close(dc.branch_currents[&component("l")], 0.0, 0.0);
    close(dc.node_voltages[&node("out")], 3.0, 4.0);
    residuals(&dc);
    assert_eq!(prepared.solve(frequency, &c.values).unwrap(), first);
}

#[test]
fn current_source_drives_rc_with_both_terminals_off_ground() {
    let mut c = Circuit::default();
    c.add(
        "i",
        CurrentSource,
        "a",
        "b",
        Value::Current(Complex::new(2.0, 2.0)),
    );
    c.add("r", Resistor, "a", "g", Value::Resistance(2.0));
    c.add("c", Capacitor, "b", "g", Value::Capacitance(0.5));
    let flat_design = c.design();
    let flat = flat_design.flatten("main").unwrap();
    let result = ac::solve(&flat, &c.terminals, 1.0 / TAU, &c.values).unwrap();
    close(result.node_voltages[&node("a")], -4.0, -4.0);
    close(result.node_voltages[&node("b")], 4.0, -4.0);
    close(result.branch_currents[&component("r")], -2.0, -2.0);
    close(result.branch_currents[&component("c")], 2.0, 2.0);
    residuals(&result);
}

#[test]
fn exact_lc_resonance_is_singular_and_does_not_poison_prepared_topology() {
    let mut c = Circuit::default();
    c.add(
        "i",
        CurrentSource,
        "g",
        "out",
        Value::Current(Complex::new(1.0, 0.0)),
    );
    c.add("l", Inductor, "out", "g", Value::Inductance(1.0));
    c.add("c", Capacitor, "out", "g", Value::Capacitance(1.0));
    let prepared = c.prepare();
    assert!(matches!(
        prepared.solve(1.0 / TAU, &c.values),
        Err(AcError::Linear(DcError::Singular { .. }))
    ));
    let result = prepared.solve(2.0 / TAU, &c.values).unwrap();
    // Y = j(2 - 1/2) and V = 1/Y.
    close(result.node_voltages[&node("out")], 0.0, -2.0 / 3.0);
    close(result.branch_currents[&component("l")], -1.0 / 3.0, 0.0);
    residuals(&result);
}

#[test]
fn complex_pivots_scale_without_squaring_large_or_small_coefficients() {
    for scale in [1e-200, 1e200] {
        let mut c = Circuit::default();
        c.add(
            "i",
            CurrentSource,
            "g",
            "out",
            Value::Current(Complex::new(scale, scale)),
        );
        c.add("r", Resistor, "out", "g", Value::Resistance(scale.recip()));
        c.add("c", Capacitor, "out", "g", Value::Capacitance(scale));
        // I = scale(1+j) A and Y = scale(1+j) S.
        let result = c.prepare().solve(1.0 / TAU, &c.values).unwrap();
        close(result.node_voltages[&node("out")], 1.0, 0.0);
        assert!(result.max_kcl_residual_amps / scale < 1e-12);
    }
}

#[test]
fn validates_numeric_inputs_before_factorization() {
    let mut c = Circuit::default();
    c.add("r", Resistor, "out", "g", Value::Resistance(1.0));
    let prepared = c.prepare();
    for hz in [-1.0, f64::NAN, f64::INFINITY, f64::MAX] {
        assert_eq!(
            prepared.solve(hz, &c.values),
            Err(AcError::InvalidFrequency)
        );
    }
    let r = component("r");
    assert_eq!(
        prepared.solve(1.0, &BTreeMap::new()),
        Err(AcError::MissingValue(r.clone()))
    );
    for value in [
        Value::Capacitance(1.0),
        Value::Resistance(0.0),
        Value::Resistance(f64::NAN),
    ] {
        assert_eq!(
            prepared.solve(1.0, &BTreeMap::from([(r.clone(), value)])),
            Err(AcError::InvalidValue(r.clone()))
        );
    }
    let extra = component("extra");
    c.values.insert(extra.clone(), Value::Resistance(1.0));
    assert_eq!(
        prepared.solve(1.0, &c.values),
        Err(AcError::UnknownValue(extra))
    );
}

/// Independent shunt RC cells form a sparse diagonal MNA matrix. Each cell
/// is driven by 1+j A at 1 rad/s, so R=C=1 gives exactly 1 V.
#[test]
#[ignore = "manual release-mode prepared AC benchmark"]
fn benchmark_prepare_once() {
    let mut c = Circuit::default();
    for i in 0..1024 {
        let node = format!("n{i:04}");
        c.add(
            &format!("i{i:04}"),
            CurrentSource,
            "g",
            &node,
            Value::Current(Complex::new(1.0, 1.0)),
        );
        c.add(
            &format!("r{i:04}"),
            Resistor,
            &node,
            "g",
            Value::Resistance(1.0),
        );
        c.add(
            &format!("c{i:04}"),
            Capacitor,
            &node,
            "g",
            Value::Capacitance(1.0),
        );
    }
    let design = c.design();
    let flat = design.flatten("main").unwrap();
    let prepared = Prepared::new(&flat, &c.terminals).unwrap();
    let mut fresh = Vec::new();
    let mut reused = Vec::new();
    for trial in 0..21 {
        let hz = (1.0 + f64::from(trial % 2)) / TAU;
        let expected = if trial % 2 == 0 {
            (1.0, 0.0)
        } else {
            (0.6, -0.2)
        };
        // Alternate order so one mode does not always run on a warm cache.
        for prepare in [trial % 2 == 0, trial % 2 != 0] {
            let start = Instant::now();
            let result = black_box(if prepare {
                ac::solve(&flat, &c.terminals, hz, &c.values).unwrap()
            } else {
                prepared.solve(hz, &c.values).unwrap()
            });
            let elapsed = start.elapsed();
            if prepare {
                fresh.push(elapsed);
            } else {
                reused.push(elapsed);
            }
            for (net, voltage) in result.node_voltages {
                if net != NetId::Ground {
                    close(voltage, expected.0, expected.1);
                }
            }
        }
    }
    fresh.sort_unstable();
    reused.sort_unstable();
    println!(
        "1024 shunt RC cells, 21 samples: fresh {:.3} ms, prepared {:.3} ms",
        fresh[10].as_secs_f64() * 1e3,
        reused[10].as_secs_f64() * 1e3,
    );
}
