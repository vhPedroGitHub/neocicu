use neocicu_model::library::{Bundle, Category, ComponentLibrary, LibraryError, SearchQuery};
use neocicu_model::source::{
    DcWaveform, FileDrivenWaveform, FileSourceRef, NoiseKind, NoiseWaveform, PwlPoint, PwlWaveform,
    SourcePolarity, SourceQuantity, SourceRole, SourceSpec, Waveform,
};
use neocicu_model::ValidationError;

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn source_library() -> ComponentLibrary {
    let mut library = ComponentLibrary::new();

    library
        .insert(
            Bundle::new("src_battery", "Battery rail", Category::Power, "v5").with_source(
                SourceSpec::new(
                    SourceQuantity::Voltage,
                    SourceRole::Battery,
                    Waveform::Dc(DcWaveform::new(3.0)),
                ),
            ),
        )
        .unwrap();

    library
        .insert(
            Bundle::new("src_solar", "Solar profile", Category::Power, "v5").with_source(
                SourceSpec::new(
                    SourceQuantity::Voltage,
                    SourceRole::Solar,
                    Waveform::Pwl(PwlWaveform::new(vec![
                        PwlPoint::new(0.0, 0.0),
                        PwlPoint::new(1.0, 4.0),
                        PwlPoint::new(2.0, 3.0),
                    ])),
                ),
            ),
        )
        .unwrap();

    library
        .insert(
            Bundle::new("src_file", "Recorded load", Category::Power, "v5").with_source(
                SourceSpec::new(
                    SourceQuantity::Current,
                    SourceRole::Independent,
                    Waveform::FileDriven(FileDrivenWaveform::new(
                        FileSourceRef::new("load.csv", "csv", "v5")
                            .with_library("stimuli")
                            .with_sha256(DIGEST),
                    )),
                ),
            ),
        )
        .unwrap();

    library
        .insert(
            Bundle::new("src_noise", "Noise stimulus", Category::Power, "v5").with_source(
                SourceSpec::new(
                    SourceQuantity::Voltage,
                    SourceRole::Independent,
                    Waveform::Noise(NoiseWaveform::new(NoiseKind::Gaussian, 0.01, 17)),
                ),
            ),
        )
        .unwrap();

    library
        .insert(Bundle::new("r_0603", "Resistor", Category::Passive, "v5"))
        .unwrap();

    library
}

#[test]
fn source_serde_round_trip_keeps_distinct_signals_and_file_provenance() {
    let library = source_library();
    let json = serde_json::to_string(&library).unwrap();
    let decoded: ComponentLibrary = serde_json::from_str(&json).unwrap();
    decoded.validate().unwrap();
    assert_eq!(decoded.len(), 5);

    let battery = decoded.get("src_battery").unwrap().source.as_ref().unwrap();
    assert_eq!(battery.quantity, SourceQuantity::Voltage);
    assert_eq!(battery.role, SourceRole::Battery);
    assert_eq!(battery.waveform.kind_name(), "dc");

    let solar = decoded.get("src_solar").unwrap().source.as_ref().unwrap();
    match &solar.waveform {
        Waveform::Pwl(points) => {
            assert_eq!(points.points.len(), 3);
            assert_eq!(points.points[1].time_s, 1.0);
            assert_eq!(points.points[2].value, 3.0);
        }
        other => panic!("expected PWL, got {}", other.kind_name()),
    }

    let file = decoded.get("src_file").unwrap().source.as_ref().unwrap();
    match &file.waveform {
        Waveform::FileDriven(recorded) => {
            assert_eq!(recorded.file.name, "load.csv");
            assert_eq!(recorded.file.library.as_deref(), Some("stimuli"));
            assert_eq!(recorded.file.format, "csv");
            assert_eq!(recorded.file.version, "v5");
            assert_eq!(recorded.file.sha256.as_deref(), Some(DIGEST));
        }
        other => panic!("expected file-driven, got {}", other.kind_name()),
    }

    let noise = decoded.get("src_noise").unwrap().source.as_ref().unwrap();
    match &noise.waveform {
        Waveform::Noise(noise) => {
            assert_eq!(noise.distribution, NoiseKind::Gaussian);
            assert_eq!(noise.seed, 17);
        }
        other => panic!("expected noise, got {}", other.kind_name()),
    }

    assert!(decoded.get("r_0603").unwrap().source.is_none());
}

