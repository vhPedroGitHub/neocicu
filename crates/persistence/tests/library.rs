use neocicu_model::{FootprintRef, ModelKind, ModelRef, Resource3DRef, SymbolRef};
use neocicu_persistence::library::{
    import_kicad_footprint, import_kicad_symbols, import_spice, Asset, AssetKind, Catalog, Error,
    NamedAsset, Scope, Selection, MAX_IMPORT_BYTES,
};

const SYMBOLS: &str = r#"
(kicad_symbol_lib
  (version 20231120)
  (generator neocicu_tests)
  (symbol "Fixture Ω"
    (property "Description" "Has parentheses () and an escaped quote \"")
    (symbol "Fixture Ω_1_1" (rectangle (start -1 1) (end 1 -1))))
  (symbol "Child" (extends "Fixture Ω")))
"#;
const FOOTPRINT: &str = r#"
(footprint "Fixture"
  (version 20240108)
  (generator neocicu_tests)
  (layer "F.Cu"))
"#;
const MODELS: &str = "* Synthetic parser fixture\n.MODEL MockD D (\n+ IS=1e-12)\n\
    .SUBCKT wrapper A B\nD1 A B MockD\n.EnDs WRAPPER\n";

#[test]
fn kicad_import_preserves_complete_records_and_ignores_nested_symbol_names() {
    let symbols = import_kicad_symbols(SYMBOLS.as_bytes()).unwrap();
    assert_eq!(symbols.len(), 2);
    assert_eq!(symbols[0].name, "Fixture Ω");
    assert!(
        matches!(&symbols[0].asset, Asset::KicadSymbol(source) if source.contains("Fixture Ω_1_1") && source.contains("rectangle"))
    );
    assert_eq!(
        symbols[1],
        NamedAsset {
            name: "Child".into(),
            asset: Asset::KicadSymbol(r#"(symbol "Child" (extends "Fixture Ω"))"#.into()),
        }
    );
    let footprint = import_kicad_footprint(FOOTPRINT.as_bytes()).unwrap();
    assert_eq!(footprint.name, "Fixture");
    assert_eq!(
        footprint.asset,
        Asset::KicadFootprint(FOOTPRINT.trim().into())
    );
}

#[test]
fn spice_import_preserves_model_continuations_and_subcircuit_contents() {
    let assets = import_spice(MODELS.as_bytes()).unwrap();
    assert_eq!(
        assets,
        [
            NamedAsset {
                name: "MockD".into(),
                asset: Asset::Spice(".MODEL MockD D (\n+ IS=1e-12)\n".into()),
            },
            NamedAsset {
                name: "wrapper".into(),
                asset: Asset::Spice(".SUBCKT wrapper A B\nD1 A B MockD\n.EnDs WRAPPER\n".into()),
            },
        ]
    );
    let mut catalog = Catalog::default();
    catalog
        .register(Scope::Global, "fixture", "v1", assets)
        .unwrap();
    let found = catalog
        .resolve(Selection {
            kind: AssetKind::Spice,
            name: "mOcKd",
            namespace: Some("fixture"),
            version: Some("v1"),
        })
        .unwrap();
    assert_eq!(found.scope, Scope::Global);
    assert!(matches!(found.asset, Asset::Spice(_)));
}

#[test]
fn resolution_shadows_global_assets_and_pins_exact_versions() {
    let mut catalog = Catalog::default();
    let parse = || import_kicad_symbols(SYMBOLS.as_bytes()).unwrap();
    catalog
        .register(Scope::Global, "fixture", "1", parse())
        .unwrap();
    catalog
        .register(Scope::Project, "fixture", "2", parse())
        .unwrap();
    let request = Selection {
        kind: AssetKind::Symbol,
        name: "Fixture Ω",
        namespace: Some("fixture"),
        version: None,
    };
    let current = catalog.resolve(request).unwrap();
    assert_eq!((current.scope, current.version), (Scope::Project, "2"));
    let pinned = catalog
        .resolve(Selection {
            version: Some("1"),
            ..request
        })
        .unwrap();
    assert_eq!((pinned.scope, pinned.version), (Scope::Global, "1"));
    catalog
        .register(Scope::Project, "fixture", "3", parse())
        .unwrap();
    let ambiguous = catalog.resolve(request).unwrap_err();
    assert!(matches!(ambiguous, Error::Ambiguous(_)));
    assert!(ambiguous
        .to_string()
        .contains("pin an exact namespace or version"));
    assert!(matches!(
        catalog.resolve(Selection {
            version: Some("4"),
            ..request
        }),
        Err(Error::Missing(_))
    ));
}

#[test]
fn duplicate_registration_keeps_catalog_unchanged() {
    let mut catalog = Catalog::default();
    let assets = import_spice(".model A D\n.model a D\n".as_bytes()).unwrap();
    assert!(matches!(
        catalog.register(Scope::Project, "fixture", "1", assets),
        Err(Error::Duplicate(_))
    ));
    assert!(matches!(
        catalog.resolve(Selection {
            kind: AssetKind::Spice,
            name: "a",
            namespace: None,
            version: None
        }),
        Err(Error::Missing(_))
    ));
}

#[test]
fn import_rejects_malformed_or_unbounded_sources() {
    assert!(matches!(
        import_kicad_symbols(&b"(kicad_symbol_lib (symbol X"[..]),
        Err(Error::Invalid(_))
    ));
    let deeply_nested = format!("(footprint test {}{})", "(".repeat(64), ")".repeat(64));
    assert!(matches!(
        import_kicad_footprint(deeply_nested.as_bytes()),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        import_spice(&b".subckt X A B\n.include file.lib\n.ends X"[..]),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        import_spice(&b".subckt X A B\n.ends Y"[..]),
        Err(Error::Invalid(_))
    ));
    let large = std::io::repeat(b' ').take((MAX_IMPORT_BYTES + 1) as u64);
    assert!(matches!(import_spice(large), Err(Error::TooLarge)));
}

#[test]
fn component_references_resolve_through_catalog_helpers() {
    let mut catalog = Catalog::default();
    catalog
        .register(
            Scope::Global,
            "fixture",
            "7",
            [
                NamedAsset {
                    name: "R".into(),
                    asset: Asset::KicadSymbol("(symbol \"R\")".into()),
                },
                NamedAsset {
                    name: "R_0603".into(),
                    asset: Asset::KicadFootprint("(footprint \"R_0603\")".into()),
                },
                NamedAsset {
                    name: "case".into(),
                    asset: Asset::Model3d {
                        format: "step".into(),
                        contents: vec![1, 2, 3],
                    },
                },
                NamedAsset {
                    name: "MOCKD".into(),
                    asset: Asset::Spice(".model MOCKD D\n".into()),
                },
            ],
        )
        .unwrap();

    let symbol = SymbolRef::new("R").with_library("fixture");
    let found = catalog
        .resolve(Selection::symbol(&symbol, Some("7")))
        .unwrap();
    assert_eq!(
        (found.scope, found.namespace, found.version),
        (Scope::Global, "fixture", "7")
    );
    assert!(matches!(found.asset, Asset::KicadSymbol(_)));

    let footprint = FootprintRef::new("R_0603").with_library("fixture");
    let found = catalog
        .resolve(Selection::footprint(&footprint, Some("7")))
        .unwrap();
    assert!(matches!(found.asset, Asset::KicadFootprint(_)));

    let resource = Resource3DRef::new("case")
        .with_library("fixture")
        .with_format("step");
    let found = catalog
        .resolve(Selection::model_3d(&resource, Some("7")))
        .unwrap();
    assert!(matches!(found.asset, Asset::Model3d { format, .. } if format == "step"));

    let spice = ModelRef::spice("mockd").with_library("fixture");
    let found = catalog
        .resolve(Selection::spice_model(&spice, Some("7")).unwrap())
        .unwrap();
    assert!(matches!(found.asset, Asset::Spice(_)));

    let behavioral = ModelRef::new("counter", ModelKind::Behavioral).with_library("fixture");
    assert!(matches!(
        Selection::spice_model(&behavioral, Some("7")),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        catalog.resolve(Selection::symbol(&symbol, Some("8"))),
        Err(Error::Missing(_))
    ));
}

#[test]
fn spice_import_rejects_stray_continuations_and_unnamed_declarations() {
    let stray = ".model A D\n.subckt wrapper A B\nD1 A B A\n.ends wrapper\n+ IS=1e-12\n";
    assert!(matches!(
        import_spice(stray.as_bytes()),
        Err(Error::Invalid(_))
    ));

    let missing_subcircuit = import_spice(&b".subckt\n.ends X"[..]).unwrap_err();
    assert!(missing_subcircuit.to_string().contains("subcircuit name"));
    let missing_model = import_spice(&b".model\n"[..]).unwrap_err();
    assert!(missing_model.to_string().contains("model name"));
}

use std::io::Read;
