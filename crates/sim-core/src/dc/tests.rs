use std::{hint::black_box, time::Instant};

use neocicu_model::netlist::{Design, Endpoint, NetRef, Scoped, Sheet};
use neocicu_model::{Parameter, Pin, PinKind};

use super::{sparse::Sparse, *};
use ComponentKind::{CurrentSource, Resistor, VoltageSource};

#[derive(Default)]
struct Circuit {
    sheet: Sheet,
    terminals: BTreeMap<ComponentRef, Terminals>,
}

impl Circuit {
    fn add(&mut self, id: &str, kind: ComponentKind, value: f64, p: &str, m: &str) {
        let (parameter, unit) = match kind {
            Resistor => ("resistance", Unit::Ohm),
            VoltageSource => ("voltage", Unit::Volt),
            CurrentSource => ("current", Unit::Ampere),
            _ => unreachable!(),
        };
        self.sheet.model.add(
            Component::new(id, kind, "")
                .with_pin(Pin::new("p", PinKind::Passive))
                .with_pin(Pin::new("n", PinKind::Passive))
                .with_parameter(Parameter::quantity(parameter, value, unit)),
        );
        self.terminals.insert(
            component(id),
            Terminals {
                positive: "p".into(),
                negative: "n".into(),
            },
        );
        for (pin, net) in [("p", p), ("n", m)] {
            let net_entry = self.sheet.nets.entry(net.into()).or_default();
            net_entry.ground = net == "0";
            net_entry.endpoints.push(Endpoint::pin(id, pin));
        }
    }

    fn build(self) -> (Design, BTreeMap<ComponentRef, Terminals>) {
        (
            Design {
                sheets: BTreeMap::from([("main".into(), self.sheet)]),
                ..Design::default()
            },
            self.terminals,
        )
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
        "{actual:e} != {expected:e} within {tolerance:e}"
    );
}

fn ladder(nodes: usize) -> Circuit {
    let mut c = Circuit::default();
    c.add("V", VoltageSource, 1.0, "n00000", "0");
    for i in 0..nodes {
        let m = if i + 1 == nodes {
            "0".into()
        } else {
            format!("n{:05}", i + 1)
        };
        c.add(
            &format!("R{i:05}"),
            Resistor,
            1000.0,
            &format!("n{i:05}"),
            &m,
        );
    }
    c
}

fn mesh(side: usize) -> Circuit {
    let mut c = Circuit::default();
    c.add("V", VoltageSource, 1.0, "n00000", "0");
    for i in 0..side * side {
        let p = format!("n{i:05}");
        c.add(&format!("I{i:05}"), CurrentSource, 0.001, "0", &p);
        c.add(&format!("Rg{i:05}"), Resistor, 1000.0, &p, "0");
        for (edge, next) in [
            ("h", (i % side + 1 < side).then_some(i + 1)),
            ("v", (i + side < side * side).then_some(i + side)),
        ] {
            if let Some(j) = next {
                c.add(
                    &format!("R{edge}{i:05}"),
                    Resistor,
                    1000.0,
                    &p,
                    &format!("n{j:05}"),
                );
            }
        }
    }
    c
}

#[test]
fn multiple_sources_pivot_with_imbalanced_row_scales() {
    let mut c = Circuit::default();
    c.add("V1", VoltageSource, 3.0, "a", "0");
    c.add("V2", VoltageSource, 5.0, "0", "b");
    c.add("I", CurrentSource, 0.002, "a", "b");
    c.add("inject", CurrentSource, 2e-20, "0", "weak");
    c.add("weak", Resistor, 1e20, "weak", "0");
    c.add("strong", Resistor, 1e-12, "strong", "0");
    c.add("bias", CurrentSource, 1e12, "0", "strong");
    let (design, terminals) = c.build();
    let flat = design.flatten("main").unwrap();
    let p = solve(&flat, &terminals).unwrap();
    assert_eq!(p, solve_with::<Augmented>(&flat, &terminals).unwrap());
    close(p.node_voltages[&node("a")], 3.0, 1e-12);
    close(p.node_voltages[&node("b")], -5.0, 1e-12);
    close(p.node_voltages[&node("weak")], 2.0, 1e-12);
    close(p.node_voltages[&node("strong")], 1.0, 1e-12);
    for id in ["V1", "V2"] {
        close(p.branch_currents[&component(id)], -0.002, 1e-14);
    }
    close(p.max_kcl_residual_amps, 0.0, 1e-14);
    close(p.max_voltage_residual_volts, 0.0, 1e-12);
}

