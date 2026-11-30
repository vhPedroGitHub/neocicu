use neocicu_model::source::{
    FileDrivenWaveform, FileSourceRef, NoiseKind, NoiseWaveform, PulseWaveform, PwlPoint,
    PwlWaveform, SourceQuantity, SourceRole, SourceSpec, Waveform,
};
use neocicu_sim_core::transient::sources::{solve_with_sources, Error, SourceBinding, SourceData};
use neocicu_sim_core::transient::{Element, InitialConditions, Node, Options, Report};

fn options() -> Options {
    Options {
        initial_step: 0.08,
        min_step: 1.0e-9,
        max_step: 0.08,
        abs_tol: 1.0e-8,
        abs_current_tol: 1.0e-8,
        rel_tol: 1.0e-4,
        max_steps: 100,
        max_rejections: 10,
    }
}

fn volts_at(report: &Report, time: f64, node: usize) -> f64 {
    report
        .samples
        .iter()
        .find(|sample| sample.time == time)
        .unwrap()
        .node_volts[node]
}

#[test]
fn csv_current_and_embedded_pwl_drive_the_bound_circuit() {
    let elements = [
        Element::VoltageSource {
            id: 1,
            a: Node(1),
            b: Node(0),
        },
        Element::CurrentSource {
            id: 2,
            a: Node(0),
            b: Node(2),
        },
        Element::Resistor {
            id: 3,
            a: Node(2),
            b: Node(0),
            ohms: 4.0,
        },
    ];
    let voltage = SourceSpec::new(
        SourceQuantity::Voltage,
        SourceRole::Independent,
        Waveform::Pwl(PwlWaveform::new(vec![
            PwlPoint::new(0.0, 1.0),
            PwlPoint::new(0.15, 3.0),
        ])),
    );
    let current = SourceSpec::new(
        SourceQuantity::Current,
        SourceRole::Independent,
        Waveform::FileDriven(FileDrivenWaveform::new(FileSourceRef::new(
            "wave.csv", "csv", "1",
        ))),
    );
    let bindings = [
        SourceBinding {
            element: 1,
            spec: &voltage,
            data: SourceData::Analytic,
        },
        SourceBinding {
            element: 2,
            spec: &current,
            data: SourceData::Csv(b"time_s,value_a\n0,1\n0.1,2\n0.1,-2\n0.2,-1\n"),
        },
    ];
    let report = solve_with_sources(
        3,
        &elements,
        &InitialConditions::default(),
        &bindings,
        &[0.125],
        0.0,
        0.25,
        options(),
    )
    .unwrap();
    assert_eq!(volts_at(&report, 0.0, 2), 4.0);
    assert_eq!(volts_at(&report, 0.1, 2), -8.0);
    assert_eq!(volts_at(&report, 0.125, 2), -7.0);
    assert_eq!(volts_at(&report, 0.15, 1), 3.0);
    assert_eq!(volts_at(&report, 0.2, 2), -4.0);
    assert_eq!(volts_at(&report, 0.25, 2), -4.0);
    assert_eq!(
        solve_with_sources(
            3,
            &elements,
            &InitialConditions::default(),
            &bindings[..1],
            &[],
            0.0,
            0.25,
            options(),
        ),
        Err(Error::MissingBinding(2)),
    );
    let wrong_quantity = [
        SourceBinding {
            element: 2,
            ..bindings[0]
        },
        bindings[1],
    ];
    assert_eq!(
        solve_with_sources(
            3,
            &elements,
            &InitialConditions::default(),
            &wrong_quantity,
            &[],
            0.0,
            0.25,
            options(),
        ),
        Err(Error::InvalidBinding(2)),
    );
}

#[test]
fn decimal_pulse_edges_use_the_post_event_value() {
    let element = Element::VoltageSource {
        id: 1,
        a: Node(1),
        b: Node(0),
    };
    let voltage = SourceSpec::new(
        SourceQuantity::Voltage,
        SourceRole::Independent,
        Waveform::Pulse(PulseWaveform {
            initial: -1.0,
            pulsed: 2.0,
            delay_s: 0.3,
            rise_s: 0.0,
            fall_s: 0.0,
            width_s: 0.04,
            period_s: 0.1,
        }),
    );
    let report = solve_with_sources(
        2,
        &[element],
        &InitialConditions::default(),
        &[SourceBinding {
            element: 1,
            spec: &voltage,
            data: SourceData::Analytic,
        }],
        &[],
        0.0,
        0.75,
        options(),
    )
    .unwrap();
    let rise = 0.3 + 4.0 * 0.1;
    assert_eq!(volts_at(&report, rise, 1), 2.0);
    assert_eq!(volts_at(&report, rise + 0.04, 1), -1.0);
}

#[test]
fn seeded_noise_is_held_on_a_grid_independent_of_solver_steps() {
    let element = Element::VoltageSource {
        id: 1,
        a: Node(1),
        b: Node(0),
    };
    let spec = SourceSpec::new(
        SourceQuantity::Voltage,
        SourceRole::Independent,
        Waveform::Noise(NoiseWaveform::new(NoiseKind::Uniform, 2.0, 0)),
    );
    let initial = InitialConditions::default();
    let binding = SourceBinding {
        element: 1,
        spec: &spec,
        data: SourceData::SampledNoise { period_s: 0.1 },
    };
    let run = |o| {
        solve_with_sources(
            2,
            std::slice::from_ref(&element),
            &initial,
            &[binding],
            &[0.05, 0.15],
            0.0,
            0.25,
            o,
        )
        .unwrap()
    };
    let first = run(options());
    let second = run(Options {
        initial_step: 0.02,
        max_step: 0.04,
        ..options()
    });
    let initial_volts = -2.0 + 2.0 * f64::EPSILON;
    assert_eq!(volts_at(&first, 0.0, 1), initial_volts);
    assert_eq!(volts_at(&first, 0.05, 1), initial_volts);
    let next = volts_at(&first, 0.1, 1);
    assert!((-2.0..2.0).contains(&next));
    assert_ne!(next, initial_volts);
    assert_eq!(volts_at(&first, 0.15, 1), next);
    assert_eq!(volts_at(&second, 0.1, 1), next);
    assert_eq!(volts_at(&second, 0.2, 1), volts_at(&first, 0.2, 1));
    assert_eq!(
        solve_with_sources(
            2,
            &[element],
            &initial,
            &[SourceBinding {
                data: SourceData::SampledNoise { period_s: 1.0e-6 },
                ..binding
            }],
            &[],
            0.0,
            0.1,
            options(),
        ),
        Err(Error::BreakpointLimit),
    );
}
