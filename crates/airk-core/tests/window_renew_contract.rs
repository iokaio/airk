// SPDX-License-Identifier: Apache-2.0
//! Rust-emitted I1 renewal examples and closed diagnostic schema (decision 70).
use airk_core::{
    identity::Incarnation,
    service::{ControlMethod, WindowConnectionClass as Class, WindowLease},
};
use serde_json::{Value, json};

#[test]
fn window_renew_connection_contract() {
    let renew = |class| ControlMethod::WindowRenew {
        window_id: Incarnation::from_bytes([1; 16]),
        lease: WindowLease::from_bytes([2; 32]),
        connection_class: class,
    };
    let plain = serde_json::to_value(renew(None)).unwrap();
    assert!(plain["window_renew"].get("connection_class").is_none());
    let mut examples = vec![plain.clone()];
    for (class, name) in [
        (Class::OwnerReplyTimeout, "owner_reply_timeout"),
        (
            Class::OwnerChannelDisconnected,
            "owner_channel_disconnected",
        ),
        (
            Class::ServiceChannelDisconnected,
            "service_channel_disconnected",
        ),
    ] {
        let value = serde_json::to_value(renew(Some(class))).unwrap();
        assert_eq!(value["window_renew"]["connection_class"], name);
        assert_eq!(class.log_code(), name);
        assert!(
            matches!(serde_json::from_value::<ControlMethod>(value.clone()),
            Ok(ControlMethod::WindowRenew {connection_class:Some(found),..}) if found == class)
        );
        examples.push(value);
    }
    let mut invalid = plain;
    invalid["window_renew"]["connection_class"] = json!("arbitrary_text");
    assert!(serde_json::from_value::<ControlMethod>(invalid).is_err());
    let generated = json!({"connection_class":schemars::schema_for!(Class),"renewals":examples});
    if let Some(path) = std::env::var_os("AIRK_WINDOW_RENEW_VECTOR_OUTPUT") {
        std::fs::write(
            path,
            serde_json::to_string_pretty(&generated).unwrap() + "\n",
        )
        .unwrap();
    } else {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/split/i1/window_connection.json");
        assert_eq!(
            generated,
            serde_json::from_slice::<Value>(&std::fs::read(source).unwrap()).unwrap()
        );
    }
}
