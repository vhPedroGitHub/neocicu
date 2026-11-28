use neocicu_model::netlist::{Design, Endpoint, NetDeclaration, Sheet, Terminal, Wire};
use neocicu_model::{Component, ComponentKind, Pin, PinKind};
use neocicu_persistence::{from_reader, load, save, to_vec, Error, Project, MAX_BYTES};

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
