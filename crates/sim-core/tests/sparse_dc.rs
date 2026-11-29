//! Independent numerical checks and a bounded dense/sparse benchmark for the
//! scaled-partial-pivot sparse DC factorization.
//!
//! Deliberately a separate integration target from `linear_dc.rs`: it uses
//! only the public `dc` API and its own circuit fixtures, so it does not
//! overlap with other in-flight test work on the original DC test file.

use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

use neocicu_model::netlist::{
    ComponentRef, Design, Endpoint, NetId, NetRef, Scoped, Sheet, Terminal,
};
use neocicu_model::{Component, ComponentKind, Parameter, Pin, PinKind, Unit};
use neocicu_sim_core::dc::{self, Backend, DcError, OperatingPoint, Terminals};

use ComponentKind::{CurrentSource, Resistor, VoltageSource};

const OHM: f64 = 1000.0;

#[derive(Default)]
struct Fixture {
    sheet: Sheet,
    terminals: BTreeMap<ComponentRef, Terminals>,
}

impl Fixture {
    /// Add a two-terminal device with an explicit (non-default) pin order.
    fn add(&mut self, id: &str, kind: ComponentKind, value: f64, plus: &str, minus: &str) {
        let (parameter, unit) = match kind {
            Resistor => ("resistance", Unit::Ohm),
            VoltageSource => ("voltage", Unit::Volt),
            CurrentSource => ("current", Unit::Ampere),
            other => panic!("unsupported fixture kind: {other:?}"),
        };
        self.sheet.model.add(
            Component::new(id, kind, "unused display value")
                .with_pin(Pin::new("n", PinKind::Passive))
                .with_pin(Pin::new("p", PinKind::Passive))
                .with_parameter(Parameter::quantity(parameter, value, unit)),
        );
        // The positive role is the second declared pin, so polarity cannot be
        // inferred from pin order by the adapter.
        self.terminals.insert(
            component(id),
            Terminals {
                positive: "p".into(),
                negative: "n".into(),
            },
        );
        for (pin, net) in [("p", plus), ("n", minus)] {
            let entry = self.sheet.nets.entry(net.into()).or_default();
            entry.ground = net == "0";
            entry.endpoints.push(Endpoint::pin(id, pin));
        }
    }

    fn solve(&self, backend: Backend) -> Result<OperatingPoint, DcError> {
        let design = design(self.sheet.clone());
        dc::solve_with_backend(&design.flatten("main").unwrap(), &self.terminals, backend)
    }

