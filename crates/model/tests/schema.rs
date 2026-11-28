//! Round-trip (serde) and validation tests for the T-110 component schema.

use neocicu_model::{
    Component, ComponentId, ComponentKind, FootprintRef, Model, ModelKind, ModelRef, Parameter,
    ParameterValue, Pin, PinId, PinKind, Resource3DRef, SymbolRef, Unit, ValidationError,
    COMPONENT_SCHEMA_VERSION,
};

fn rich_component() -> Component {
    Component::new("R1", ComponentKind::Resistor, "1k")
        .with_id(ComponentId::new("uuid-r1"))
        .with_name("Precision pull-up")
        .with_pin(
            Pin::new("1", PinKind::Passive)
                .with_number("1")
                .with_name("A"),
        )
        .with_pin(
            Pin::new("2", PinKind::Passive)
                .with_number("2")
                .with_name("B"),
        )
        .with_parameter(Parameter::quantity("resistance", 1000.0, Unit::Ohm))
        .with_parameter(Parameter::new(
            "tolerance",
            ParameterValue::Number(1.0),
            Unit::Percent,
        ))
        .with_parameter(Parameter::number("n", 4.0))
        .with_parameter(Parameter::new(
            "count",
            ParameterValue::Integer(2),
            Unit::Dimensionless,
        ))
        .with_parameter(Parameter::new(
            "ideal",
            ParameterValue::Boolean(true),
            Unit::Dimensionless,
        ))
        .with_parameter(Parameter::new(
            "model_lib",
            ParameterValue::Text("my-lib".to_string()),
            Unit::Dimensionless,
        ))
        .with_parameter(Parameter::new(
            "spin",
            ParameterValue::Number(1.5),
            Unit::Custom("furlong".to_string()),
        ))
        .with_model(ModelRef::spice("R").with_library("standard"))
        .with_model(ModelRef::new("R_ideal", ModelKind::Spice))
        .with_symbol(SymbolRef::new("R_US").with_library("Device"))
        .with_footprint(FootprintRef::new("R_0603").with_library("Resistor_SMD"))
        .with_resource_3d(
            Resource3DRef::new("R_0603.wrl")
                .with_format("wrl")
                .with_library("3d"),
        )
        .with_resource_3d(Resource3DRef::new("R_0603.step").with_format("step"))
}

// ---------- round-trip ----------

#[test]
fn component_full_round_trip_json() {
    let c = rich_component();
    let json = serde_json::to_string(&c).expect("serialize");
    let back: Component = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(c, back);
    // stable re-serialization
    let json2 = serde_json::to_string(&back).expect("re-serialize");
    assert_eq!(json, json2);
}

#[test]
fn component_pretty_round_trip_json() {
    let c = rich_component();
    let json = serde_json::to_string_pretty(&c).unwrap();
    let back: Component = serde_json::from_str(&json).unwrap();
    assert_eq!(c, back);
}

#[test]
fn minimal_scaffold_json_round_trip() {
    // A scaffold-era component has only reference/kind/value.
    let json = r#"{"reference":"R1","kind":"resistor","value":"1k"}"#;
    let c: Component = serde_json::from_str(json).unwrap();
    assert_eq!(c.reference, "R1");
    assert_eq!(c.kind, ComponentKind::Resistor);
    assert_eq!(c.value, "1k");
    assert_eq!(c.schema_version, COMPONENT_SCHEMA_VERSION);
    assert_eq!(c.id, ComponentId::new(""));
    assert!(c.pins.is_empty());
    assert!(c.parameters.is_empty());
    assert!(c.models.is_empty());
    assert!(c.symbol.is_none());
    assert!(c.footprint.is_none());
    assert!(c.resources_3d.is_empty());
    // serde default kind / value when absent
    let c2: Component = serde_json::from_str(r#"{"reference":"X1"}"#).unwrap();
    assert_eq!(c2.kind, ComponentKind::Other);
    assert_eq!(c2.value, "");
    // re-serialize -> re-read is stable
    let out = serde_json::to_string(&c).unwrap();
    let back: Component = serde_json::from_str(&out).unwrap();
    assert_eq!(back, c);
}

#[test]
fn unknown_json_fields_are_ignored() {
    let json = r#"{
        "reference":"R1","kind":"resistor","value":"1k",
        "future_field": {"anything": 1},
        "schema_version": 1,
        "pins": [], "parameters": [], "models": [], "resources_3d": [],
        "some_future_thing": "hello"
    }"#;
    let c: Component = serde_json::from_str(json).unwrap();
    assert_eq!(c.reference, "R1");
}

