use neocicu_sim_core::digital::*;

fn d(id: u32, net: u32, value: Logic, strength: Strength) -> DriverSpec {
    DriverSpec {
        id: DriverId(id),
        net: DigitalNetId(net),
        initial: Drive::new(value, strength),
    }
}

#[test]
fn inertial_delay_filters_short_pulses_and_commits_at_the_deadline() {
    use Logic::*;
    let a = DigitalNetId(0);
    let b = DigitalNetId(1);
    let output = DigitalNetId(2);
    let gate = ProcessId(0);
    let mut kernel = DigitalKernel::new(
        [a, b, output],
        vec![
            d(0, 0, Zero, Strength::Strong),
            d(1, 1, Zero, Strength::Strong),
            d(2, 2, Zero, Strength::Strong),
        ],
        vec![ProcessSpec {
            id: gate,
            gate: Gate::Or,
            inputs: vec![a, b],
            output: DriverId(2),
        }],
    )
    .unwrap();
    assert_eq!(
        kernel.set_gate_delay(ProcessId(9), 5),
        Err(DigitalError::UnknownProcess(ProcessId(9))),
    );
    kernel.set_gate_delay(gate, 5).unwrap();
    for (time_ps, order, driver, value) in [
        (1, 0, 0, One),
        (3, 0, 0, Zero),
        (8, 0, 0, One),
        (9, 0, 1, One),
        (13, 0, 0, Zero),
        (13, 1, 1, Zero),
    ] {
        kernel
            .schedule(Stimulus {
                time_ps,
                order,
                driver: DriverId(driver),
                drive: Drive::new(value, Strength::Strong),
            })
            .unwrap();
    }
    kernel.run_until(3).unwrap();
    assert_eq!(kernel.next_time_ps(), Some(8));
    let before = kernel.run_until(12).unwrap();
    assert!(before.snapshots.iter().all(|s| s.nets[&output] == Zero));
    assert_eq!(kernel.next_time_ps(), Some(13));
    let edge = kernel.run_until(13).unwrap();
    assert_eq!(
        edge.snapshots[0],
        Snapshot {
            stamp: Stamp {
                time_ps: 13,
                delta: 0,
            },
            nets: [(a, Zero), (b, Zero), (output, One)].into(),
        },
    );
    assert_eq!(kernel.next_time_ps(), Some(18));
    assert_eq!(
        kernel.set_gate_delay(gate, 0),
        Err(DigitalError::GateDelayAfterStart)
    );
    let falling = kernel.run_until(18).unwrap();
    assert_eq!(falling.snapshots.len(), 1);
    assert_eq!(falling.snapshots[0].nets[&output], Zero);
    assert_eq!(kernel.next_time_ps(), None);
}

#[test]
fn delayed_feedback_resumes_after_a_delta_budget_yield() {
    use Logic::*;
    let a = DigitalNetId(0);
    let b = DigitalNetId(1);
    let delayed = ProcessId(0);
    let mut kernel = DigitalKernel::new(
        [a, b],
        vec![
            d(0, 0, Zero, Strength::Strong),
            d(1, 1, Zero, Strength::Strong),
        ],
        vec![
            ProcessSpec {
                id: delayed,
                gate: Gate::Not,
                inputs: vec![b],
                output: DriverId(0),
            },
            ProcessSpec {
                id: ProcessId(1),
                gate: Gate::Buf,
                inputs: vec![a],
                output: DriverId(1),
            },
        ],
    )
    .unwrap();
    kernel.set_gate_delay(delayed, 2).unwrap();
    kernel.set_limits(Limits {
        max_delta_iterations: 1,
    });
    kernel.set_strict(true);

    let first = kernel.run_until(2).unwrap();
    assert_eq!(first.status, RunStatus::BudgetExhausted);
    assert_eq!(kernel.value(a).unwrap(), One);
    assert_eq!(kernel.value(b).unwrap(), One);
    assert_eq!(kernel.next_time_ps(), None);
    let resumed = kernel.run_until(3).unwrap();
    assert_eq!(resumed.status, RunStatus::Complete);
    assert_eq!(kernel.next_time_ps(), Some(4));
    let falling = kernel.run_until(4).unwrap();
    assert_eq!(falling.status, RunStatus::BudgetExhausted);
    assert_eq!(kernel.value(a).unwrap(), Zero);
    assert_eq!(kernel.value(b).unwrap(), Zero);
}

