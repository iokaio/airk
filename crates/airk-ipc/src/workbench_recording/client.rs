// SPDX-License-Identifier: Apache-2.0
//! Installed peer verification for both native recording clients.
use super::{Authorization, Channel, ROLE, Reply, Request};
use crate::{
    endpoint::{self, NativePeer},
    install_reader::Verified,
};
use airk_core::{
    identity::Incarnation,
    service::{ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION},
};
use anyhow::{Result, ensure};
use std::{path::Path, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(2);

pub async fn connect_verified(installation: &Verified) -> Result<(Channel, Incarnation)> {
    tokio::time::timeout(TIMEOUT, async {
        let root = Path::new(&installation.record.locations.state);
        let mut health = endpoint::connect(&endpoint::endpoint(root, "control")?).await?;
        let health_peer = endpoint::server_peer(&health)?;
        ensure!(
            verified_image(&health_peer, installation),
            "recording service image differs"
        );
        endpoint::write_message_limited(
            &mut health,
            &ControlRequest {
                protocol: PROTOCOL_VERSION,
                expected_instance: None,
                method: ControlMethod::Health,
            },
            TIMEOUT,
            super::MAX_FRAME_BYTES,
        )
        .await?;
        let observation = match endpoint::read_message_limited::<_, ControlResponse>(
            &mut health,
            TIMEOUT,
            super::MAX_FRAME_BYTES,
        )
        .await?
        {
            Some(ControlResponse::Health { observation }) => observation,
            _ => anyhow::bail!("recording service health unavailable"),
        };
        ensure!(
            observation.protocol == PROTOCOL_VERSION
                && observation.version == installation.record.version
                && observation.process_id == health_peer.pid()
                && observation.executable_sha256
                    == installation.record.executables.airk.sha256.to_string(),
            "recording service identity differs"
        );
        let stream = endpoint::connect(&endpoint::endpoint(root, ROLE)?).await?;
        let peer = endpoint::server_peer(&stream)?;
        ensure!(
            matching_service_peer(&health_peer, &peer),
            "recording service peer differs"
        );
        Ok((Channel::new(stream), observation.instance))
    })
    .await?
}

fn matching_service_peer(health: &NativePeer, recording: &NativePeer) -> bool {
    endpoint::peer_image_is_current(health)
        && endpoint::peer_image_is_current(recording)
        && endpoint::same_live_peer(health, recording)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn pid_reuse_recording_client_requires_live_health_and_recording_witnesses() -> Result<()> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let health = NativePeer::from_child(&mut child)?;
    let recording = NativePeer::from_child(&mut child)?;
    assert!(matching_service_peer(&health, &recording));
    drop(child.stdin.take());
    assert!(child.wait()?.success());
    assert_eq!(health.pid(), recording.pid());
    assert!(!matching_service_peer(&health, &recording));
    Ok(())
}

fn verified_image(peer: &NativePeer, installation: &Verified) -> bool {
    endpoint::peer_image_is_current(peer)
        && peer
            .image_path()
            .canonicalize()
            .ok()
            .zip(installation.airk.canonicalize().ok())
            .is_some_and(|(actual, expected)| actual == expected)
}

/// Called by the native owner that holds the window lease after human confirmation.
/// The service independently verifies this process owns both the window and host.
pub async fn authorize(
    installation: &Verified,
    expected_instance: Incarnation,
    window_id: Incarnation,
    lease: airk_core::service::WindowLease,
    owner_generation: Incarnation,
    authorization: Authorization,
    request_id: Incarnation,
) -> Result<Reply> {
    let (mut channel, instance) = connect_verified(installation).await?;
    ensure!(instance == expected_instance, "recording service changed");
    channel
        .exchange(
            request_id,
            Request::WorkbenchRecordingAuthorize {
                expected_instance,
                window_id,
                lease,
                owner_generation,
                authorization,
            },
            TIMEOUT,
            |_| super::Code::RecordingPeerUnverified.into(),
        )
        .await
}