#[test]
fn component_kind_serde_stable_names_and_fallback() {
    let cases = [
        (ComponentKind::Resistor, "resistor"),
        (ComponentKind::Capacitor, "capacitor"),
        (ComponentKind::Inductor, "inductor"),
        (ComponentKind::VoltageSource, "voltage_source"),
        (ComponentKind::CurrentSource, "current_source"),
        (ComponentKind::Diode, "diode"),
        (ComponentKind::BjtNpn, "bjt_npn"),
        (ComponentKind::BjtPnp, "bjt_pnp"),
        (ComponentKind::MosfetN, "mosfet_n"),
        (ComponentKind::MosfetP, "mosfet_p"),
        (ComponentKind::OpAmp, "op_amp"),
        (ComponentKind::Microcontroller, "microcontroller"),
        (ComponentKind::LogicGate, "logic_gate"),
        (ComponentKind::Connector, "connector"),
        (ComponentKind::Other, "other"),
    ];
    for (kind, name) in cases {
        let json = serde_json::to_string(&kind).unwrap();
        assert_eq!(json, format!("\"{name}\""), "serialize {kind:?}");
        assert_eq!(kind.serde_name(), name);
        let back: ComponentKind = serde_json::from_str(&json).unwrap();
        assert_eq!(back, kind);
    }
    // unknown variant name -> Other (extensible)
    let back: ComponentKind = serde_json::from_str("\"memristor\"").unwrap();
    assert_eq!(back, ComponentKind::Other);
    // round trip inside a component
    let c = Component::new("X1", ComponentKind::Other, "");
    let json = serde_json::to_string(&c).unwrap();
    let back: Component = serde_json::from_str(&json).unwrap();
    assert_eq!(back.kind, ComponentKind::Other);
}

#[test]
fn pin_round_trip_and_stable_identity() {
    let p = Pin::new("VCC", PinKind::PowerIn)
        .with_name("VCC")
        .with_number("14")
        .with_description("supply");
    let json = serde_json::to_string(&p).unwrap();
    let back: Pin = serde_json::from_str(&json).unwrap();
    assert_eq!(p, back);
    // pin id newtype is serde-transparent
    let id_json = serde_json::to_string(&p.id).unwrap();
    assert_eq!(id_json, "\"VCC\"");
    let id: PinId = serde_json::from_str("\"VCC\"").unwrap();
    assert_eq!(id, PinId::new("VCC"));
    assert_eq!(id.as_str(), "VCC");
    // number omitted when none; kind stable
    let p2 = Pin::new("1", PinKind::Passive);
    let j = serde_json::to_string(&p2).unwrap();
    assert!(!j.contains("number"), "number should be skipped: {j}");
    assert!(j.contains("\"kind\":\"passive\""));
    assert_eq!(serde_json::from_str::<Pin>(&j).unwrap(), p2);
}

#[test]
fn pin_kind_serde_stable_names_and_fallback() {
    let cases = [
        (PinKind::Passive, "passive"),
        (PinKind::Input, "input"),
        (PinKind::Output, "output"),
        (PinKind::Bidirectional, "bidirectional"),
        (PinKind::PowerIn, "power_in"),
        (PinKind::PowerOut, "power_out"),
        (PinKind::OpenDrain, "open_drain"),
        (PinKind::Tristate, "tristate"),
        (PinKind::NoConnect, "no_connect"),
        (PinKind::Unspecified, "unspecified"),
    ];
    for (kind, name) in cases {
        let json = serde_json::to_string(&kind).unwrap();
        assert_eq!(json, format!("\"{name}\""));
        assert_eq!(kind.serde_name(), name);
        assert_eq!(serde_json::from_str::<PinKind>(&json).unwrap(), kind);
    }
    assert_eq!(
        serde_json::from_str::<PinKind>("\"high_impedance\"").unwrap(),
        PinKind::Unspecified
    );
}

