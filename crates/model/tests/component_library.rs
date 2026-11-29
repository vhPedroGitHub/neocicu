use neocicu_model::library::{Bundle, Category, ComponentLibrary, DocumentationRef, SearchQuery};
use neocicu_model::{ComponentKind, FootprintRef, ModelRef, Resource3DRef, SymbolRef};

#[test]
fn component_library_serde_round_trip_preserves_bundle_references() {
    let bundle = Bundle::new("U1", "Controller", Category::Microcontroller, "rev-b")
        .with_description("Example MCU")
        .with_keyword("demo")
        .with_symbol(SymbolRef::new("MCU").with_library("Device"))
        .with_footprint(FootprintRef::new("QFP").with_library("Package"))
        .with_resource_3d(Resource3DRef::new("qfp.step").with_format("step"))
        .with_spice(ModelRef::spice("mcu").with_library("spice"))
        .with_documentation(DocumentationRef::new("manual.pdf"));
    let mut library = ComponentLibrary::new();
    library.insert(bundle).unwrap();

    let json = serde_json::to_string(&library).unwrap();
    let decoded: ComponentLibrary = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, library);
    decoded.validate().unwrap();

    let found = decoded.search(&SearchQuery::new("EXAMPLE qfp"));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].category, Category::Microcontroller);
}

#[test]
fn category_names_are_stable_and_unknown_names_fall_back() {
    assert_eq!(
        Category::IntegratedCircuit.serde_name(),
        "integrated_circuit"
    );
    assert_eq!(
        serde_json::to_string(&Category::Semiconductor).unwrap(),
        "\"semiconductor\""
    );
    let decoded: Category = serde_json::from_str("\"future_category\"").unwrap();
    assert_eq!(decoded, Category::Other);

    assert_eq!(Category::from(ComponentKind::Resistor), Category::Passive);
    assert_eq!(
        Category::from(ComponentKind::MosfetP),
        Category::Semiconductor
    );
    assert_eq!(
        Category::from(ComponentKind::OpAmp),
        Category::IntegratedCircuit
    );
    assert_eq!(
        Category::from(ComponentKind::Microcontroller),
        Category::Microcontroller
    );
    assert_eq!(
        Category::from(ComponentKind::Connector),
        Category::Connector
    );
}

#[test]
fn deserialized_library_still_rejects_structural_errors() {
    let json = r#"{
        "bundles": {
            "bad": {
                "id": "bad",
                "name": "Bad",
                "category": "passive",
                "version": "",
                "spice": [{ "name": "counter", "kind": "behavioral" }]
            }
        }
    }"#;
    let library: ComponentLibrary = serde_json::from_str(json).unwrap();
    assert!(library.validate().is_err());
}