    fn flat(&self) -> (Design, BTreeMap<ComponentRef, Terminals>) {
        (design(self.sheet.clone()), self.terminals.clone())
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

fn close(actual: f64, expected: f64, tolerance: f64, context: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{context}: actual {actual:e}, expected {expected:e} ± {tolerance:e}"
    );
}

/// A chain of `n` equal resistors driven by a 1 V source; the far end is
/// grounded. Node i is at `1 - i/n` volts and every branch carries `1/(n*R)`.
fn ladder(n: usize) -> Fixture {
    let mut c = Fixture::default();
    c.add("drive", VoltageSource, 1.0, "n00000", "0");
    for i in 0..n {
        let right = if i + 1 == n {
            "0".into()
        } else {
            format!("n{:05}", i + 1)
        };
        c.add(
            &format!("r{i:05}"),
            Resistor,
            OHM,
            &format!("n{i:05}"),
            &right,
        );
    }
    c
}

/// A square grid: each node has a current source into ground and a shunt
/// resistor to ground. With I = 1/R every node sits at exactly 1 V and the
/// coupling resistors carry no current. Interior edges force elimination
/// fill, so this exercises the sparse factorization beyond a tridiagonal chain.
fn mesh(side: usize) -> Fixture {
    let mut c = Fixture::default();
    for i in 0..side * side {
        let net = format!("n{i:05}");
        c.add(&format!("i{i:05}"), CurrentSource, 1.0 / OHM, "0", &net);
        c.add(&format!("g{i:05}"), Resistor, OHM, &net, "0");
        if i % side + 1 < side {
            c.add(
                &format!("h{i:05}"),
                Resistor,
                OHM,
                &net,
                &format!("n{:05}", i + 1),
            );
        }
        if i + side < side * side {
            c.add(
                &format!("v{i:05}"),
                Resistor,
                OHM,
                &net,
                &format!("n{:05}", i + side),
            );
        }
    }
    c
}

fn max_difference(a: &OperatingPoint, b: &OperatingPoint) -> (f64, f64) {
    assert_eq!(a.node_voltages.len(), b.node_voltages.len());
    assert_eq!(a.branch_currents.len(), b.branch_currents.len());
    let voltage = a
        .node_voltages
        .iter()
        .map(|(key, &v)| (v - b.node_voltages[key]).abs())
        .fold(0.0_f64, f64::max);
    let current = a
        .branch_currents
        .iter()
        .map(|(key, &i)| (i - b.branch_currents[key]).abs())
        .fold(0.0_f64, f64::max);
    (voltage, current)
}

#[test]
fn ladder_matches_analytic_solution_and_dense_reference() {
    for n in [32, 256, 2048] {
        let c = ladder(n);
        let sparse = c.solve(Backend::Sparse).unwrap();
        let dense = c.solve(Backend::Dense).unwrap();
        let (dv, di) = max_difference(&sparse, &dense);
        close(dv, 0.0, 1e-10, "ladder sparse vs dense voltage");
        close(di, 0.0, 1e-14, "ladder sparse vs dense current");
        let branch_current = 1.0 / (n as f64 * OHM);
        for i in 0..n {
            close(
                sparse.node_voltages[&node(&format!("n{i:05}"))],
                1.0 - i as f64 / n as f64,
                1e-9,
                "ladder node voltage",
            );
            close(
                sparse.branch_currents[&component(&format!("r{i:05}"))],
                branch_current,
                1e-14,
                "ladder branch current",
            );
        }
        close(
            sparse.branch_currents[&component("drive")],
            -branch_current,
            1e-14,
            "source current",
        );
        close(sparse.max_kcl_residual_amps, 0.0, 1e-13, "KCL");
        close(sparse.max_voltage_residual_volts, 0.0, 1e-12, "KVL");
    }
}

#[test]
fn mesh_fill_matches_analytic_solution_and_dense_reference() {
    let c = mesh(8);
    let sparse = c.solve(Backend::Sparse).unwrap();
    let dense = c.solve(Backend::Dense).unwrap();
    let (dv, di) = max_difference(&sparse, &dense);
    close(dv, 0.0, 1e-12, "mesh sparse vs dense voltage");
    close(di, 0.0, 1e-15, "mesh sparse vs dense current");
    assert_eq!(sparse.node_voltages.len(), 65); // Ground plus 64 nodes.
    for i in 0..64 {
        close(
            sparse.node_voltages[&node(&format!("n{i:05}"))],
            1.0,
            1e-12,
            "mesh node voltage",
        );
    }
    for (id, &current) in &sparse.branch_currents {
        let local = id.local.as_str();
        let expected = if local.starts_with('i') || local.starts_with('g') {
            1.0 / OHM
        } else {
            0.0
        };
        close(current, expected, 1e-15, "mesh branch current");
    }
    close(sparse.max_kcl_residual_amps, 0.0, 1e-14, "KCL");
    close(sparse.max_voltage_residual_volts, 0.0, 1e-12, "KVL");
}

#[test]
fn scaled_pivoting_handles_extreme_row_scales() {
    let mut c = Fixture::default();
    c.add("v1", VoltageSource, 3.0, "a", "0");
    c.add("v2", VoltageSource, -5.0, "b", "0");
    c.add("i", CurrentSource, 0.002, "a", "b");
    // One node has a femtosiemens conductance, another a terasiemens one.
    c.add("tiny", Resistor, 1e15, "weak", "0");
    c.add("tiny_i", CurrentSource, 2e-15, "0", "weak");
    c.add("strong", Resistor, 1e-12, "strong", "0");
    c.add("strong_i", CurrentSource, 1e12, "0", "strong");
    let sparse = c.solve(Backend::Sparse).unwrap();
    let dense = c.solve(Backend::Dense).unwrap();
    let (dv, di) = max_difference(&sparse, &dense);
    close(dv, 0.0, 1e-11, "scaled pivot voltage");
    close(di, 0.0, 1e-13, "scaled pivot current");
    close(sparse.node_voltages[&node("a")], 3.0, 1e-12, "source a");
    close(sparse.node_voltages[&node("b")], -5.0, 1e-12, "source b");
    close(sparse.node_voltages[&node("weak")], 2.0, 1e-10, "weak node");
    close(
        sparse.node_voltages[&node("strong")],
        1.0,
        1e-10,
        "strong node",
    );
    close(
        sparse.branch_currents[&component("v1")],
        -0.002,
        1e-14,
        "source v1 current",
    );
}

#[test]
fn deterministic_random_networks_match_dense_reference() {
    // Seeded LCG: the same circuits are generated on every run, with no
    // external RNG dependency. Each case exercises different pivot orders and
    // fill patterns while staying well-conditioned enough for a tight check.
    let mut state = 0x5eed_1234_5678_9abc_u64;
    let mut next_unit = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        0.5 + ((state >> 11) as f64 / (1_u64 << 53) as f64)
    };

