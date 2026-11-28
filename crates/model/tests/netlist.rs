use neocicu_model::netlist::*;
use neocicu_model::{Component, ComponentKind, Pin, PinKind};

fn design(root: Sheet) -> Design {
    Design {
        sheets: [("main".into(), root)].into(),
        ..Design::default()
    }
}

fn component(id: &str, reference: &str, pins: &[(&str, PinKind)]) -> Component {
    Component::new(reference, ComponentKind::Other, "")
        .with_id(id)
        .with_pins(pins.iter().map(|&(id, kind)| Pin::new(id, kind)).collect())
}

fn scoped<T>(path: &[&str], local: T) -> Scoped<T> {
    Scoped {
        path: path.iter().map(|&id| id.into()).collect(),
        local,
    }
}

fn child(instance: &str, port: &str) -> Endpoint {
    Endpoint::ChildPort {
        instance: instance.into(),
        port: port.into(),
    }
}

#[test]
fn wires_extract_transitive_nets_by_stable_pin_identity() {
    use PinKind::*;

    let junction = Terminal::Junction("j".into());
    let pin_a = Endpoint::pin("a", "p");
    let pin_b = Endpoint::pin("b", "supply");
    let other_a = Endpoint::pin("a", "other");
    let other_b = Endpoint::pin("b", "other");
    let mut sheet = Sheet {
        junctions: ["j".into(), "unused".into()].into(),
        ports: ["unused".into()].into(),
        wires: vec![
            Wire(pin_a.clone(), junction.clone().into()),
            Wire(pin_b, junction.clone().into()),
            Wire(other_a, other_b),
            Wire(junction.into(), pin_a), // cycle/repeated edge
        ],
        ..Sheet::default()
    };
    sheet.model.add(component(
        "a",
        "U1",
        &[("p", Passive), ("other", Passive), ("nc", NoConnect)],
    ));
    sheet.model.add(component(
        "b",
        "U2",
        &[("supply", PowerIn), ("other", Passive), ("open", Input)],
    ));
    let mut design = design(sheet);
    let flat = design.flatten("main").unwrap();
    let a = scoped(&[], "a".into());
    let b = scoped(&[], "b".into());
    let power_id = NetId::Implicit(scoped(
        &[],
        Terminal::Pin {
            component: "a".into(),
            pin: "p".into(),
        },
    ));
    let power = &flat.nets()[&power_id];
    assert_eq!(power.name, None);
    assert_eq!(power.class, NetClass::Power);
    assert_eq!(power.nodes.len(), 3);
    assert_eq!(flat.net_for_pin(&a, &"p".into()), Some(&power_id));
    assert_eq!(flat.net_for_pin(&b, &"supply".into()), Some(&power_id));
    let signal = flat.net_for_pin(&a, &"other".into()).unwrap();
    assert_ne!(signal, &power_id);
    assert_eq!(flat.net_for_pin(&b, &"other".into()), Some(signal));
    assert_eq!(flat.nets()[signal].class, NetClass::Signal);
    assert_eq!(flat.net_for_pin(&a, &"nc".into()), None);
    assert_eq!(flat.net_for_pin(&b, &"open".into()), None);
    assert_eq!(flat.nets().len(), 2);
    let expected = flat.nets().clone();

    let sheet = design.sheets.get_mut("main").unwrap();
    sheet.wires.reverse();
    for Wire(a, b) in &mut sheet.wires {
        std::mem::swap(a, b);
    }
    sheet.model.components.reverse();
    for component in &mut sheet.model.components {
        component.reference.push('X');
        component.pins.reverse();
    }
    assert_eq!(design.flatten("main").unwrap().nets(), &expected);
}

