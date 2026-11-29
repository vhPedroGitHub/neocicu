//! Structural tests for T-455 connector/switch/relay/protection descriptors.
//!
//! These tests exercise declared metadata only. They do not assert electrical
//! behavior, SPICE parameters, curves or simulation results.

use neocicu_model::error::ValidationError;
use neocicu_model::library::{
    Bundle, Category, ComponentLibrary, DeviceClass, DeviceDescriptor, Directionality,
    DocumentationRef, LibraryError, NormalState, ProtectionFunction, SearchQuery,
};
use neocicu_model::{FootprintRef, SymbolRef};

fn bundle_with_device(id: &str, category: Category, device: DeviceDescriptor) -> Bundle {
    Bundle::new(id, format!("Catalogue {id}"), category, "rev-a")
        .with_description("structural catalogue entry")
        .with_keyword("fixture")
        .with_symbol(SymbolRef::new(id).with_library("fixture"))
        .with_footprint(FootprintRef::new(id).with_library("fixture"))
        .with_documentation(DocumentationRef::new(format!("{id}.pdf")).with_library("fixture"))
        .with_device(device)
}

fn protection_library() -> ComponentLibrary {
    let mut library = ComponentLibrary::new();
    // Inserted deliberately out of id order.
    library
        .insert(bundle_with_device(
            "P_TVS",
            Category::Protection,
            DeviceDescriptor::tvs(Directionality::Unidirectional),
        ))
        .unwrap();
    library
        .insert(bundle_with_device(
            "P_FUSE",
            Category::Protection,
            DeviceDescriptor::fuse(),
        ))
        .unwrap();
    library
        .insert(bundle_with_device(
            "P_ESD",
            Category::Protection,
            DeviceDescriptor::esd(Directionality::Bidirectional),
        ))
        .unwrap();
    library
        .insert(bundle_with_device(
            "S_BUTTON",
            Category::Switch,
            DeviceDescriptor::button(NormalState::NormallyOpen),
        ))
        .unwrap();
    library
        .insert(bundle_with_device(
            "P_BREAKER",
            Category::Protection,
            DeviceDescriptor::breaker(NormalState::NormallyClosed),
        ))
        .unwrap();
    library
        .insert(bundle_with_device(
            "P_MOV",
            Category::Protection,
            DeviceDescriptor::mov(Directionality::Bidirectional),
        ))
        .unwrap();
    library
        .insert(bundle_with_device(
            "S_SWITCH",
            Category::Switch,
            DeviceDescriptor::switch(NormalState::NormallyClosed),
        ))
        .unwrap();
    library
        .insert(bundle_with_device(
            "K_RELAY",
            Category::Relay,
            DeviceDescriptor::relay(NormalState::NormallyOpen),
        ))
        .unwrap();
    library
        .insert(bundle_with_device(
            "J_CONN",
            Category::Connector,
            DeviceDescriptor::connector(),
        ))
        .unwrap();
    library
}

fn expect_invalid_field(device: &DeviceDescriptor, field: &str) {
    match device.validate().unwrap_err() {
        ValidationError::InvalidField { field: found, .. } => assert_eq!(found, field),
        other => panic!("expected InvalidField for {field}, got {other:?}"),
    }
}

#[test]
fn distinct_protection_descriptors_survive_json_round_trip() {
    let library = protection_library();
    let json = serde_json::to_string(&library).unwrap();
    let decoded: ComponentLibrary = serde_json::from_str(&json).unwrap();

    assert_eq!(decoded, library);
    decoded.validate().unwrap();

    let tvs = decoded.get("P_TVS").unwrap().device.as_ref().unwrap();
    let mov = decoded.get("P_MOV").unwrap().device.as_ref().unwrap();
    let esd = decoded.get("P_ESD").unwrap().device.as_ref().unwrap();
    let fuse = decoded.get("P_FUSE").unwrap().device.as_ref().unwrap();
    let breaker = decoded.get("P_BREAKER").unwrap().device.as_ref().unwrap();

    assert_ne!(tvs, mov);
    assert_eq!(tvs.class, DeviceClass::Tvs);
    assert_eq!(tvs.directionality, Directionality::Unidirectional);
    assert_eq!(mov.directionality, Directionality::Bidirectional);
    assert_eq!(esd.directionality, Directionality::Bidirectional);
    assert_eq!(
        tvs.protection,
        Some(ProtectionFunction::TransientSuppression)
    );
    assert_eq!(fuse.protection, Some(ProtectionFunction::Overcurrent));
    assert_eq!(fuse.normal_state, NormalState::NormallyClosed);
    assert_eq!(breaker.normal_state, NormalState::NormallyClosed);
    assert_eq!(decoded.get("P_TVS").unwrap().version, "rev-a");

    let value: serde_json::Value = serde_json::to_value(DeviceDescriptor::fuse()).unwrap();
    assert_eq!(value["class"], "fuse");
    assert_eq!(value["normal_state"], "normally_closed");
    assert_eq!(value["protection"], "overcurrent");
    assert_eq!(value["directionality"], "not_applicable");
}