#[test]
fn parameter_value_round_trip() {
    let values = [
        ParameterValue::Number(1.5e-6),
        ParameterValue::Number(-0.0),
        ParameterValue::Integer(i64::MAX),
        ParameterValue::Integer(-3),
        ParameterValue::Boolean(true),
        ParameterValue::Text("hello".to_string()),
    ];
    for v in values {
        let json = serde_json::to_string(&v).unwrap();
        let back: ParameterValue = serde_json::from_str(&json).unwrap();
        assert_eq!(v, back, "json={json}");
    }
    // typed tag names
    assert_eq!(ParameterValue::Number(1.0).kind_name(), "number");
    assert_eq!(ParameterValue::Integer(1).kind_name(), "integer");
    assert_eq!(ParameterValue::Boolean(true).kind_name(), "boolean");
    assert_eq!(ParameterValue::Text("x".into()).kind_name(), "text");
    // numeric helpers
    assert!(ParameterValue::Number(1.0).is_numeric());
    assert!(ParameterValue::Integer(1).is_numeric());
    assert!(!ParameterValue::Boolean(true).is_numeric());
    assert!(!ParameterValue::Text("x".into()).is_numeric());
    assert_eq!(ParameterValue::Integer(3).as_f64(), Some(3.0));
    assert_eq!(ParameterValue::Number(2.5).as_f64(), Some(2.5));
    assert_eq!(ParameterValue::Boolean(true).as_f64(), None);
}

