use neocicu_sim_core::parasitics::{
    extract, skin_effect_resistance_ohms, Capacitor, Error, Trace, TraceCoupling,
};
use neocicu_sim_core::transient::{solve, Element, Node, Options};

fn options() -> Options {
    Options {
        initial_step: 2.0e-6,
        min_step: 1.0e-9,
        max_step: 2.0e-6,
        abs_tol: 1.0e-7,
        abs_current_tol: 1.0e-7,
        rel_tol: 1.0e-5,
        max_steps: 20_000,
        max_rejections: 100,
    }
}

#[test]
fn trace_geometry_and_series_parasitics_expand_to_solver_elements() {
    let trace = Trace {
        terminals: [Node(1), Node(2)],
        centerline_m: &[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 3.0, 1.0]],
        width_m: 0.5,
        thickness_m: 0.25,
        resistivity_ohm_m: 0.125,
        inductance_h_per_m: 0.125,
        initial_current_a: -0.25,
    };
    let capacitor = Capacitor {
        terminals: [Node(2), Node(0)],
        capacitance_f: 1.0e-6,
        esr_ohms: 0.25,
        esl_h: 0.125,
        initial_voltage_v: -0.5,
        initial_current_a: 0.25,
    };
    let network = extract(3, 10, &[trace], &[], &[capacitor]).unwrap();
    assert_eq!(network.node_count, 6);
    assert_eq!(
        network.elements,
        [
            Element::Resistor {
                id: 10,
                a: Node(1),
                b: Node(3),
                ohms: 4.0
            },
            Element::Inductor {
                id: 11,
                a: Node(3),
                b: Node(2),
                henries: 0.5
            },
            Element::Resistor {
                id: 12,
                a: Node(2),
                b: Node(4),
                ohms: 0.25
            },
            Element::Inductor {
                id: 13,
                a: Node(4),
                b: Node(5),
                henries: 0.125
            },
            Element::Capacitor {
                id: 14,
                a: Node(5),
                b: Node(0),
                farads: 1.0e-6
            },
        ],
    );
    assert_eq!(
        network.initial.inductor_amps,
        [(11, -0.25), (13, 0.25)].into()
    );
    assert_eq!(network.initial.capacitor_volts, [(14, -0.5)].into());

    let invalid = Trace {
        width_m: 0.0,
        ..trace
    };
    assert_eq!(
        extract(3, 10, &[invalid], &[], &[]),
        Err(Error::InvalidTrace)
    );
    assert_eq!(
        extract(2, 10, &[trace], &[], &[]),
        Err(Error::InvalidTerminals)
    );
    assert_eq!(
        extract(3, usize::MAX, &[trace], &[], &[]),
        Err(Error::IdOverflow)
    );
}

#[test]
fn capacitive_crosstalk_matches_the_victim_rc_ramp_response() {
    let coupling = TraceCoupling {
        terminals: [Node(1), Node(2)],
        overlap_m: 0.25,
        capacitance_f_per_m: 4.0e-6,
        initial_voltage_v: 0.0,
    };
    let mut network = extract(3, 2, &[], &[coupling], &[]).unwrap();
    network.elements.extend([
        Element::VoltageSource {
            id: 0,
            a: Node(1),
            b: Node(0),
        },
        Element::Resistor {
            id: 1,
            a: Node(2),
            b: Node(0),
            ohms: 1_000.0,
        },
    ]);
    let stop = 1.001e-3;
    let report = solve(
        network.node_count,
        &network.elements,
        &network.initial,
        &|_, t| 1_000.0 * t,
        &[],
        0.0,
        stop,
        options(),
    )
    .unwrap();
    let last = report.samples.last().unwrap();
    // I_c = C (dV_aggressor/dt - dV_victim/dt) = V_victim/R.
    let expected = 1.0 - (-1_000.0 * stop).exp();
    assert_eq!(report.samples[0].node_volts[2], 0.0);
    assert!((last.node_volts[2] - expected).abs() < 5.0e-4);
    assert!((last.node_volts[1] - 1_000.0 * stop).abs() < 1.0e-10);
}

#[test]
fn split_supply_and_return_paths_model_droop_and_ground_bounce() {
    let supply = Trace {
        terminals: [Node(1), Node(2)],
        centerline_m: &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        width_m: 1.0,
        thickness_m: 1.0,
        resistivity_ohm_m: 2.0,
        inductance_h_per_m: 0.0,
        initial_current_a: 0.0,
    };
    let return_path = Trace {
        terminals: [Node(3), Node(0)],
        resistivity_ohm_m: 1.0,
        inductance_h_per_m: 6.0e-3,
        ..supply
    };
    let mut network = extract(4, 2, &[supply, return_path], &[], &[]).unwrap();
    network.elements.extend([
        Element::VoltageSource {
            id: 0,
            a: Node(1),
            b: Node(0),
        },
        Element::Resistor {
            id: 1,
            a: Node(2),
            b: Node(3),
            ohms: 3.0,
        },
    ]);
    let stop = 1.001e-3;
    let report = solve(
        network.node_count,
        &network.elements,
        &network.initial,
        &|_, _| 1.0,
        &[],
        0.0,
        stop,
        options(),
    )
    .unwrap();
    let last = report.samples.last().unwrap();
    // The return inductor sees the full round-trip resistance of 6 ohms.
    let expected_current = (1.0 - (-1_000.0 * stop).exp()) / 6.0;
    let expected_local_rail = 1.0 - 2.0 * expected_current;
    let expected_local_ground = 1.0 - 5.0 * expected_current;
    assert!((report.samples[0].node_volts[3] - 1.0).abs() < 1.0e-10);
    assert!((last.inductor_amps[&4] - expected_current).abs() < 1.0e-4);
    assert!((last.node_volts[2] - expected_local_rail).abs() < 5.0e-4);
    assert!((last.node_volts[3] - expected_local_ground).abs() < 5.0e-4);
}

#[test]
fn skin_effect_increases_trace_resistance_with_frequency() {
    let trace = Trace {
        terminals: [Node(1), Node(2)],
        centerline_m: &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        width_m: 1.0e-3,
        thickness_m: 1.0e-3,
        resistivity_ohm_m: 1.0e-8,
        inductance_h_per_m: 0.0,
        initial_current_a: 0.0,
    };

    let low_frequency = skin_effect_resistance_ohms(&trace, 1.0, 1.0).unwrap();
    let high_frequency = skin_effect_resistance_ohms(&trace, 1.0e9, 1.0).unwrap();
    let dc_resistance = trace.resistivity_ohm_m / (trace.width_m * trace.thickness_m);
    assert!((low_frequency - dc_resistance).abs() < 1.0e-12);
    assert!(high_frequency > low_frequency);
    assert_eq!(
        skin_effect_resistance_ohms(&trace, 0.0, 1.0),
        Err(Error::InvalidSkinEffect)
    );
}