#[test]
fn legacy_bundle_json_omits_device_and_source_and_deserializes_to_none() {
    let json = r#"{
        "bundles": {
            "legacy": {
                "id": "legacy",
                "name": "Legacy part",
                "category": "passive",
                "version": "rev-a"
            }
        }
    }"#;
    let library: ComponentLibrary = serde_json::from_str(json).unwrap();
    let legacy = library.get("legacy").unwrap();
    assert_eq!(legacy.device, None);
    assert_eq!(legacy.source, None);
    let serialized = serde_json::to_value(legacy).unwrap();
    assert!(serialized.get("device").is_none());
    assert!(serialized.get("source").is_none());
}

#[test]
fn source_and_device_descriptors_coexist_and_are_searchable() {
    let bundle = Bundle::new(
        "P_TVS",
        "TVS stimulus fixture",
        Category::Protection,
        "rev-a",
    )
    .with_source(neocicu_model::source::SourceSpec::new(
        neocicu_model::source::SourceQuantity::Voltage,
        neocicu_model::source::SourceRole::Independent,
        neocicu_model::source::Waveform::Dc(neocicu_model::source::DcWaveform { level: 0.0 }),
    ))
    .with_device(DeviceDescriptor::tvs(Directionality::Unidirectional));
    let mut library = ComponentLibrary::new();
    library.insert(bundle).unwrap();

    let decoded: ComponentLibrary =
        serde_json::from_str(&serde_json::to_string(&library).unwrap()).unwrap();
    let bundle = decoded.get("P_TVS").unwrap();
    assert!(bundle.source.is_some());
    assert_eq!(bundle.device.as_ref().unwrap().class, DeviceClass::Tvs);
    assert_eq!(decoded.sources().len(), 1);
    assert_eq!(decoded.in_class(DeviceClass::Tvs).len(), 1);
    assert_eq!(
        decoded.search(&SearchQuery::new("unidirectional"))[0].id,
        "P_TVS"
    );
}

#[test]
fn class_indexing_and_search_are_deterministic_across_categories() {
    let library = protection_library();

    assert_eq!(library.in_class(DeviceClass::Tvs)[0].id, "P_TVS");
    assert_eq!(library.in_class(DeviceClass::Relay)[0].id, "K_RELAY");
    assert_eq!(library.in_class(DeviceClass::Switch)[0].id, "S_SWITCH");
    assert_eq!(library.in_class(DeviceClass::Button)[0].id, "S_BUTTON");
    assert_eq!(library.in_class(DeviceClass::Breaker)[0].id, "P_BREAKER");

    let counts = library.categories();
    assert_eq!(counts[&Category::Protection], 5);
    assert_eq!(counts[&Category::Switch], 2);
    assert_eq!(counts[&Category::Relay], 1);
    assert_eq!(counts[&Category::Connector], 1);
    assert_eq!(counts.len(), Category::ALL.len());

    let query =
        SearchQuery::new("fixture transient_suppression").with_category(Category::Protection);
    let first: Vec<&str> = library
        .search(&query)
        .iter()
        .map(|bundle| bundle.id.as_str())
        .collect();
    assert_eq!(first, ["P_ESD", "P_MOV", "P_TVS"]);
    for _ in 0..3 {
        let again: Vec<&str> = library
            .search(&query)
            .iter()
            .map(|bundle| bundle.id.as_str())
            .collect();
        assert_eq!(again, first);
    }

    let bidirectional: Vec<&str> = library
        .search(&SearchQuery::new("bidirectional").with_category(Category::Protection))
        .iter()
        .map(|bundle| bundle.id.as_str())
        .collect();
    assert_eq!(bidirectional, ["P_ESD", "P_MOV"]);

    let normally_open: Vec<&str> = library
        .search(&SearchQuery::new("normally_open").with_category(Category::Switch))
        .iter()
        .map(|bundle| bundle.id.as_str())
        .collect();
    assert_eq!(normally_open, ["S_BUTTON"]);
}