    for trial in 0..24 {
        let mut c = Fixture::default();
        for i in 0..16 {
            let net = format!("n{i:05}");
            c.add(
                &format!("i{trial}_{i}"),
                CurrentSource,
                next_unit(),
                "0",
                &net,
            );
            c.add(
                &format!("g{trial}_{i}"),
                Resistor,
                OHM * next_unit(),
                &net,
                "0",
            );
            if i % 4 + 1 < 4 {
                c.add(
                    &format!("h{trial}_{i}"),
                    Resistor,
                    OHM * next_unit(),
                    &net,
                    &format!("n{:05}", i + 1),
                );
            }
            if i + 4 < 16 {
                c.add(
                    &format!("v{trial}_{i}"),
                    Resistor,
                    OHM * next_unit(),
                    &net,
                    &format!("n{:05}", i + 4),
                );
            }
        }
        let sparse = c.solve(Backend::Sparse).unwrap();
        let dense = c.solve(Backend::Dense).unwrap();
        let (dv, di) = max_difference(&sparse, &dense);
        close(dv, 0.0, 1e-11, "random voltage agreement");
        close(di, 0.0, 1e-13, "random current agreement");
        close(sparse.max_kcl_residual_amps, 0.0, 1e-12, "random KCL");
    }
}

#[test]
fn singular_and_validation_errors_agree_across_backends() {
    // Floating subnetwork and conflicting ideal sources must be diagnosed
    // identically (including the pivot column) by both backends.
    let mut floating = Fixture::default();
    floating.add("r", Resistor, OHM, "a", "b");
    // An explicit ground with no attached device leaves a,b genuinely
    // floating; the circuit is singular rather than missing a ground.
    floating.sheet.junctions.insert("reference".into());
    let ground = floating.sheet.nets.entry("0".into()).or_default();
    ground.ground = true;
    ground
        .endpoints
        .push(Terminal::Junction("reference".into()).into());
    assert_eq!(
        floating.solve(Backend::Sparse),
        floating.solve(Backend::Dense)
    );
    assert!(matches!(
        floating.solve(Backend::Sparse),
        Err(DcError::Singular { .. })
    ));

    let mut conflicting = Fixture::default();
    conflicting.add("v1", VoltageSource, 2.0, "a", "0");
    conflicting.add("v2", VoltageSource, 1.0, "a", "0");
    let sparse_error = conflicting.solve(Backend::Sparse).unwrap_err();
    assert_eq!(sparse_error, conflicting.solve(Backend::Dense).unwrap_err());
    assert!(matches!(sparse_error, DcError::Singular { .. }));

    // Structural input errors are backend independent as well.
    let mut invalid = Fixture::default();
    invalid.add("bad", Resistor, OHM, "a", "0");
    invalid.sheet.nets.get_mut("0").unwrap().ground = false;
    assert_eq!(invalid.solve(Backend::Sparse), Err(DcError::MissingGround));
    assert_eq!(invalid.solve(Backend::Dense), Err(DcError::MissingGround));
    invalid.sheet.nets.get_mut("0").unwrap().ground = true;
    invalid.sheet.model.components[0].parameters[0].value =
        neocicu_model::ParameterValue::Number(0.0);
    assert_eq!(
        invalid.solve(Backend::Sparse),
        Err(DcError::InvalidResistance(component("bad")))
    );

    // Ground-only and same-net branches are well posed on both backends.
    let mut trivial = Fixture::default();
    trivial.add("r", Resistor, OHM, "0", "0");
    trivial.add("i", CurrentSource, 0.5, "0", "0");
    let point = trivial.solve(Backend::Sparse).unwrap();
    assert_eq!(point.node_voltages.len(), 1);
    assert_eq!(point.branch_currents[&component("i")], 0.5);
    assert_eq!(point.max_kcl_residual_amps, 0.0);
    assert_eq!(point, trivial.solve(Backend::Dense).unwrap());
}

