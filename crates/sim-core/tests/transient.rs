use std::collections::BTreeMap;

use neocicu_sim_core::transient::{solve, Element, Error, InitialConditions, Node, Options};

fn options() -> Options {
    Options {
        initial_step: 2.0e-6,
        min_step: 1.0e-7,
        max_step: 2.0e-6,
        abs_tol: 1.0e-6,
        rel_tol: 1.0e-3,
        max_steps: 20_000,
        max_rejections: 100,
    }
}

#[test]
fn rc_ramp_matches_independent_closed_form_and_replays() {
    // R=1 kOhm, C=1 uF, 1 V source ramp over 10 us; tau=1 ms.
    let elements = [
        Element::VoltageSource {
            id: 1,
            a: Node(1),
            b: Node(0),
        },
        Element::Resistor {
            id: 2,
            a: Node(1),
            b: Node(2),
            ohms: 1_000.0,
        },
        Element::Capacitor {
            id: 3,
            a: Node(2),
            b: Node(0),
            farads: 1.0e-6,
        },
    ];
    let ic = InitialConditions {
        capacitor_volts: BTreeMap::from([(3, 0.0)]),
        inductor_amps: BTreeMap::new(),
    };
    let source = |id, t: f64| {
        if id == 1 {
            (t / 10.0e-6).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let a = solve(
        3,
        &elements,
        &ic,
        &source,
        &[10.0e-6, 0.001, 0.002],
        0.0,
        0.003,
        options(),
    )
    .unwrap();
    let b = solve(
        3,
        &elements,
        &ic,
        &source,
        &[10.0e-6, 0.001, 0.002],
        0.0,
        0.003,
        options(),
    )
    .unwrap();
    assert_eq!(a, b);
    assert!(a.samples.iter().any(|s| s.time == 10.0e-6));
    assert!(a.work.rejected_steps > 0);
    assert!(a.work.attempted_steps <= options().max_steps);
    assert!(a.work.linear_solves <= 3 * options().max_steps + 1);
    let tau: f64 = 1.0e-3;
    let rise: f64 = 10.0e-6;
    for t in [0.001, 0.002, 0.003] {
        let v_at_rise = (rise - tau * (1.0 - (-rise / tau).exp())) / rise;
        let expected = 1.0 - (1.0 - v_at_rise) * (-(t - rise) / tau).exp();
        let sample = a
            .samples
            .iter()
            .min_by(|x, y| (x.time - t).abs().total_cmp(&(y.time - t).abs()))
            .unwrap();
        assert!((sample.time - t).abs() < 1e-15);
        assert!(
            (sample.node_volts[2] - expected).abs() < 2.0e-4,
            "t={t}: got {}, expected {expected}",
            sample.node_volts[2]
        );
    }
}

#[test]
fn rl_step_matches_independent_closed_form_and_breakpoint_is_post_event() {
    // 12 V step at 1 ms, R=120 ohm, L=30 mH, tau=L/R=250 us.
    let elements = [
        Element::VoltageSource {
            id: 1,
            a: Node(1),
            b: Node(0),
        },
        Element::Resistor {
            id: 2,
            a: Node(1),
            b: Node(2),
            ohms: 120.0,
        },
        Element::Inductor {
            id: 3,
            a: Node(2),
            b: Node(0),
            henries: 0.03,
        },
    ];
    let ic = InitialConditions {
        capacitor_volts: BTreeMap::new(),
        inductor_amps: BTreeMap::from([(3, 0.0)]),
    };
    let source = |id, t: f64| if id == 1 && t >= 0.001 { 12.0 } else { 0.0 };
    let report = solve(
        3,
        &elements,
        &ic,
        &source,
        &[0.001, 0.0015],
        0.0,
        0.003,
        options(),
    )
    .unwrap();
    let at_event = report.samples.iter().find(|s| s.time == 0.001).unwrap();
    assert_eq!(at_event.node_volts[1], 12.0); // exact breakpoint is sampled on its right side
    let t = 0.0015;
    let sample = report.samples.iter().find(|s| s.time == t).unwrap();
    let expected = 0.1 * (1.0 - (-(t - 0.001) / 0.00025).exp());
    let current = (12.0 - sample.node_volts[2]) / 120.0;
    assert!(
        (current - expected).abs() < 5.0e-4,
        "actual={current}, expected={expected}"
    );
    assert!(report.work.attempted_steps <= options().max_steps);
}

#[test]
fn explicit_initial_state_and_invalid_or_nonunique_initial_topology_fail_closed() {
    let resistor = [Element::Resistor {
        id: 1,
        a: Node(1),
        b: Node(2),
        ohms: 1_000.0,
    }];
    let empty = InitialConditions::default();
    let zero = |_: usize, _: f64| 0.0;
    assert_eq!(
        solve(3, &resistor, &empty, &zero, &[], 0.0, 1.0, options()),
        Err(Error::InitialNonUnique)
    );
    assert_eq!(
        solve(
            3,
            &resistor,
            &empty,
            &zero,
            &[],
            0.0,
            1.0,
            Options {
                max_steps: 0,
                ..options()
            }
        ),
        Err(Error::InvalidInput)
    );
    let cap = [Element::Capacitor {
        id: 2,
        a: Node(1),
        b: Node(0),
        farads: 1.0e-6,
    }];
    let missing = InitialConditions::default();
    assert_eq!(
        solve(2, &cap, &missing, &zero, &[], 0.0, 1.0, options()),
        Err(Error::InvalidInput)
    );

    // A capacitor hard IC cannot contradict an ideal voltage source in parallel.
    let constrained = [
        Element::VoltageSource {
            id: 4,
            a: Node(1),
            b: Node(0),
        },
        Element::Capacitor {
            id: 5,
            a: Node(1),
            b: Node(0),
            farads: 1.0e-6,
        },
    ];
    let inconsistent = InitialConditions {
        capacitor_volts: BTreeMap::from([(5, 1.0)]),
        inductor_amps: BTreeMap::new(),
    };
    let two_volts = |id, _: f64| if id == 4 { 2.0 } else { 0.0 };
    assert_eq!(
        solve(
            2,
            &constrained,
            &inconsistent,
            &two_volts,
            &[],
            0.0,
            1.0,
            options()
        ),
        Err(Error::InitialInconsistent)
    );
}