#[test]
fn descriptors_reject_impossible_declared_semantics() {
    let valid = [
        DeviceDescriptor::connector(),
        DeviceDescriptor::switch(NormalState::NormallyOpen),
        DeviceDescriptor::button(NormalState::NormallyClosed),
        DeviceDescriptor::relay(NormalState::NormallyClosed),
        DeviceDescriptor::fuse(),
        DeviceDescriptor::tvs(Directionality::Unidirectional),
        DeviceDescriptor::mov(Directionality::Bidirectional),
        DeviceDescriptor::esd(Directionality::Bidirectional),
        DeviceDescriptor::breaker(NormalState::NormallyClosed),
    ];
    for descriptor in valid {
        descriptor.validate().unwrap();
    }

    let mut fuse_without_function = DeviceDescriptor::fuse();
    fuse_without_function.protection = None;
    expect_invalid_field(&fuse_without_function, "device.protection");
    expect_invalid_field(
        &DeviceDescriptor::tvs(Directionality::NotApplicable),
        "device.directionality",
    );
    expect_invalid_field(
        &DeviceDescriptor::switch(NormalState::NotApplicable),
        "device.normal_state",
    );
    expect_invalid_field(
        &DeviceDescriptor::connector().with_normal_state(NormalState::NormallyOpen),
        "device.normal_state",
    );
    expect_invalid_field(
        &DeviceDescriptor::connector().with_protection(ProtectionFunction::Overcurrent),
        "device.protection",
    );
    expect_invalid_field(
        &DeviceDescriptor::relay(NormalState::NormallyOpen)
            .with_directionality(Directionality::Bidirectional),
        "device.directionality",
    );
    expect_invalid_field(
        &DeviceDescriptor::fuse().with_protection(ProtectionFunction::TransientSuppression),
        "device.protection",
    );
}

#[test]
fn bundle_category_must_match_the_declared_device_class() {
    let mismatched = bundle_with_device("P_FUSE", Category::Connector, DeviceDescriptor::fuse());
    match mismatched.validate().unwrap_err() {
        ValidationError::InvalidField { field, .. } => assert_eq!(field, "category"),
        other => panic!("expected category mismatch, got {other:?}"),
    }

    let mut library = ComponentLibrary::new();
    assert!(matches!(
        library.insert(mismatched),
        Err(LibraryError::Invalid(_))
    ));
    assert!(library.is_empty());

    let corrected = bundle_with_device("P_FUSE", Category::Protection, DeviceDescriptor::fuse());
    corrected.validate().unwrap();
    library.insert(corrected).unwrap();
    assert_eq!(library.len(), 1);
    library.validate().unwrap();
}

#[test]
fn unknown_device_names_remain_readable_and_do_not_invent_semantics() {
    let json = r#"{
        "bundles": {
            "future": {
                "id": "future",
                "name": "Future protection part",
                "category": "other",
                "version": "rev-a",
                "device": {
                    "class": "future_class",
                    "directionality": "future_direction",
                    "normal_state": "future_state",
                    "protection": "future_function"
                }
            }
        }
    }"#;
    let library: ComponentLibrary = serde_json::from_str(json).unwrap();
    library.validate().unwrap();

    let device = library.get("future").unwrap().device.as_ref().unwrap();
    assert_eq!(device.class, DeviceClass::Other);
    assert_eq!(device.class.category(), Category::Other);
    assert_eq!(device.directionality, Directionality::Other);
    assert_eq!(device.normal_state, NormalState::Other);
    assert_eq!(device.protection, Some(ProtectionFunction::Other));
    assert_eq!(library.in_class(DeviceClass::Other)[0].id, "future");
}

#[test]
fn unknown_enum_values_on_known_classes_use_fallback_without_rejection() {
    let json = r#"{
        "class": "tvs",
        "directionality": "future_direction",
        "protection": "future_function"
    }"#;
    let descriptor: DeviceDescriptor = serde_json::from_str(json).unwrap();
    assert_eq!(descriptor.directionality, Directionality::Other);
    assert_eq!(descriptor.protection, Some(ProtectionFunction::Other));
    descriptor.validate().unwrap();
}