#[test]
fn unit_serde_stable_names_round_trip() {
    let cases = [
        (Unit::Dimensionless, "dimensionless"),
        (Unit::Percent, "percent"),
        (Unit::Ohm, "ohm"),
        (Unit::Siemens, "siemens"),
        (Unit::Farad, "farad"),
        (Unit::Henry, "henry"),
        (Unit::Volt, "volt"),
        (Unit::Ampere, "ampere"),
        (Unit::Coulomb, "coulomb"),
        (Unit::Watt, "watt"),
        (Unit::Joule, "joule"),
        (Unit::Second, "second"),
        (Unit::Hertz, "hertz"),
        (Unit::Kelvin, "kelvin"),
        (Unit::Celsius, "celsius"),
        (Unit::Meter, "meter"),
        (Unit::Kilogram, "kilogram"),
        (Unit::Radian, "radian"),
        (Unit::Degree, "degree"),
    ];
    for (unit, name) in cases {
        let json = serde_json::to_string(&unit).unwrap();
        assert_eq!(json, format!("\"{name}\""), "{unit:?}");
        assert_eq!(unit.name(), name);
        assert_eq!(serde_json::from_str::<Unit>(&json).unwrap(), unit);
    }
    let custom = Unit::Custom("furlong".to_string());
    let json = serde_json::to_string(&custom).unwrap();
    assert_eq!(json, r#"{"custom":"furlong"}"#);
    assert_eq!(serde_json::from_str::<Unit>(&json).unwrap(), custom);
    assert_eq!(custom.name(), "furlong");
    assert!(Unit::Dimensionless.is_dimensionless());
    assert!(!Unit::Ohm.is_dimensionless());
    // symbols
    assert_eq!(Unit::Ohm.symbol(), "Ω");
    assert_eq!(Unit::Dimensionless.symbol(), "");
}

#[test]
fn parameter_round_trip() {
    let p = Parameter::quantity("resistance", 4.7, Unit::Ohm).with_description("nominal");
    let json = serde_json::to_string(&p).unwrap();
    let back: Parameter = serde_json::from_str(&json).unwrap();
    assert_eq!(p, back);
    // unit defaults to dimensionless when absent
    let p2: Parameter = serde_json::from_str(r#"{"name":"x","value":{"number":1.0}}"#).unwrap();
    assert_eq!(p2.unit, Unit::Dimensionless);
}

#[test]
fn model_ref_symbol_footprint_3d_round_trip() {
    let m = ModelRef::spice("D").with_library("diodes");
    let mj = serde_json::to_string(&m).unwrap();
    assert_eq!(serde_json::from_str::<ModelRef>(&mj).unwrap(), m);
    assert!(mj.contains("\"kind\":\"spice\""));

    let mk = ModelKind::Custom("my-model".to_string());
    let mkj = serde_json::to_string(&mk).unwrap();
    assert_eq!(mkj, r#"{"custom":"my-model"}"#);
    assert_eq!(serde_json::from_str::<ModelKind>(&mkj).unwrap(), mk);
    assert_eq!(
        serde_json::to_string(&ModelKind::Other).unwrap(),
        "\"other\""
    );
    assert_eq!(ModelKind::Spice.name(), "spice");

    let s = SymbolRef::new("R_US").with_library("Device");
    assert_eq!(
        serde_json::from_str::<SymbolRef>(&serde_json::to_string(&s).unwrap()).unwrap(),
        s
    );

    let f = FootprintRef::new("R_0603").with_library("Resistor_SMD");
    assert_eq!(
        serde_json::from_str::<FootprintRef>(&serde_json::to_string(&f).unwrap()).unwrap(),
        f
    );

    let r = Resource3DRef::new("m.wrl")
        .with_format("wrl")
        .with_library("3d");
    assert_eq!(
        serde_json::from_str::<Resource3DRef>(&serde_json::to_string(&r).unwrap()).unwrap(),
        r
    );
}

#[test]
fn model_round_trip_json() {
    let mut m = Model::new("demo");
    m.add_component("R1", ComponentKind::Resistor, "1k");
    m.add_component("U1", ComponentKind::Microcontroller, "STM32F103");
    m.add(rich_component());
    let json = serde_json::to_string(&m).unwrap();
    let back: Model = serde_json::from_str(&json).unwrap();
    assert_eq!(m, back);
    assert_eq!(back.component_count(), 3);
    // scaffold still works on a deserialized model
    let mut back = back;
    back.add_component("C1", ComponentKind::Capacitor, "100n");
    assert_eq!(back.component_count(), 4);
}

// ---------- scaffold compatibility ----------

#[test]
fn scaffold_api_preserved() {
    let mut m = Model::new("t");
    m.add_component("R1", ComponentKind::Resistor, "1k");
    m.add_component("C1", ComponentKind::Capacitor, "100n");
    assert_eq!(m.component_count(), 2);
    assert_eq!(m.components[0].reference, "R1");
    assert_eq!(m.components[0].kind, ComponentKind::Resistor);
    assert_eq!(m.components[0].value, "1k");
    // auto stable id seeded from reference
    assert_eq!(m.components[0].id.as_str(), "R1");
    assert_eq!(m.components[0].schema_version, COMPONENT_SCHEMA_VERSION);
    // Model: Clone + Default + Debug retained
    let _cloned = m.clone();
    let _default = Model::default();
    assert!(format!("{m:?}").contains("R1"));
    // ComponentKind: Copy + Clone + Eq retained
    let k = ComponentKind::Microcontroller;
    let k2 = k;
    assert_eq!(k, k2);
}

// ---------- validation ----------

#[test]
fn valid_rich_component_passes() {
    assert!(rich_component().validate().is_ok());
    let mut m = Model::new("ok");
    m.add(rich_component());
    assert!(m.validate().is_ok());
}

#[test]
fn rejects_empty_and_whitespace_reference() {
    let mut c = Component::new("R1", ComponentKind::Resistor, "1k");
    c.reference = String::new();
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));
    c.reference = "   ".to_string();
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));
    c.reference = "R 1".to_string();
    assert!(matches!(
        c.validate(),
        Err(ValidationError::WhitespaceInField { .. })
    ));
}

#[test]
fn rejects_empty_id() {
    let mut c = Component::new("R1", ComponentKind::Resistor, "1k");
    c.id = ComponentId::new("");
    assert!(
        matches!(c.validate(), Err(ValidationError::EmptyField { field, .. }) if field == "id")
    );
    c.id = ComponentId::new("  ");
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));
}

#[test]
fn rejects_unsupported_schema_version() {
    let mut c = Component::new("R1", ComponentKind::Resistor, "1k");
    c.schema_version = 0;
    assert!(matches!(
        c.validate(),
        Err(ValidationError::UnsupportedSchemaVersion { found: 0, .. })
    ));
    c.schema_version = COMPONENT_SCHEMA_VERSION + 1;
    assert!(matches!(
        c.validate(),
        Err(ValidationError::UnsupportedSchemaVersion { found, supported, .. })
            if found == COMPONENT_SCHEMA_VERSION + 1 && supported == COMPONENT_SCHEMA_VERSION
    ));
    c.schema_version = COMPONENT_SCHEMA_VERSION;
    assert!(c.validate().is_ok());
}

