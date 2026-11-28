use neocicu_model::netlist::{Design, Sheet};
use neocicu_model::{Component, ComponentKind};
use neocicu_persistence::{
    load, save, AssemblyVariant, Error, Occurrence, Project, Workspace, WORKSPACE_FILE,
};

fn workspace() -> Workspace {
    let mut root = Sheet::default();
    root.instances.insert("left".into(), "divider".into());
    root.instances.insert("right".into(), "divider".into());
    let mut divider = Sheet::default();
    divider
        .model
        .add(Component::new("R1", ComponentKind::Resistor, "1k").with_id("resistor"));
    let design = Design {
        sheets: [("main".into(), root), ("divider".into(), divider)].into(),
        ..Default::default()
    };
    let mut workspace = Workspace::new(Project {
        root: "main".into(),
        design,
    });
    workspace.variants.insert(
        "one-channel".into(),
        AssemblyVariant {
            unpopulated: [occurrence("right")].into(),
        },
    );
    workspace.bom_groups.insert(
        "channel-resistors".into(),
        [occurrence("left"), occurrence("right")].into(),
    );
    workspace
}

fn occurrence(instance: &str) -> Occurrence {
    Occurrence {
        path: vec![instance.into()],
        component: "resistor".into(),
    }
}

#[test]
fn workspace_roundtrip_keeps_reused_sheets_and_applies_variant_per_instance() {
    let directory = tempfile::tempdir().unwrap();
    let original = workspace();
    original.save(directory.path()).unwrap();
    let path = directory.path().join(WORKSPACE_FILE);
    let first_save = std::fs::read(&path).unwrap();
    let restored = Workspace::load(directory.path()).unwrap();

    let flat = restored.project.design.flatten("main").unwrap();
    assert_eq!(flat.components().len(), 2);
    assert_eq!(restored.project.design.sheets.len(), 2);
    assert_eq!(restored.assembly(None).unwrap().len(), 2);
    let selected = restored.assembly(Some("one-channel")).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].occurrence, occurrence("left"));
    assert_eq!(selected[0].group, Some("channel-resistors"));
    assert!(matches!(
        restored.assembly(Some("missing")),
        Err(Error::Invalid(_))
    ));

    restored.save(directory.path()).unwrap();
    assert_eq!(first_save, std::fs::read(path).unwrap());
}

#[test]
fn invalid_assembly_metadata_cannot_overwrite_valid_workspace() {
    let directory = tempfile::tempdir().unwrap();
    let mut source = workspace();
    source.save(directory.path()).unwrap();
    let path = directory.path().join(WORKSPACE_FILE);
    let saved = std::fs::read(&path).unwrap();

    source
        .variants
        .get_mut("one-channel")
        .unwrap()
        .unpopulated
        .insert(occurrence("unknown"));
    assert!(matches!(
        source.save(directory.path()),
        Err(Error::Invalid(_))
    ));
    assert_eq!(saved, std::fs::read(&path).unwrap());

    let mut invalid: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    invalid["bom_groups"]["another"] = serde_json::json!([occurrence("left")]);
    std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
    assert!(matches!(
        Workspace::load(directory.path()),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn standalone_project_import_and_unknown_embedded_schema() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("source.ncic");
    save(&file, &workspace().project).unwrap();
    Workspace::new(load(&file).unwrap())
        .save(directory.path())
        .unwrap();
    let restored = Workspace::load(directory.path()).unwrap();
    assert_eq!(restored.assembly(None).unwrap().len(), 2);
    assert!(restored.variants.is_empty());
    assert!(restored.bom_groups.is_empty());

    let path = directory.path().join(WORKSPACE_FILE);
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    json["project"]["format"] = "neocicu-project/2".into();
    std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    assert!(
        matches!(Workspace::load(directory.path()), Err(Error::UnsupportedFormat(format)) if format == "neocicu-project/2")
    );
}
