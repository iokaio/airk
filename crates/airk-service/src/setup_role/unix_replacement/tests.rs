// SPDX-License-Identifier: Apache-2.0
use super::*;

#[test]
fn unix_stage_proof_keeps_the_complete_candidate_separate_from_the_swap() -> Result<()> {
    use transaction::tests::{fixture, write};
    let mut fixture = fixture(false)?;
    let signing = Signing::Macos {
        team_id: "ABCDE12345".into(),
    };
    fixture.original.record.signing = signing.clone();
    let stage = fixture.pointer.with_file_name("private-stage");
    let payload = stage.join(PAYLOAD);
    let placement = stage.join(PLACEMENT);
    let service = "AIRK.app/Contents/MacOS/airksvc";
    let client = "AIRK.app/Contents/MacOS/airk";
    let notice = "notices/about.txt";
    let current_service = payload.join(service);
    let _scope = in_place_journey::scoped_platform(&fixture, current_service.clone());

    for (path, bytes) in [
        (current_service.clone(), b"current service".as_slice()),
        (payload.join(client), b"current client"),
        (placement.join(service), b"previous service"),
        (placement.join(client), b"previous client"),
        (
            placement.join("AIRK.app/Contents/Resources/old.txt"),
            b"old signed resource",
        ),
        (payload.join(notice), b"current notice"),
    ] {
        airk_ipc::endpoint::prepare_root(path.parent().context("fixture parent missing")?)?;
        write(&path, bytes)?;
    }
    let entry = |bytes: &[u8]| json!({"sha256": files::digest_bytes(bytes), "bytes": bytes.len()});
    let inventory: PayloadInventory = serde_json::from_value(json!({
        "schema": "airk-service-payload/1",
        "version": "1.9.1",
        "channel": "stable",
        "target": "aarch64-apple-darwin",
        "executables": {"airk": service, "airkctl": client},
        "admin_assets": fixture.original.record.admin_assets,
        "signing": signing,
        "files": {
            (service): entry(b"current service"),
            (client): entry(b"current client"),
            (notice): entry(b"current notice"),
        }
    }))?;

    assert_eq!(
        verify_stage(plan::Host::Macos, &payload, &inventory)?,
        current_service
    );
    assert_eq!(std::fs::read(placement.join(service))?, b"previous service");
    let foreign = payload.join("notices/extra.txt");
    write(&foreign, b"foreign")?;
    let failure = verify_stage(plan::Host::Macos, &payload, &inventory)
        .expect_err("the candidate stage must contain only the verified package");
    assert!(failure.to_string().contains("notices/extra.txt"));
    assert_eq!(std::fs::read(foreign)?, b"foreign");
    Ok(())
}