#[test]
fn rejects_bad_pins() {
    let base = Component::new("R1", ComponentKind::Resistor, "1k");

    // empty pin id
    let mut c = base.clone();
    c.pins.push(Pin::new("", PinKind::Passive));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));

    // whitespace pin id
    let mut c = base.clone();
    c.pins.push(Pin::new("a b", PinKind::Passive));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::WhitespaceInField { .. })
    ));

    // empty pin number
    let mut c = base.clone();
    c.pins
        .push(Pin::new("1", PinKind::Passive).with_number("  "));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));

    // duplicate pin id (stable identity must be unique)
    let mut c = base.clone();
    c.pins
        .push(Pin::new("1", PinKind::Passive).with_number("1"));
    c.pins
        .push(Pin::new("1", PinKind::Passive).with_number("2"));
    assert!(
        matches!(c.validate(), Err(ValidationError::DuplicatePinId { pin_id, .. }) if pin_id == "1")
    );

    // duplicate physical pin number
    let mut c = base.clone();
    c.pins
        .push(Pin::new("a", PinKind::Passive).with_number("1"));
    c.pins
        .push(Pin::new("b", PinKind::Passive).with_number("1"));
    assert!(
        matches!(c.validate(), Err(ValidationError::DuplicatePinNumber { number, .. }) if number == "1")
    );

    // same id across DIFFERENT components is fine (identity is (component, pin))
    let mut m = Model::new("m");
    let mut a = Component::new("A", ComponentKind::Resistor, "1k");
    a.pins.push(Pin::new("1", PinKind::Passive));
    let mut b = Component::new("B", ComponentKind::Resistor, "1k");
    b.pins.push(Pin::new("1", PinKind::Passive));
    m.add(a);
    m.add(b);
    assert!(m.validate().is_ok());
}

#[test]
fn rejects_bad_parameters() {
    let base = Component::new("R1", ComponentKind::Resistor, "1k");

    // empty name
    let mut c = base.clone();
    c.parameters.push(Parameter::number("", 1.0));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));

    // whitespace name
    let mut c = base.clone();
    c.parameters.push(Parameter::number("a b", 1.0));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::WhitespaceInField { .. })
    ));

    // duplicate name
    let mut c = base.clone();
    c.parameters.push(Parameter::number("x", 1.0));
    c.parameters.push(Parameter::number("x", 2.0));
    assert!(
        matches!(c.validate(), Err(ValidationError::DuplicateParameterName { name, .. }) if name == "x")
    );

    // NaN
    let mut c = base.clone();
    c.parameters.push(Parameter::number("x", f64::NAN));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::NonFiniteNumber { .. })
    ));

    // +inf
    let mut c = base.clone();
    c.parameters
        .push(Parameter::quantity("x", f64::INFINITY, Unit::Volt));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::NonFiniteNumber { .. })
    ));

    // -inf
    let mut c = base.clone();
    c.parameters.push(Parameter::number("x", f64::NEG_INFINITY));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::NonFiniteNumber { .. })
    ));

    // unit on a boolean
    let mut c = base.clone();
    c.parameters.push(Parameter::new(
        "flag",
        ParameterValue::Boolean(true),
        Unit::Ohm,
    ));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::UnitNotAllowed { .. })
    ));

    // unit on text
    let mut c = base.clone();
    c.parameters.push(Parameter::new(
        "label",
        ParameterValue::Text("x".into()),
        Unit::Volt,
    ));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::UnitNotAllowed { .. })
    ));

    // empty custom unit name on a number
    let mut c = base.clone();
    c.parameters.push(Parameter::new(
        "x",
        ParameterValue::Number(1.0),
        Unit::Custom(" ".into()),
    ));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));

    // integer with unit is fine; dimensionless everywhere is fine
    let mut c = base.clone();
    c.parameters
        .push(Parameter::new("n", ParameterValue::Integer(4), Unit::Hertz));
    c.parameters.push(Parameter::new(
        "t",
        ParameterValue::Text("x".into()),
        Unit::Dimensionless,
    ));
    assert!(c.validate().is_ok());
}

