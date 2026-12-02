// SPDX-License-Identifier: Apache-2.0
use super::*;

#[test]
fn browser_confirmation_can_only_address_the_click() {
    let id = "01010101010101010101010101010101";
    let mut good = serde_json::json!({"conversation_id":id,"click_id":id});
    assert!(matches!(
        decode("workbench.admission.claim", good.to_string().as_bytes()),
        Ok(BrowserWorkbenchCall::Confirm(_))
    ));
    for key in [
        "packet",
        "claim",
        "captured_scope",
        "current_scope",
        "owner_generation",
        "window_lease",
    ] {
        good[key] = serde_json::Value::Null;
        assert!(matches!(
            decode("workbench.admission.claim", good.to_string().as_bytes()),
            Err(AdminCode::AdminMalformedRequest)
        ));
        good.as_object_mut().unwrap().remove(key);
    }
    let array = serde_json::json!([id, id]);
    assert!(matches!(
        decode("workbench.admission.claim", array.to_string().as_bytes()),
        Err(AdminCode::AdminMalformedRequest)
    ));
}