#[test]
fn explicit_membership_merges_overlapping_declarations_not_matching_labels() {
    let mut sheet = Sheet::default();
    sheet.model.add(component(
        "device",
        "U1",
        &[
            ("a", PinKind::PowerOut),
            ("b", PinKind::Passive),
            ("c", PinKind::Passive),
            ("d", PinKind::Passive),
        ],
    ));
    for (id, pins, name) in [
        ("aa", &["a", "b"][..], None),
        ("bb", &["b", "c"][..], Some("0")),
        ("cc", &["d"][..], Some("0")),
    ] {
        sheet.nets.insert(
            id.into(),
            NetDeclaration {
                endpoints: pins
                    .iter()
                    .map(|&pin| Endpoint::pin("device", pin))
                    .collect(),
                name: name.map(str::to_string),
                class: Some(NetClass::Custom("bus".into())),
                ground: false,
            },
        );
    }
    let mut design = design(sheet);
    design.custom_classes.insert("bus".into());
    let flat = design.flatten("main").unwrap();
    let id = NetId::Explicit(scoped(&[], "aa".into()));
    let merged = &flat.nets()[&id];
    assert_eq!(merged.nodes.len(), 3);
    assert_eq!(merged.class, NetClass::Custom("bus".into()));
    assert_eq!(merged.name.as_deref(), Some("0"));
    assert_eq!(
        merged.declarations,
        [
            (scoped(&[], "aa".into()), None),
            (scoped(&[], "bb".into()), Some("0".into())),
        ]
        .into()
    );
    let device = scoped(&[], "device".into());
    assert_eq!(flat.net_for_pin(&device, &"c".into()), Some(&id));
    assert_eq!(
        flat.net_for_pin(&device, &"d".into()),
        Some(&NetId::Explicit(scoped(&[], "cc".into())))
    );
    assert!(!flat.nets().contains_key(&NetId::Ground));
    assert_eq!(flat.nets().len(), 2);
}

#[test]
fn repeated_nested_sheets_join_only_through_ports_or_global_ground() {
    let mut leaf = Sheet {
        ports: ["sig".into(), "unused".into()].into(),
        wires: vec![Wire(
            Terminal::Port("sig".into()).into(),
            Endpoint::pin("device", "signal"),
        )],
        nets: [
            (
                "local".into(),
                NetDeclaration {
                    endpoints: vec![Endpoint::pin("device", "signal")],
                    name: Some("GND".into()),
                    ..NetDeclaration::default()
                },
            ),
            (
                "return".into(),
                NetDeclaration {
                    endpoints: vec![Endpoint::pin("device", "return")],
                    ground: true,
                    ..NetDeclaration::default()
                },
            ),
        ]
        .into(),
        ..Sheet::default()
    };
    leaf.model.add(component(
        "device",
        "U1",
        &[("signal", PinKind::Input), ("return", PinKind::Passive)],
    ));
    let middle = Sheet {
        ports: ["sig".into()].into(),
        instances: [("b".into(), "leaf".into())].into(),
        wires: vec![Wire(Terminal::Port("sig".into()).into(), child("b", "sig"))],
        ..Sheet::default()
    };
    let mut root = Sheet {
        instances: [("a".into(), "middle".into()), ("a/b".into(), "leaf".into())].into(),
        wires: vec![Wire(Endpoint::pin("root", "out"), child("a", "sig"))],
        nets: [(
            "root-ground".into(),
            NetDeclaration {
                endpoints: vec![Endpoint::pin("root", "return")],
                name: Some("return".into()),
                ground: true,
                ..NetDeclaration::default()
            },
        )]
        .into(),
        ..Sheet::default()
    };
    root.model.add(component(
        "root",
        "U1",
        &[("out", PinKind::Output), ("return", PinKind::Passive)],
    ));
    let mut design = design(root);
    design
        .sheets
        .extend([("middle".into(), middle), ("leaf".into(), leaf)]);
    let flat = design.flatten("main").unwrap();
    let root = scoped(&[], "root".into());
    let nested = scoped(&["a", "b"], "device".into());
    let direct = scoped(&["a/b"], "device".into());
    assert_eq!(flat.components().len(), 3);
    assert_eq!(flat.components()[&nested].reference, "U1");
    let nested_net = NetId::Explicit(scoped(&["a", "b"], "local".into()));
    let direct_net = NetId::Explicit(scoped(&["a/b"], "local".into()));
    assert_eq!(flat.net_for_pin(&root, &"out".into()), Some(&nested_net));
    assert_eq!(
        flat.net_for_pin(&nested, &"signal".into()),
        Some(&nested_net)
    );
    assert_eq!(
        flat.net_for_pin(&direct, &"signal".into()),
        Some(&direct_net)
    );
    let ground = &flat.nets()[&NetId::Ground];
    assert_eq!(ground.name.as_deref(), Some("0"));
    assert_eq!(ground.class, NetClass::Power);
    assert_eq!(ground.declarations.len(), 3);
    for device in [root, nested, direct] {
        assert_eq!(
            flat.net_for_pin(&device, &"return".into()),
            Some(&NetId::Ground)
        );
    }
    assert_eq!(flat.nets().len(), 3);
    assert_eq!(flat.nets()[&nested_net].nodes.len(), 4);
    assert_eq!(flat.nets()[&direct_net].name.as_deref(), Some("GND"));
    assert_eq!(
        flat.net_at(&scoped(&["a", "b"], Terminal::Port("unused".into()))),
        None
    );
}