#[test]
fn rejects_bad_references() {
    let base = Component::new("R1", ComponentKind::Resistor, "1k");

    // model attach requires non-empty name
    let mut c = base.clone();
    c.models.push(ModelRef::spice(""));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));

    // model library non-empty when present
    let mut c = base.clone();
    c.models.push(ModelRef::spice("D").with_library(" "));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));

    // symbol
    let mut c = base.clone();
    c.symbol = Some(SymbolRef::new(""));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));

    // footprint
    let mut c = base.clone();
    c.footprint = Some(FootprintRef::new(""));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));

    // 3D resource
    let mut c = base.clone();
    c.resources_3d.push(Resource3DRef::new(""));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));

    // 3D format hint non-empty when present
    let mut c = base.clone();
    c.resources_3d
        .push(Resource3DRef::new("m.wrl").with_format(" "));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));

    // 3D library non-empty when present
    let mut c = base.clone();
    c.resources_3d
        .push(Resource3DRef::new("m.wrl").with_library(""));
    assert!(matches!(
        c.validate(),
        Err(ValidationError::EmptyField { .. })
    ));
}

#[test]
fn model_level_validation() {
    // duplicate component id
    let mut m = Model::new("m");
    m.add(Component::new("A", ComponentKind::Resistor, "1k").with_id(ComponentId::new("same")));
    m.add(Component::new("B", ComponentKind::Resistor, "1k").with_id(ComponentId::new("same")));
    assert!(
        matches!(m.validate(), Err(ValidationError::DuplicateComponentId { id, .. }) if id == "same")
    );

    // duplicate reference designator
    let mut m = Model::new("m");
    m.add(Component::new("A", ComponentKind::Resistor, "1k").with_id(ComponentId::new("a")));
    m.add(Component::new("A", ComponentKind::Resistor, "1k").with_id(ComponentId::new("b")));
    assert!(
        matches!(m.validate(), Err(ValidationError::DuplicateComponentReference { reference, .. }) if reference == "A")
    );

    // propagates component-level error
    let mut m = Model::new("m");
    let mut c = Component::new("A", ComponentKind::Resistor, "1k");
    c.schema_version = 999;
    m.add(c);
    assert!(matches!(
        m.validate(),
        Err(ValidationError::UnsupportedSchemaVersion { .. })
    ));

    // empty model is valid
    assert!(Model::new("empty").validate().is_ok());
}

#[test]
fn pin_and_parameter_lookups() {
    let c = Component::new("U1", ComponentKind::Microcontroller, "")
        .with_pin(Pin::new("VCC", PinKind::PowerIn).with_number("1"))
        .with_pin(Pin::new("GND", PinKind::PowerIn).with_number("2"))
        .with_parameter(Parameter::quantity("f_cpu", 72_000_000.0, Unit::Hertz));
    assert_eq!(c.pin("VCC").unwrap().kind, PinKind::PowerIn);
    assert_eq!(c.pin("VCC").unwrap().number.as_deref(), Some("1"));
    assert!(c.pin("nope").is_none());
    assert_eq!(c.parameter("f_cpu").unwrap().unit, Unit::Hertz);
    assert!(c.parameter("nope").is_none());
    // display name fallback
    let p = Pin::new("X", PinKind::Passive);
    let mut p = p;
    p.name = String::new();
    assert_eq!(p.display_name(), "X");
}

#[test]
fn id_newtypes() {
    let id = ComponentId::new("abc");
    assert_eq!(id.as_str(), "abc");
    assert_eq!(id.to_string(), "abc");
    assert_eq!(id.clone().into_inner(), "abc");
    let from_str: ComponentId = "x".into();
    let from_string: ComponentId = String::from("x").into();
    assert_eq!(from_str, from_string);
    assert_eq!(serde_json::to_string(&id).unwrap(), "\"abc\"");
    let back: ComponentId = serde_json::from_str("\"abc\"").unwrap();
    assert_eq!(back, id);

    let pid = PinId::new("1");
    assert_eq!(pid.as_str(), "1");
    assert_eq!(pid.to_string(), "1");
    assert_eq!(pid.clone().into_inner(), "1");
    let a: PinId = "1".into();
    let b: PinId = String::from("1").into();
    assert_eq!(a, b);
    assert_eq!(serde_json::to_string(&pid).unwrap(), "\"1\"");
}
