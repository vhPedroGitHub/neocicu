use neocicu_model::netlist::{Design, Endpoint, NetDeclaration, Sheet, Terminal, Wire};
use neocicu_model::{Component, ComponentKind, Parameter, Pin, PinKind};
use neocicu_persistence::{
    from_reader, load, load_backup, save, save_backup, to_vec, Error, Project, MAX_BYTES,
};

fn project() -> Project {
    let mut child = Sheet::default();
    child.ports.insert("p".into());
    child.model.add(
        Component::new("R1", ComponentKind::Resistor, "1k")
            .with_id("stable-r")
            .with_pin(Pin::new("a", PinKind::Passive)),
    );
    child.wires.push(Wire(
        Endpoint::pin("stable-r", "a"),
        Terminal::Port("p".into()).into(),
    ));
    let mut root = Sheet::default();
    root.instances.insert("child-1".into(), "child".into());
    root.junctions.insert("j".into());
    root.nets.insert(
        "supply".into(),
        NetDeclaration {
            endpoints: vec![
                Terminal::Junction("j".into()).into(),
                Endpoint::ChildPort {
                    instance: "child-1".into(),
                    port: "p".into(),
                },
            ],
            name: Some("VCC".into()),
            ..Default::default()
        },
    );
    let mut design = Design::default();
    design.sheets.insert("main".into(), root);
    design.sheets.insert("child".into(), child);
    Project {
        root: "main".into(),
        design,
    }
}

#[test]
fn finite_float_roundtrip() {
    let mut state = 0x123456789abcdef0u64;
    let mut p = project();
    let component = &mut p.design.sheets.get_mut("child").unwrap().model.components[0];
    for (name, bits) in [
        ("rounding_regression", 8232370198018787527),
        ("negative_zero", (-0.0f64).to_bits()),
        ("min_subnormal", 1),
        ("max_finite", f64::MAX.to_bits()),
    ] {
        component
            .parameters
            .push(Parameter::number(name, f64::from_bits(bits)));
    }
    for _ in 0..10_000 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let number = f64::from_bits(state);
        if number.is_finite() {
            component
                .parameters
                .push(Parameter::number(format!("p{state}"), number));
        }
    }
    let bytes = to_vec(&p).unwrap();
    let restored = from_reader(bytes.as_slice()).unwrap();
    let a = &p.design.sheets["child"].model.components[0].parameters;
    let b = &restored.design.sheets["child"].model.components[0].parameters;
    for (left, right) in a.iter().zip(b) {
        assert_eq!(
            left.value.as_f64().unwrap().to_bits(),
            right.value.as_f64().unwrap().to_bits(),
            "{}",
            left.name
        );
    }
}

#[test]
fn explicit_backup_recovery_is_non_destructive() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("project.ncic");
    let backup = dir.path().join("backup.ncic");
    save(&original, &project()).unwrap();
    save_backup(&backup, &load(&original).unwrap()).unwrap();
    let saved_backup = std::fs::read(&backup).unwrap();
    assert!(save_backup(&backup, &project()).is_err());
    assert_eq!(std::fs::read(&backup).unwrap(), saved_backup);

    std::fs::write(&original, b"corrupted").unwrap();
    assert!(load(&original).is_err());
    let recovered = load_backup(&backup).unwrap();
    assert_eq!(recovered.root, "main");
    assert_eq!(std::fs::read(&original).unwrap(), b"corrupted");
    save(&original, &recovered).unwrap();
    let original_bytes = std::fs::read(&original).unwrap();
    std::fs::write(&backup, b"invalid backup").unwrap();
    assert!(load_backup(&backup).is_err());
    assert_eq!(std::fs::read(&original).unwrap(), original_bytes);
}

#[test]
fn hierarchical_roundtrip_is_deterministic_and_source_only() {
    let source = project();
    let bytes = to_vec(&source).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(text.contains("stable-r"));
    assert!(!text.contains("flat_netlist"));
    let restored = from_reader(bytes.as_slice()).unwrap();
    assert_eq!(
        source.design.flatten("main").unwrap(),
        restored.design.flatten("main").unwrap()
    );
    assert_eq!(bytes, to_vec(&restored).unwrap());
}

#[test]
fn first_published_format_remains_readable() {
    // Keep the input independent of the current writer so this test can
    // detect backwards-incompatible changes when the schema evolves.
    let v1 = br#"{
        "format": "neocicu-project/1",
        "root": "main",
        "design": {
            "custom_classes": ["supply"],
            "sheets": {
                "main": {
                    "model": {"components": []},
                    "junctions": ["supply-junction"],
                    "ports": [],
                    "instances": {},
                    "wires": [],
                    "nets": {
                        "supply-net": {
                            "endpoints": [{"type": "junction", "id": "supply-junction"}],
                            "name": "VCC",
                            "class": {"type": "custom", "id": "supply"},
                            "ground": false
                        }
                    }
                }
            }
        }
    }"#;
    let restored = from_reader(v1.as_slice()).unwrap();
    assert_eq!(restored.root, "main");
    assert!(restored.design.custom_classes.contains("supply"));
    let supply = &restored.design.sheets["main"].nets["supply-net"];
    assert_eq!(supply.name.as_deref(), Some("VCC"));
    assert_eq!(
        supply.endpoints,
        [Endpoint::from(Terminal::Junction("supply-junction".into()))]
    );
}

#[test]
fn invalid_versions_and_graphs_are_rejected() {
    let bytes = to_vec(&project()).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    for version in ["neocicu-project/0", "neocicu-project/2", "other/1"] {
        assert!(matches!(
            from_reader(text.replace("neocicu-project/1", version).as_bytes()),
            Err(Error::UnsupportedFormat(_))
        ));
    }
    assert!(from_reader(b"{broken".as_slice()).is_err());
    let unknown = text.replace("\"kind\": \"resistor\"", "\"kind\": \"unknown_new_kind\"");
    assert_ne!(unknown, text);
    assert!(matches!(
        from_reader(unknown.as_bytes()),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        from_reader(vec![b' '; MAX_BYTES + 1].as_slice()),
        Err(Error::TooLarge)
    ));
    let mut invalid = project();
    invalid
        .design
        .sheets
        .get_mut("main")
        .unwrap()
        .instances
        .insert("bad".into(), "missing".into());
    assert!(matches!(to_vec(&invalid), Err(Error::Invalid(_))));
    let mut unused = project();
    unused.design.sheets.insert(
        "unused".into(),
        Sheet {
            instances: [("cycle".into(), "unused".into())].into(),
            ..Default::default()
        },
    );
    assert!(to_vec(&unused).is_err());
}

#[test]
fn atomic_save_replaces_file_and_preserves_original_on_validation_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.ncic");
    std::fs::write(&path, b"original").unwrap();
    let mut invalid = project();
    invalid.root = "missing".into();
    assert!(save(&path, &invalid).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    save(&path, &project()).unwrap();
    assert_eq!(load(&path).unwrap().root, "main");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