#[test]
fn source_search_is_metadata_driven_and_id_ordered() {
    let library = source_library();

    assert_eq!(library.sources().len(), 4);
    assert_eq!(
        library
            .search_sources(&SearchQuery::new("solar pwl"))
            .iter()
            .map(|bundle| bundle.id.as_str())
            .collect::<Vec<_>>(),
        ["src_solar"]
    );
    assert_eq!(
        library
            .search_sources(&SearchQuery::new("csv stimuli"))
            .iter()
            .map(|bundle| bundle.id.as_str())
            .collect::<Vec<_>>(),
        ["src_file"]
    );
    assert_eq!(
        library
            .search_sources(&SearchQuery::new("gaussian noise").with_category(Category::Power))
            .iter()
            .map(|bundle| bundle.id.as_str())
            .collect::<Vec<_>>(),
        ["src_noise"]
    );
    assert_eq!(
        library
            .search_sources(&SearchQuery::new("v5"))
            .iter()
            .map(|bundle| bundle.id.as_str())
            .collect::<Vec<_>>(),
        ["src_battery", "src_file", "src_noise", "src_solar"]
    );
    assert!(library
        .search_sources(&SearchQuery::new("csv passive"))
        .is_empty());
}

#[test]
fn invalid_source_bundle_is_not_inserted_and_reports_the_bad_breakpoint() {
    let mut library = source_library();
    let invalid =
        Bundle::new("src_bad", "Bad", Category::Power, "v5").with_source(SourceSpec::new(
            SourceQuantity::Voltage,
            SourceRole::Rail,
            Waveform::Pwl(PwlWaveform::new(vec![
                PwlPoint::new(2.0, 0.0),
                PwlPoint::new(1.0, 1.0),
            ])),
        ));

    assert!(matches!(
        library.insert(invalid),
        Err(LibraryError::Invalid(ValidationError::InvalidField { field, .. }))
            if field == "source.waveform.pwl.points[1].time_s"
    ));
    assert_eq!(library.len(), 5);
    assert!(library.get("src_bad").is_none());
}

#[test]
fn unknown_waveform_from_a_newer_catalog_is_rejected_by_validation() {
    let json = r#"{
        "bundles": {
            "future": {
                "id": "future",
                "name": "Future source",
                "category": "power",
                "version": "v9",
                "source": {
                    "quantity": "voltage",
                    "role": "rail",
                    "waveform": { "kind": "future_wave" }
                }
            }
        }
    }"#;
    let library: ComponentLibrary = serde_json::from_str(json).unwrap();
    assert!(matches!(
        library.validate(),
        Err(ValidationError::InvalidField { field, .. }) if field == "source.waveform"
    ));
}

#[test]
fn literal_source_json_defaults_missing_polarity_to_pn() {
    let json = r#"{
        "bundles": {
            "voltage": {
                "id": "voltage",
                "name": "Voltage source",
                "category": "power",
                "version": "v1",
                "source": {
                    "quantity": "voltage",
                    "role": "independent",
                    "waveform": { "kind": "dc", "level": 5.0 }
                }
            }
        }
    }"#;

    let library: ComponentLibrary = serde_json::from_str(json).unwrap();
    let source = library.get("voltage").unwrap().source.as_ref().unwrap();
    assert_eq!(source.polarity, SourcePolarity::Pn);
}

#[test]
fn literal_source_json_preserves_explicit_np_polarity() {
    let json = r#"{
        "bundles": {
            "reversed": {
                "id": "reversed",
                "name": "Reversed source",
                "category": "power",
                "version": "v1",
                "source": {
                    "quantity": "current",
                    "role": "independent",
                    "polarity": "np",
                    "waveform": { "kind": "dc", "level": -2.0 }
                }
            }
        }
    }"#;

    let library: ComponentLibrary = serde_json::from_str(json).unwrap();
    let source = library.get("reversed").unwrap().source.as_ref().unwrap();
    assert_eq!(source.polarity, SourcePolarity::Np);
}

#[test]
fn old_bundle_json_without_source_remains_compatible_and_omits_source_on_write() {
    let json = r#"{
        "bundles": {
            "legacy": {
                "id": "legacy",
                "name": "Legacy bundle",
                "category": "passive",
                "version": "v1"
            }
        }
    }"#;

    let library: ComponentLibrary = serde_json::from_str(json).unwrap();
    assert!(library.get("legacy").unwrap().source.is_none());
    let encoded = serde_json::to_value(&library).unwrap();
    assert!(encoded["bundles"]["legacy"].get("source").is_none());
}
