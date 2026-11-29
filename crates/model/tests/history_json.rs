//! Stable JSON contract for history commands, consumed by GUI and MCP callers.

use neocicu_model::history::{CoalesceKey, Command};
use neocicu_model::{Component, ComponentKind};

#[test]
fn command_json_round_trips_every_variant() {
    let commands = [
        Command::Add(Box::new(Component::new(
            "R1",
            ComponentKind::Resistor,
            "1k",
        ))),
        Command::Remove("R1".into()),
        Command::SetValue {
            id: "R1".into(),
            value: "2k".into(),
        },
        Command::SetReference {
            id: "R1".into(),
            reference: "R2".into(),
        },
        Command::SetName("board".into()),
    ];

    for command in commands {
        let json = serde_json::to_string(&command).unwrap();
        let decoded: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, command, "round-trip failed for {json}");
    }
}

#[test]
fn command_json_uses_stable_tags_and_rejects_unknown_fields() {
    let command = Command::SetValue {
        id: "R1".into(),
        value: "2k".into(),
    };
    assert_eq!(
        serde_json::to_value(&command).unwrap(),
        serde_json::json!({
            "type": "set_value",
            "args": { "id": "R1", "value": "2k" }
        })
    );
    assert!(serde_json::from_value::<Command>(serde_json::json!({
        "type": "set_value",
        "args": { "id": "R1", "value": "2k", "unexpected": true }
    }))
    .is_err());
    assert!(serde_json::from_value::<Command>(serde_json::json!({
        "type": "unknown_command",
        "args": null
    }))
    .is_err());
}

#[test]
fn coalesce_key_json_is_a_plain_string() {
    let key = CoalesceKey("drag-1".into());
    let json = serde_json::to_string(&key).unwrap();
    assert_eq!(json, "\"drag-1\"");
    assert_eq!(serde_json::from_str::<CoalesceKey>(&json).unwrap(), key);
}