#[test]
fn setup_and_hold_use_resolved_transitions_and_open_boundaries() {
    use Logic::*;
    let data = DigitalNetId(0);
    let clock = DigitalNetId(1);
    let mut kernel = DigitalKernel::new(
        [data, clock],
        vec![
            d(0, 0, Zero, Strength::Strong),
            d(1, 1, Zero, Strength::Strong),
        ],
        vec![],
    )
    .unwrap();
    kernel
        .add_timing_check(TimingCheck {
            data,
            clock,
            setup_ps: 3,
            hold_ps: 3,
        })
        .unwrap();
    for (time_ps, order, driver, value) in [
        (8, 0, 0, One),
        (10, 0, 1, One),
        (11, 0, 0, Zero),
        (13, 0, 0, One),
        (14, 0, 1, Zero),
        (16, 0, 1, One),
        (19, 0, 1, Zero),
        (20, 0, 1, One),
        (20, 1, 0, Zero),
        (21, 0, 0, Zero),
        (23, 0, 1, X),
        (24, 0, 1, One),
        (25, 0, 0, One),
    ] {
        kernel
            .schedule(Stimulus {
                time_ps,
                order,
                driver: DriverId(driver),
                drive: Drive::new(value, Strength::Strong),
            })
            .unwrap();
    }
    assert!(kernel.run_until(8).unwrap().diagnostics.is_empty());
    let first = kernel.run_until(10).unwrap();
    let rest = kernel.run_until(25).unwrap();
    assert_eq!(
        first
            .diagnostics
            .into_iter()
            .chain(rest.diagnostics)
            .map(|diagnostic| (diagnostic.stamp.time_ps, diagnostic.kind, diagnostic.net))
            .collect::<Vec<_>>(),
        [
            (10, DiagnosticKind::SetupViolation { clock }, Some(data)),
            (11, DiagnosticKind::HoldViolation { clock }, Some(data)),
            (20, DiagnosticKind::HoldViolation { clock }, Some(data)),
            (20, DiagnosticKind::SetupViolation { clock }, Some(data)),
        ],
    );
}

#[test]
fn hold_observes_later_delta_at_the_same_physical_time() {
    use Logic::*;
    let data = DigitalNetId(0);
    let clock = DigitalNetId(1);
    let mut kernel = DigitalKernel::new(
        [data, clock],
        vec![
            d(0, 0, Zero, Strength::Strong),
            d(1, 1, Zero, Strength::Strong),
        ],
        vec![ProcessSpec {
            id: ProcessId(0),
            gate: Gate::Buf,
            inputs: vec![clock],
            output: DriverId(0),
        }],
    )
    .unwrap();
    kernel
        .add_timing_check(TimingCheck {
            data,
            clock,
            setup_ps: 0,
            hold_ps: 1,
        })
        .unwrap();
    kernel
        .schedule(Stimulus {
            time_ps: 5,
            order: 0,
            driver: DriverId(1),
            drive: Drive::new(One, Strength::Strong),
        })
        .unwrap();
    let report = kernel.run_until(5).unwrap();
    assert_eq!(
        report.diagnostics,
        [Diagnostic {
            kind: DiagnosticKind::HoldViolation { clock },
            stamp: Stamp {
                time_ps: 5,
                delta: 1,
            },
            net: Some(data),
            process: None,
            drivers: vec![],
        }],
    );
    assert_eq!(kernel.value(data).unwrap(), One);
    assert_eq!(
        kernel.add_timing_check(TimingCheck {
            data,
            clock,
            setup_ps: 1,
            hold_ps: 1,
        }),
        Err(DigitalError::TimingCheckAfterStart),
    );
}