#[test]
fn malformed_endpoint_references_are_diagnosed_at_the_source_instance() {
    use EndpointProblem::*;
    for (endpoint, problem) in [
        (Endpoint::pin("missing", "p"), UnknownComponent),
        (Endpoint::pin("device", "missing"), UnknownPin),
        (Endpoint::pin("device", "nc"), NoConnectPin),
        (Terminal::Junction("missing".into()).into(), UnknownJunction),
        (Terminal::Port("missing".into()).into(), UnknownPort),
        (child("missing", "p"), UnknownInstance),
        (child("leaf", "missing"), UnknownChildPort),
    ] {
        let mut middle = Sheet {
            instances: [("leaf".into(), "leaf".into())].into(),
            wires: vec![Wire(endpoint.clone(), Endpoint::pin("device", "p"))],
            ..Sheet::default()
        };
        middle.model.add(component(
            "device",
            "U1",
            &[("p", PinKind::Passive), ("nc", PinKind::NoConnect)],
        ));
        let mut design = design(Sheet {
            instances: [("middle".into(), "middle".into())].into(),
            ..Sheet::default()
        });
        design
            .sheets
            .extend([("middle".into(), middle), ("leaf".into(), Sheet::default())]);
        assert_eq!(
            design.flatten("main").unwrap_err(),
            NetlistError {
                path: vec!["middle".into()],
                kind: ErrorKind::InvalidEndpoint { endpoint, problem },
            }
        );
    }
}

#[test]
fn cycles_and_missing_sheet_definitions_are_errors() {
    let mut design = design(Sheet {
        instances: [("child".into(), "child-sheet".into())].into(),
        ..Sheet::default()
    });
    assert_eq!(
        design.flatten("missing").unwrap_err().kind,
        ErrorKind::UnknownSheet("missing".into())
    );
    assert_eq!(
        design.flatten("main").unwrap_err(),
        NetlistError {
            path: vec!["child".into()],
            kind: ErrorKind::UnknownSheet("child-sheet".into()),
        }
    );
    design.sheets.insert(
        "child-sheet".into(),
        Sheet {
            instances: [("back".into(), "main".into())].into(),
            ..Sheet::default()
        },
    );
    assert_eq!(
        design.flatten("main").unwrap_err(),
        NetlistError {
            path: vec!["child".into(), "back".into()],
            kind: ErrorKind::RecursiveSheet("main".into()),
        }
    );
}

#[test]
fn rejects_empty_declarations_unknown_classes_and_conflicting_overrides() {
    let mut sheet = Sheet {
        junctions: ["a".into(), "b".into()].into(),
        nets: [("a".into(), NetDeclaration::default())].into(),
        ..Sheet::default()
    };
    assert_eq!(
        design(sheet.clone()).flatten("main").unwrap_err().kind,
        ErrorKind::EmptyNet("a".into())
    );
    sheet.nets.insert(
        "a".into(),
        NetDeclaration {
            endpoints: vec![Terminal::Junction("a".into()).into()],
            class: Some(NetClass::Custom("unregistered".into())),
            ground: true,
            name: None,
        },
    );
    assert_eq!(
        design(sheet.clone()).flatten("main").unwrap_err().kind,
        ErrorKind::UnknownClass {
            net: "a".into(),
            class: "unregistered".into(),
        }
    );
    sheet.nets.get_mut("a").unwrap().class = Some(NetClass::Signal);
    sheet.nets.insert(
        "b".into(),
        NetDeclaration {
            endpoints: vec![Terminal::Junction("b".into()).into()],
            class: Some(NetClass::Power),
            ground: true,
            name: None,
        },
    );
    assert_eq!(
        design(sheet).flatten("main").unwrap_err().kind,
        ErrorKind::ConflictingClasses {
            net: "b".into(),
            first: NetClass::Signal,
            second: NetClass::Power,
        }
    );
}

#[test]
fn rejects_ambiguous_component_and_pin_identities() {
    let mut sheet = Sheet::default();
    sheet.model.add(component(
        "x",
        "U1",
        &[("p", PinKind::Input), ("p", PinKind::Output)],
    ));
    assert_eq!(
        design(sheet.clone()).flatten("main").unwrap_err().kind,
        ErrorKind::InvalidPinId {
            component: "x".into(),
            pin: "p".into(),
        },
    );
    sheet.model.components[0].pins.pop();
    sheet.model.add(component("x", "U2", &[]));
    assert_eq!(
        design(sheet).flatten("main").unwrap_err().kind,
        ErrorKind::DuplicateComponent("x".into()),
    );
}
