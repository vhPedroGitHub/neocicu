use neocicu_model::library::{
    Bundle, Category, ComponentLibrary, DeviceDescriptor, Directionality, DocumentationRef,
    SearchQuery,
};
use neocicu_model::source::{
    FileDrivenWaveform, FileSourceRef, SourceQuantity, SourceRole, SourceSpec, Waveform,
};
use neocicu_model::{FootprintRef, ModelKind, ModelRef, Resource3DRef, SymbolRef};
use neocicu_persistence::library::{
    Asset, AssetKind, Catalog, Error, NamedAsset, Scope, Selection,
};

fn fixture_bundle() -> Bundle {
    Bundle::new("R_0603", "Resistor 0603", Category::Passive, "v1")
        .with_description("Board resistor")
        .with_keyword("smd")
        .with_symbol(SymbolRef::new("R").with_library("fixture"))
        .with_footprint(FootprintRef::new("R_0603").with_library("fixture"))
        .with_resource_3d(
            Resource3DRef::new("case")
                .with_library("fixture")
                .with_format("step"),
        )
        .with_spice(ModelRef::spice("mOcKd").with_library("fixture"))
        .with_documentation(DocumentationRef::new("manual.pdf").with_library("fixture"))
}

fn fixture_catalog() -> Catalog {
    let mut catalog = Catalog::default();
    catalog
        .register(
            Scope::Global,
            "fixture",
            "v1",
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
                    name: "MockD".into(),
                    asset: Asset::Spice(".model MockD D\n".into()),
                },
                NamedAsset {
                    name: "manual.pdf".into(),
                    asset: Asset::Documentation("inert manual text".into()),
                },
            ],
        )
        .unwrap();
    catalog
}

#[test]
fn waveform_assets_resolve_at_the_pinned_version_with_project_precedence() {
    let mut catalog = Catalog::default();
    for (scope, version, csv) in [
        (Scope::Global, "v1", "time_s,value_v\n0,2\n1,6\n"),
        (Scope::Project, "v1", "time_s,value_v\n0,4\n1,8\n"),
        (Scope::Project, "v2", "time_s,value_v\n0,12\n1,16\n"),
    ] {
        catalog
            .register(
                scope,
                "stimuli",
                version,
                [NamedAsset {
                    name: "wave.csv".into(),
                    asset: Asset::WaveformCsv(csv.as_bytes().to_vec()),
                }],
            )
            .unwrap();
    }
    let reference = FileSourceRef::new("wave.csv", "csv", "v1").with_library("stimuli");
    let source = SourceSpec::new(
        SourceQuantity::Voltage,
        SourceRole::Independent,
        Waveform::FileDriven(FileDrivenWaveform::new(reference.clone())),
    );
    assert_eq!(
        catalog.prepare_waveform(&source).unwrap().sample(0.5),
        Ok(6.0)
    );
    assert!(matches!(
        catalog.waveform_bytes(&FileSourceRef { version: "v3".into(), ..reference }),
        Err(Error::Missing(name)) if name == "wave.csv"
    ));
}

#[test]
fn bundle_resolves_every_artifact_at_its_pinned_release() {
    let catalog = fixture_catalog();
    let bundle = fixture_bundle();
    let resolved = catalog.resolve_bundle(&bundle).unwrap();

    let symbol = resolved.symbol.unwrap();
    assert_eq!(symbol.version, "v1");
    assert!(matches!(symbol.asset, Asset::KicadSymbol(_)));
    let footprint = resolved.footprint.unwrap();
    assert!(matches!(footprint.asset, Asset::KicadFootprint(_)));
    assert!(matches!(
        resolved.resources_3d[0].asset,
        Asset::Model3d { ref format, .. } if format == "step"
    ));
    assert!(matches!(resolved.spice[0].asset, Asset::Spice(_)));
    assert_eq!(
        resolved.documentation[0].asset.kind(),
        AssetKind::Documentation
    );
    assert!(matches!(
        resolved.documentation[0].asset,
        Asset::Documentation(text) if text == "inert manual text"
    ));
}

#[test]
fn bundle_resolution_is_atomic_and_validates_before_lookup() {
    let mut catalog = Catalog::default();
    catalog
        .register(
            Scope::Global,
            "fixture",
            "v1",
            [NamedAsset {
                name: "R".into(),
                asset: Asset::KicadSymbol("(symbol \"R\")".into()),
            }],
        )
        .unwrap();
    assert!(matches!(
        catalog.resolve_bundle(&fixture_bundle()),
        Err(Error::Missing(_))
    ));

    let mut invalid = fixture_bundle();
    invalid.spice[0].kind = ModelKind::Behavioral;
    assert!(matches!(
        catalog.resolve_bundle(&invalid),
        Err(Error::InvalidBundle(_))
    ));

    let mut no_release = fixture_bundle();
    no_release.version.clear();
    assert!(matches!(
        catalog.resolve_bundle(&no_release),
        Err(Error::InvalidBundle(_))
    ));
}

#[test]
fn documentation_selection_uses_the_exact_release() {
    let catalog = fixture_catalog();
    let reference = DocumentationRef::new("manual.pdf").with_library("fixture");
    let found = catalog
        .resolve(Selection::documentation(&reference, Some("v1")))
        .unwrap();
    assert_eq!((found.scope, found.version), (Scope::Global, "v1"));
    assert!(matches!(
        catalog.resolve(Selection::documentation(&reference, Some("v2"))),
        Err(Error::Missing(_))
    ));
}

#[test]
fn protection_bundle_resolves_at_its_pinned_release_without_inventing_spice_data() {
    let mut catalog = Catalog::default();
    for version in ["p1", "p2"] {
        catalog
            .register(
                Scope::Global,
                "fixture",
                version,
                [
                    NamedAsset {
                        name: "TVS".into(),
                        asset: Asset::KicadSymbol(format!("(symbol TVS {version})")),
                    },
                    NamedAsset {
                        name: "SMB".into(),
                        asset: Asset::KicadFootprint(format!("(footprint SMB {version})")),
                    },
                ],
            )
            .unwrap();
    }

    let mut bundle = Bundle::new("P_TVS", "TVS diode", Category::Protection, "p1")
        .with_symbol(SymbolRef::new("TVS").with_library("fixture"))
        .with_footprint(FootprintRef::new("SMB").with_library("fixture"))
        .with_device(DeviceDescriptor::tvs(Directionality::Bidirectional));
    let resolved = catalog.resolve_bundle(&bundle).unwrap();
    let symbol = resolved.symbol.unwrap();
    assert_eq!(symbol.version, "p1");
    assert!(matches!(
        symbol.asset,
        Asset::KicadSymbol(text) if text.contains("p1") && !text.contains("p2")
    ));
    assert_eq!(resolved.footprint.unwrap().version, "p1");
    assert!(resolved.spice.is_empty());

    // A structurally inconsistent descriptor is rejected before any lookup.
    bundle.device.as_mut().unwrap().directionality = Directionality::NotApplicable;
    assert!(matches!(
        catalog.resolve_bundle(&bundle),
        Err(Error::InvalidBundle(_))
    ));
}

#[test]
fn categorized_bundles_are_searchable_from_the_persistence_crate() {
    let mut library = ComponentLibrary::new();
    library.insert(fixture_bundle()).unwrap();
    let found = library.search(&SearchQuery::new("BOARD smd").with_category(Category::Passive));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "R_0603");
    assert!(library
        .search(&SearchQuery::new("board").with_category(Category::Connector))
        .is_empty());
}