#[test]
fn floating_near_floating_and_conflicting_constraints_match_dense_diagnostics() {
    for equivalent_resistance in [None, Some(1e30)] {
        let mut c = Circuit::default();
        c.add("V", VoltageSource, 2.0, "ref", "0");
        c.add("R", Resistor, 100.0, "a", "b");
        c.add("I", CurrentSource, 0.001, "a", "b");
        if let Some(r) = equivalent_resistance {
            c.add("Rleak", Resistor, r, "a", "0");
        }
        let (design, terminals) = c.build();
        let flat = design.flatten("main").unwrap();
        assert_eq!(
            solve(&flat, &terminals),
            Err(DcError::Singular { column: 1 })
        );
        assert_eq!(
            solve(&flat, &terminals),
            solve_with::<Augmented>(&flat, &terminals)
        );
    }
    let mut c = Circuit::default();
    c.add("V1", VoltageSource, 2.0, "a", "0");
    c.add("V2", VoltageSource, 1.0, "a", "0");
    let (design, terminals) = c.build();
    let flat = design.flatten("main").unwrap();
    assert_eq!(
        solve(&flat, &terminals),
        Err(DcError::Singular { column: 2 })
    );
    assert_eq!(
        solve(&flat, &terminals),
        solve_with::<Augmented>(&flat, &terminals)
    );
}

#[test]
fn large_sparse_ladder_matches_analytic_operating_point() {
    let n = 12_000;
    let (design, terminals) = ladder(n).build();
    let flat = design.flatten("main").unwrap();
    let p = solve(&flat, &terminals).unwrap();
    assert_eq!(p.node_voltages.len(), n + 1);
    assert_eq!(p.branch_currents.len(), n + 1);
    for i in 0..n {
        let expected_v = 1.0 - i as f64 / n as f64;
        close(
            p.node_voltages[&node(&format!("n{i:05}"))],
            expected_v,
            1e-8,
        );
        close(
            p.branch_currents[&component(&format!("R{i:05}"))],
            0.001 / n as f64,
            1e-13,
        );
    }
    close(p.branch_currents[&component("V")], -0.001 / n as f64, 1e-13);
    close(p.max_kcl_residual_amps, 0.0, 1e-13);
    close(p.max_voltage_residual_volts, 0.0, 1e-12);
}

#[test]
fn mesh_agrees_with_dense_and_analytic_solution_through_fill() {
    let (design, terminals) = mesh(8).build();
    let flat = design.flatten("main").unwrap();
    let point = solve(&flat, &terminals).unwrap();
    assert_eq!(point, solve_with::<Augmented>(&flat, &terminals).unwrap());
    for (id, &current) in &point.branch_currents {
        let expected = match &id.local.as_str()[..1] {
            "I" => 1e-3,
            "R" if id.local.as_str().starts_with("Rg") => 1e-3,
            _ => 0.0,
        };
        close(current, expected, 1e-14);
    }
    for i in 0..64 {
        close(point.node_voltages[&node(&format!("n{i:05}"))], 1.0, 1e-12);
    }
    close(point.branch_currents[&component("V")], 0.0, 1e-14);
    close(point.max_kcl_residual_amps, 0.0, 1e-13);
    close(point.max_voltage_residual_volts, 0.0, 1e-12);
}