#[test]
fn f1_f2_truth_table_fixtures() {
    use Logic::*;
    let values = [Zero, One, X, Z];
    let expected_and = [
        [Zero, Zero, Zero, Zero],
        [Zero, One, X, X],
        [Zero, X, X, X],
        [Zero, X, X, X],
    ];
    let expected_or = [
        [Zero, One, X, X],
        [One, One, One, One],
        [X, One, X, X],
        [X, One, X, X],
    ];
    let expected_xor = [
        [Zero, One, X, X],
        [One, Zero, X, X],
        [X, X, X, X],
        [X, X, X, X],
    ];
    for (i, a) in values.iter().enumerate() {
        assert_eq!(a.invert(), [One, Zero, X, X][i]);
        for (j, b) in values.iter().enumerate() {
            assert_eq!(a.and(*b), expected_and[i][j]);
            assert_eq!(a.or(*b), expected_or[i][j]);
            assert_eq!(a.xor(*b), expected_xor[i][j]);
        }
    }
}

#[test]
fn f3_strength_contention_table() {
    use Logic::*;
    let cases = [
        (Drive::new(One, Strength::Strong), Drive::Z, One),
        (
            Drive::new(One, Strength::Strong),
            Drive::new(Zero, Strength::Strong),
            X,
        ),
        (
            Drive::new(Zero, Strength::Strong),
            Drive::new(X, Strength::Weak),
            Zero,
        ),
        (
            Drive::new(X, Strength::Strong),
            Drive::new(Zero, Strength::Weak),
            X,
        ),
    ];
    for (a, b, expected) in cases {
        let mut kernel = DigitalKernel::new(
            [DigitalNetId(0)],
            vec![d(0, 0, a.value, a.strength), d(1, 0, b.value, b.strength)],
            vec![],
        )
        .unwrap();
        assert_eq!(kernel.value(DigitalNetId(0)).unwrap(), expected);
        let _ = &mut kernel;
    }
    let mut contended = DigitalKernel::new(
        [DigitalNetId(0)],
        vec![
            d(0, 0, Logic::Zero, Strength::Strong),
            d(1, 0, Logic::One, Strength::Strong),
        ],
        vec![],
    )
    .unwrap();
    contended
        .schedule(Stimulus {
            time_ps: 0,
            order: 0,
            driver: DriverId(0),
            drive: Drive::new(Logic::Zero, Strength::Strong),
        })
        .unwrap();
    assert!(contended
        .run_until(0)
        .unwrap()
        .diagnostics
        .iter()
        .any(|x| x.kind == DiagnosticKind::Contention));
}

#[test]
fn f4_delta_trace_is_commit_then_evaluate() {
    use Logic::*;
    // External stimulus owns a; each combinational process owns its output.
    let mut k = DigitalKernel::new(
        [DigitalNetId(0), DigitalNetId(1), DigitalNetId(2)],
        vec![
            d(0, 0, Zero, Strength::Strong),
            d(1, 1, One, Strength::Strong),
            d(2, 2, One, Strength::Strong),
        ],
        vec![
            ProcessSpec {
                id: ProcessId(0),
                gate: Gate::Not,
                inputs: vec![DigitalNetId(0)],
                output: DriverId(1),
            },
            ProcessSpec {
                id: ProcessId(1),
                gate: Gate::Buf,
                inputs: vec![DigitalNetId(1)],
                output: DriverId(2),
            },
        ],
    )
    .unwrap();
    k.schedule(Stimulus {
        time_ps: 10,
        order: 0,
        driver: DriverId(0),
        drive: Drive::new(One, Strength::Strong),
    })
    .unwrap();
    let report = k.run_until(10).unwrap();
    assert_eq!(
        report
            .snapshots
            .iter()
            .filter(|s| s.stamp.time_ps == 10)
            .map(|s| (
                s.stamp.delta,
                s.nets[&DigitalNetId(0)],
                s.nets[&DigitalNetId(1)],
                s.nets[&DigitalNetId(2)]
            ))
            .collect::<Vec<_>>(),
        vec![
            (0, One, One, One),
            (1, One, Zero, One),
            (2, One, Zero, Zero)
        ]
    );
}