#[test]
fn result_is_independent_of_declared_component_and_endpoint_order() {
    let c = ladder(16);
    let reference = c.solve(Backend::Sparse).unwrap();
    let mut shuffled = c.sheet.clone();
    shuffled.model.components.reverse();
    for instance in &mut shuffled.model.components {
        instance.pins.reverse();
    }
    for net in shuffled.nets.values_mut() {
        net.endpoints.reverse();
    }
    let reversed = design(shuffled);
    let flat = reversed.flatten("main").unwrap();
    // Declaration order changes floating-point summation order, so compare
    // physical results within tolerance rather than bitwise equality. Given
    // identical input, each backend remains deterministic.
    for backend in [Backend::Sparse, Backend::Dense] {
        let reordered = dc::solve_with_backend(&flat, &c.terminals, backend).unwrap();
        let (dv, di) = max_difference(&reordered, &reference);
        close(dv, 0.0, 1e-10, "reordered voltage");
        close(di, 0.0, 1e-14, "reordered current");
        close(reordered.max_kcl_residual_amps, 0.0, 1e-14, "reordered KCL");
    }
}

/// Manual dense-before / sparse-after timing comparison. Ignored by CI: run
/// with `--release -- --ignored --nocapture` for meaningful numbers. Sizes and
/// sample counts are fixed and the fixtures are deterministic, so medians are
/// reproducible on a given machine.
#[test]
#[ignore = "manual release-mode dense/sparse benchmark"]
fn benchmark_dense_before_sparse_after() {
    fn median(mut samples: Vec<Duration>) -> f64 {
        assert!(samples.iter().all(|d| d.as_secs_f64() > 0.0));
        samples.sort_unstable();
        samples[samples.len() / 2].as_secs_f64() * 1e3
    }

    for (kind, nodes, samples) in [
        ("ladder", 64, 31),
        ("ladder", 256, 21),
        ("ladder", 1024, 11),
        ("mesh", 64, 31),
        ("mesh", 256, 21),
        ("mesh", 1024, 7),
    ] {
        let fixture = if kind == "ladder" {
            ladder(nodes)
        } else {
            mesh(nodes.isqrt())
        };
        let (design, terminals) = fixture.flat();
        let flat = design.flatten("main").unwrap();
        let dense = || {
            dc::solve_with_backend(black_box(&flat), black_box(&terminals), Backend::Dense).unwrap()
        };
        let sparse = || {
            dc::solve_with_backend(black_box(&flat), black_box(&terminals), Backend::Sparse)
                .unwrap()
        };

        // Cross-check before timing: the comparison must be on the same
        // solution, not just the same input.
        let (d, s) = (dense(), sparse());
        let (dv, di) = max_difference(&d, &s);
        close(dv, 0.0, 1e-10, "benchmark voltage agreement");
        close(di, 0.0, 1e-14, "benchmark current agreement");

        let mut dense_ms = Vec::with_capacity(samples);
        let mut sparse_ms = Vec::with_capacity(samples);
        for trial in 0..samples {
            // Alternate order to reduce warm-up and cache bias. Dropping the
            // result outside the timed expression keeps deallocation out.
            if trial % 2 == 0 {
                let start = Instant::now();
                let point = black_box(dense());
                dense_ms.push(start.elapsed());
                drop(point);
                let start = Instant::now();
                let point = black_box(sparse());
                sparse_ms.push(start.elapsed());
                drop(point);
            } else {
                let start = Instant::now();
                let point = black_box(sparse());
                sparse_ms.push(start.elapsed());
                drop(point);
                let start = Instant::now();
                let point = black_box(dense());
                dense_ms.push(start.elapsed());
                drop(point);
            }
        }
        let dense_median = median(dense_ms);
        let sparse_median = median(sparse_ms);
        println!(
            "{kind:6} {nodes:5} non-ground nodes, {samples:2} samples: \
             dense(before) {dense_median:.3} ms, sparse(after) {sparse_median:.3} ms, \
             speedup {:.2}x; ΔV {dv:e}, ΔI {di:e}",
            dense_median / sparse_median,
        );
    }
}