fn assembled<M: Matrix>(branches: &[Branch<'_>], indices: &BTreeMap<&NetId, usize>, n: usize) -> M {
    let mut m = M::new(n).unwrap();
    stamp(branches, indices, n, &mut m).unwrap();
    m
}

#[test]
fn assembly_pattern_can_be_reloaded_across_pivot_changes() {
    let mut c = Circuit::default();
    c.add("R", Resistor, 1000.0, "a", "0");
    c.add("V", VoltageSource, 2.0, "a", "0");
    let (design, terminals) = c.build();
    let flat = design.flatten("main").unwrap();
    let mut branches = flat
        .components()
        .iter()
        .map(|(id, c)| adapt(&flat, &terminals, id, c).unwrap())
        .collect::<Vec<_>>();
    let (indices, n) = index(&branches).unwrap();
    let mut pattern = assembled::<Sparse>(&branches, &indices, n);
    pattern.clear_values();
    // In the first column, g < 1 pivots onto the source row; g > 1
    // ties after row equilibration, retaining the KCL row.
    for (g, volts) in [(0.001, 2.0), (4.0, -3.0)] {
        branches[0].device = Device::Resistor(g);
        branches[1].device = Device::VoltageSource(volts);
        let mut numeric = pattern.clone();
        stamp(&branches, &indices, n, &mut numeric).unwrap();
        let x = numeric.solve().unwrap();
        assert_eq!(
            x,
            assembled::<Augmented>(&branches, &indices, n)
                .solve()
                .unwrap()
        );
        close(x[0], volts, 1e-14);
        close(x[1], -g * volts, 1e-14);
    }
}

#[test]
#[ignore = "manual release-mode dense/sparse comparison"]
fn compare_sparse_dc() {
    use std::time::Duration;
    fn median(samples: &mut [Duration]) -> f64 {
        samples.sort_unstable();
        samples[samples.len() / 2].as_secs_f64() * 1000.0
    }
    fn time<T>(f: impl FnOnce() -> T) -> (T, Duration) {
        let start = Instant::now();
        let result = black_box(f());
        (result, start.elapsed())
    }
    fn diff<K: Ord>(a: &BTreeMap<K, f64>, b: &BTreeMap<K, f64>) -> f64 {
        assert_eq!(a.len(), b.len());
        a.iter().map(|(k, x)| (x - b[k]).abs()).fold(0.0, f64::max)
    }

    for (kind, nodes, samples) in [
        ("ladder", 64, 31),
        ("ladder", 256, 21),
        ("ladder", 1024, 11),
        ("mesh", 64, 31),
        ("mesh", 256, 21),
        ("mesh", 1024, 11),
    ] {
        let fixture = if kind == "ladder" {
            ladder(nodes)
        } else {
            mesh(nodes.isqrt())
        };
        let (design, terminals) = fixture.build();
        let flat = design.flatten("main").unwrap();
        let dense = || solve_with::<Augmented>(black_box(&flat), black_box(&terminals)).unwrap();
        let sparse = || solve(black_box(&flat), black_box(&terminals)).unwrap();
        let (d, s) = (dense(), sparse());
        let mut analytic_v: f64 = 0.0;
        for i in 0..nodes {
            let expected = if kind == "ladder" {
                1.0 - i as f64 / nodes as f64
            } else {
                1.0
            };
            analytic_v =
                analytic_v.max((s.node_voltages[&node(&format!("n{i:05}"))] - expected).abs());
        }
        let dv = diff(&d.node_voltages, &s.node_voltages);
        let di = diff(&d.branch_currents, &s.branch_currents);
        close(analytic_v, 0.0, 1e-9);
        close(dv, 0.0, 1e-12);
        close(di, 0.0, 1e-14);
        close(s.max_kcl_residual_amps, 0.0, 1e-13);
        close(s.max_voltage_residual_volts, 0.0, 1e-12);

        let mut branches = flat
            .components()
            .iter()
            .map(|(id, c)| adapt(&flat, &terminals, id, c).unwrap())
            .collect::<Vec<_>>();
        let (indices, n) = index(&branches).unwrap();
        let prepare = |branches: &[Branch<'_>]| {
            let mut m = assembled::<Sparse>(branches, &indices, n);
            m.clear_values();
            m
        };
        let pattern = prepare(&branches);
        let (_, created) = assembled::<Sparse>(&branches, &indices, n)
            .eliminate()
            .unwrap();
        let source = branches
            .iter()
            .position(|b| matches!(b.device, Device::VoltageSource(_)))
            .unwrap();
        let resistor = branches
            .iter()
            .position(|b| matches!(b.device, Device::Resistor(_)))
            .unwrap();
        let mut dense_ms = Vec::new();
        let mut sparse_ms = Vec::new();
        let mut prepare_ms = Vec::new();
        let mut fresh_ms = Vec::new();
        let mut reused_ms = Vec::new();
        for trial in 0..samples {
            // Alternate execution order, excluding result deallocation from timings.
            if trial % 2 == 0 {
                dense_ms.push(time(dense).1);
                sparse_ms.push(time(sparse).1);
            } else {
                sparse_ms.push(time(sparse).1);
                dense_ms.push(time(dense).1);
            }
            branches[source].device = Device::VoltageSource(1.0 + f64::from(trial) * 0.001);
            branches[resistor].device = Device::Resistor(0.001 * (1.0 + f64::from(trial) * 0.01));
            prepare_ms.push(time(|| prepare(&branches)).1);
            let fresh = || {
                assembled::<Sparse>(&branches, &indices, n)
                    .eliminate()
                    .unwrap()
            };
            let reused = || {
                let mut numeric = pattern.clone();
                stamp(&branches, &indices, n, &mut numeric).unwrap();
                numeric.eliminate().unwrap()
            };
            let ((f, ft), (r, rt)) = if trial % 2 == 0 {
                (time(fresh), time(reused))
            } else {
                let r = time(reused);
                (time(fresh), r)
            };
            fresh_ms.push(ft);
            reused_ms.push(rt);
            assert_eq!(f, r);
            if trial == samples - 1 {
                assert_eq!(
                    f.0,
                    assembled::<Augmented>(&branches, &indices, n)
                        .solve()
                        .unwrap()
                );
            }
        }
        println!(
            "{kind} {nodes} nodes, {samples} samples: dense {:.3} ms, sparse {:.3} ms | \
             prepare {:.3} ms, fresh numeric {:.3} ms, reuse numeric {:.3} ms | \
             coordinates {created}, ΔV {dv:e}, ΔI {di:e}, analytic ΔV {analytic_v:e}, \
             KCL {:e}, KVL {:e}",
            median(&mut dense_ms),
            median(&mut sparse_ms),
            median(&mut prepare_ms),
            median(&mut fresh_ms),
            median(&mut reused_ms),
            s.max_kcl_residual_amps,
            s.max_voltage_residual_volts,
        );
    }
}