#[test]
fn f5_freezes_only_cyclic_nets_and_strict_mode_errors() {
    let build = || {
        DigitalKernel::new(
            [DigitalNetId(0), DigitalNetId(1)],
            vec![
                d(0, 0, Logic::Zero, Strength::Strong),
                d(1, 1, Logic::Zero, Strength::Strong),
            ],
            vec![ProcessSpec {
                id: ProcessId(0),
                gate: Gate::Not,
                inputs: vec![DigitalNetId(0)],
                output: DriverId(0),
            }],
        )
        .unwrap()
    };
    let mut k = build();
    k.set_limits(Limits {
        max_delta_iterations: 5,
    });
    let report = k.run_until(0).unwrap();
    assert_eq!(k.value(DigitalNetId(0)).unwrap(), Logic::X);
    assert_eq!(k.value(DigitalNetId(1)).unwrap(), Logic::Zero);
    assert!(report
        .diagnostics
        .iter()
        .any(|d| d.kind == DiagnosticKind::OscillationLimit));
    let mut strict = build();
    strict.set_limits(Limits {
        max_delta_iterations: 1,
    });
    strict.set_strict(true);
    assert!(matches!(
        strict.run_until(0),
        Err(DigitalError::Oscillation(_))
    ));
}

#[test]
fn rejects_bad_ids_owners_past_events_and_checks_limits() {
    assert!(matches!(
        DigitalKernel::new(
            [DigitalNetId(0), DigitalNetId(1)],
            vec![d(0, 0, Logic::Zero, Strength::Strong)],
            vec![
                ProcessSpec {
                    id: ProcessId(0),
                    gate: Gate::Buf,
                    inputs: vec![DigitalNetId(0)],
                    output: DriverId(0)
                },
                ProcessSpec {
                    id: ProcessId(1),
                    gate: Gate::Buf,
                    inputs: vec![DigitalNetId(1)],
                    output: DriverId(0)
                },
            ]
        ),
        Err(DigitalError::MultipleDriverOwners { .. })
    ));
    let mut k = DigitalKernel::new(
        [DigitalNetId(0)],
        vec![d(0, 0, Logic::Zero, Strength::Strong)],
        vec![],
    )
    .unwrap();
    assert!(matches!(
        k.schedule(Stimulus {
            time_ps: u64::MAX,
            order: 0,
            driver: DriverId(99),
            drive: Drive::Z
        }),
        Err(DigitalError::UnknownDriver(_))
    ));
    k.run_until(5).unwrap();
    assert!(matches!(
        k.schedule(Stimulus {
            time_ps: 4,
            order: 0,
            driver: DriverId(0),
            drive: Drive::Z
        }),
        Err(DigitalError::PastEvent { .. })
    ));
    assert!(k.run_until(u64::MAX).is_ok());
    assert!(matches!(
        (Stamp {
            time_ps: 0,
            delta: u32::MAX
        })
        .next_delta(),
        Err(DigitalError::TimeOverflow)
    ));
}

#[test]
fn acyclic_budget_exhaustion_preserves_pending_wave_for_resume() {
    let mut kernel = DigitalKernel::new(
        [
            DigitalNetId(0),
            DigitalNetId(1),
            DigitalNetId(2),
            DigitalNetId(3),
        ],
        vec![
            d(0, 0, Logic::One, Strength::Strong),
            d(1, 1, Logic::Zero, Strength::Strong),
            d(2, 2, Logic::Zero, Strength::Strong),
            d(3, 3, Logic::Zero, Strength::Strong),
        ],
        vec![
            ProcessSpec {
                id: ProcessId(0),
                gate: Gate::Buf,
                inputs: vec![DigitalNetId(0)],
                output: DriverId(1),
            },
            ProcessSpec {
                id: ProcessId(1),
                gate: Gate::Buf,
                inputs: vec![DigitalNetId(1)],
                output: DriverId(2),
            },
            ProcessSpec {
                id: ProcessId(2),
                gate: Gate::Buf,
                inputs: vec![DigitalNetId(2)],
                output: DriverId(3),
            },
        ],
    )
    .unwrap();
    kernel.set_limits(Limits {
        max_delta_iterations: 1,
    });
    assert_eq!(
        kernel.run_until(0).unwrap().status,
        RunStatus::BudgetExhausted
    );
    assert_eq!(kernel.value(DigitalNetId(1)).unwrap(), Logic::One);
    assert_eq!(kernel.value(DigitalNetId(2)).unwrap(), Logic::Zero);
    assert_eq!(
        kernel.run_until(0).unwrap().status,
        RunStatus::BudgetExhausted
    );
    assert_eq!(kernel.value(DigitalNetId(2)).unwrap(), Logic::One);
    assert_eq!(kernel.run_until(0).unwrap().status, RunStatus::Complete);
    assert_eq!(kernel.value(DigitalNetId(3)).unwrap(), Logic::One);
}

#[test]
fn initialization_evaluates_unchanged_inputs_without_stimuli() {
    let mut kernel = DigitalKernel::new(
        [DigitalNetId(0), DigitalNetId(1)],
        vec![
            d(0, 0, Logic::Zero, Strength::Strong),
            d(1, 1, Logic::Zero, Strength::Strong),
        ],
        vec![ProcessSpec {
            id: ProcessId(0),
            gate: Gate::Not,
            inputs: vec![DigitalNetId(0)],
            output: DriverId(1),
        }],
    )
    .unwrap();
    assert_eq!(kernel.value(DigitalNetId(1)).unwrap(), Logic::Zero);
    let report = kernel.run_until(0).unwrap();
    assert_eq!(kernel.value(DigitalNetId(1)).unwrap(), Logic::One);
    assert!(report
        .snapshots
        .iter()
        .any(|s| s.stamp.delta == 1 && s.nets[&DigitalNetId(1)] == Logic::One));
}

#[test]
fn external_stimuli_accept_primary_drivers_and_reject_process_outputs() {
    let mut kernel = DigitalKernel::new(
        [DigitalNetId(0), DigitalNetId(1)],
        vec![
            d(0, 0, Logic::Zero, Strength::Strong),
            d(1, 1, Logic::Zero, Strength::Strong),
        ],
        vec![ProcessSpec {
            id: ProcessId(0),
            gate: Gate::Buf,
            inputs: vec![DigitalNetId(0)],
            output: DriverId(1),
        }],
    )
    .unwrap();
    assert!(kernel
        .schedule(Stimulus {
            time_ps: 0,
            order: 0,
            driver: DriverId(0),
            drive: Drive::new(Logic::One, Strength::Strong),
        })
        .is_ok());
    assert!(matches!(
        kernel.schedule(Stimulus {
            time_ps: 1,
            order: 0,
            driver: DriverId(1),
            drive: Drive::new(Logic::Zero, Strength::Strong),
        }),
        Err(DigitalError::ProcessOwnedDriver(DriverId(1)))
    ));
}

#[test]
fn shuffled_construction_replays_identically_and_sparse_stimuli_scale_by_operations() {
    let make = |reverse: bool| {
        let mut drivers = vec![
            d(1, 1, Logic::Zero, Strength::Strong),
            d(0, 0, Logic::Zero, Strength::Strong),
        ];
        if reverse {
            drivers.reverse();
        }
        DigitalKernel::new([DigitalNetId(1), DigitalNetId(0)], drivers, vec![]).unwrap()
    };
    let stimuli: Vec<_> = (0..50_000)
        .map(|i| Stimulus {
            time_ps: i as u64,
            order: 0,
            driver: DriverId((i % 2) as u32),
            drive: Drive::new(
                if i % 2 == 0 { Logic::One } else { Logic::Zero },
                Strength::Strong,
            ),
        })
        .collect();
    let mut a = make(false);
    let mut b = make(true);
    for event in &stimuli {
        a.schedule(*event).unwrap();
        b.schedule(*event).unwrap();
    }
    let ar = a.run_until(49_999).unwrap();
    let br = b.run_until(49_999).unwrap();
    assert_eq!(ar, br);
    assert_eq!(ar.operations, 50_000);

    let fanout = 1_000u32;
    let mut nets: Vec<_> = (0..=fanout).map(DigitalNetId).collect();
    let mut drivers: Vec<_> = (0..=fanout)
        .map(|id| d(id, id, Logic::Zero, Strength::Strong))
        .collect();
    let processes: Vec<_> = (1..=fanout)
        .map(|id| ProcessSpec {
            id: ProcessId(id - 1),
            gate: Gate::Buf,
            inputs: vec![DigitalNetId(0)],
            output: DriverId(id),
        })
        .collect();
    let mut k =
        DigitalKernel::new(nets.drain(..), std::mem::take(&mut drivers), processes).unwrap();
    k.schedule(Stimulus {
        time_ps: 1,
        order: 0,
        driver: DriverId(0),
        drive: Drive::new(Logic::One, Strength::Strong),
    })
    .unwrap();
    assert_eq!(
        k.run_until(1).unwrap().operations,
        1 + 2 * u64::from(fanout)
    );
}
