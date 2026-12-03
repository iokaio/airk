// SPDX-License-Identifier: Apache-2.0

use airk_core::{
    agent_assist::settings::{SettingsDocument, store},
    identity::Sha256Digest,
    service::ControlResponse,
    workbench_scoring::{
        Availability, Backend, CONTEXT_KEY, Request, RouteStatus, SEARCH_KEY, Status, Target,
        Vendor, backend,
    },
};

#[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
pub(super) mod acquisition;
pub(super) mod presentation;
mod probe;
#[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
pub(super) mod runtime;
#[cfg(test)]
#[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-smoke"))]
mod smoke;

#[derive(Clone, Copy)]
struct Route {
    vendor: Vendor,
    backend: Backend,
    availability: Availability,
    shared: bool,
    offer: Option<Sha256Digest>,
}

impl Route {
    fn pending(vendor: Vendor, backend: Backend, unverified: bool) -> Self {
        Self {
            vendor,
            backend,
            availability: if unverified {
                Availability::Unverified
            } else {
                Availability::Unavailable
            },
            offer: None,
            shared: false,
        }
    }
}

fn selected_offer(target: Target, detected: &[Vendor], routes: &[Route]) -> Option<Sha256Digest> {
    routes
        .iter()
        .filter(|row| {
            let selected_backend = if target == Target::WindowsX64 && row.shared {
                Backend::D3d12
            } else {
                backend(target, row.vendor)
            };
            detected.contains(&row.vendor) && row.backend == selected_backend
        })
        .filter_map(|row| {
            row.offer
                .map(|offer| (row.backend != Backend::Cuda, row.vendor, offer))
        })
        .min()
        .map(|(_, _, offer)| offer)
}

fn routes(target: Option<Target>, detected: &[Vendor]) -> Vec<Route> {
    let mut routes: Vec<Route> = Vec::new();
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    if let Ok(profiles) = crate::windows_scoring_candidate::available_profiles() {
        routes.extend(profiles.into_iter().filter_map(|(profile, availability)| {
            Some(Route {
                vendor: profile.fit.vendor,
                backend: profile.runtime.backend,
                availability,
                shared: profile.fit.unified,
                offer: Some(profile.digest().ok()?),
            })
        }));
    }
    if let Some(target) = target {
        for &vendor in detected {
            if routes.iter().any(|route| route.vendor == vendor) {
                continue;
            }
            routes.push(Route::pending(
                vendor,
                backend(target, vendor),
                vendor == Vendor::Radeon,
            ));
        }
    }
    routes
}

fn enabled(settings: &SettingsDocument, key: &str) -> bool {
    settings
        .entries
        .iter()
        .find(|entry| entry.key == key)
        .and_then(|entry| entry.value.as_bool())
        .unwrap_or(false)
}

/// Bind the ordinary Answer lane to the worker's existing scoped authority.
/// This is a fixed no-model application. The configuration revision stays
/// constant while no profile is admitted, even if a scoring intent changes.
pub(super) fn ordinary_application(
    state: &super::State,
    worker: airk_core::service::WorkerIdentity,
    authority: airk_core::service::ScopedReadRef,
    publication: airk_core::evidence::RevisionEnvelope,
) -> anyhow::Result<airk_core::arbiter::IndexApplication> {
    use airk_core::{
        arbiter::{Availability, IndexApplication, ScopeBinding},
        scoped_reads::ScopeReadRefused,
    };

    let gate = state.catalog_gate.as_ref().ok_or(ScopeReadRefused)?;
    let clock = gate.catalog_clock().ok_or(ScopeReadRefused)?;
    let ticket = gate
        .capture_current_issue(clock.namespace, clock.revision)
        .map_err(|_| ScopeReadRefused)?;
    let installation =
        airk_endpoint::http_endpoint::installation_binding(&state.control_root, clock.namespace)?;
    gate.with_scope_issue(ticket, worker, authority, || IndexApplication {
        scope: ScopeBinding {
            installation: installation.installation,
            catalog: clock.namespace,
            index_id: authority.index_id,
            authorization: authority.fingerprint,
            configuration_revision: 1,
            publication,
        },
        profile: None,
        availability: Availability::Disabled,
        reason: "Ordinary retrieval is available. No local scoring profile was applied.".into(),
    })
    .map_err(|_| ScopeReadRefused.into())
}

#[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
pub(super) fn gpu_allowed(state: &super::State) -> bool {
    matches!(state.supervisor.resource_status(),
        ControlResponse::Resources { observation, configuration_error: false, .. }
        if observation.configuration.allow_gpu)
}

fn owner_failure(request: &Request, owner_channel: bool) -> Option<&'static str> {
    (request.owner_binding().is_some() && !owner_channel).then_some("scoring_owner_required")
}

pub(super) fn busy(_state: &super::State) -> bool {
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    {
        _state.scoring_acquisition.busy() || _state.scoring_runtime.busy()
    }
    #[cfg(not(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows")))]
    false
}

pub(super) fn response(
    _state: &super::State,
    request: Request,
    owner_channel: bool,
) -> ControlResponse {
    let failure = |code: &str| ControlResponse::Failure { code: code.into() };
    let binding = request.owner_binding();
    if let Some(code) = owner_failure(&request, owner_channel) {
        return failure(code);
    }
    let Some(store) = store() else {
        return failure("agent_settings_unavailable");
    };
    let settings = store.document("");
    let target = Target::HOST;
    let detected = probe::vendors();
    let routes = routes(target, &detected);
    let offer = target.and_then(|target| selected_offer(target, &detected, &routes));
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    let profile = offer.and_then(|digest| {
        crate::windows_scoring_candidate::admitted_profile(digest)
            .ok()
            .flatten()
    });
    if let Some((revision, digest)) = binding {
        if revision != settings.revision {
            return failure("settings_revision_changed");
        }
        if matches!(request, Request::Provision { .. } | Request::Import { .. })
            && offer != Some(digest)
        {
            return failure("scoring_offer_unavailable");
        }
        #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
        {
            let Ok(Some(chosen)) = crate::windows_scoring_candidate::admitted_profile(digest)
            else {
                return failure("scoring_offer_unavailable");
            };
            let permit = if matches!(request, Request::Cancel { .. }) {
                None
            } else {
                match _state.scoring_runtime.exclusive_acquisition() {
                    Ok(permit) => Some(permit),
                    Err(code) => return failure(code),
                }
            };
            if let Err(code) = _state.scoring_acquisition.request(
                _state.control_root.clone(),
                chosen,
                request,
                permit,
            ) {
                return failure(code);
            }
        }
        #[cfg(not(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows")))]
        return failure(if offer == Some(digest) {
            "scoring_acquisition_unavailable"
        } else {
            "scoring_offer_unavailable"
        });
    }
    ControlResponse::WorkbenchScoring {
        scoring: Status {
            schema: "airk.workbench.scoring-status/1".into(),
            configuration_revision: settings.revision.clone(),
            search_enabled: enabled(&settings, SEARCH_KEY),
            screen_context_enabled: enabled(&settings, CONTEXT_KEY),
            target,
            routes: routes
                .into_iter()
                .map(|route| RouteStatus {
                    vendor: route.vendor,
                    backend: route.backend,
                    availability: route.availability,
                })
                .collect(),
            offer,
            ordinary_retrieval: true,
            #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
            acquisition: profile.as_ref().and_then(|profile| {
                _state
                    .scoring_acquisition
                    .observation(&_state.control_root, profile)
            }),
            #[cfg(not(all(
                windows,
                target_arch = "x86_64",
                feature = "workbench-scoring-windows"
            )))]
            acquisition: None,
        },
    }
}

#[cfg(test)]
fn force_profile(
    target: Target,
    detected: &[Vendor],
    routes: &[Route],
    vendor: Vendor,
    wanted_backend: Backend,
    wanted_profile: Sha256Digest,
) -> Option<Sha256Digest> {
    let webgpu = backend(target, Vendor::Other);
    (detected.contains(&vendor)
        && (wanted_backend == backend(target, vendor) || wanted_backend == webgpu)
        && routes.iter().any(|row| {
            row.vendor == vendor
                && row.backend == wanted_backend
                && row.offer == Some(wanted_profile)
        }))
    .then_some(wanted_profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_cuda_selection_has_no_production_webgpu_fallback() {
        let target = Target::WindowsX64;
        let detected = [Vendor::Nvidia];
        let cuda = Sha256Digest::from_bytes([1; 32]);
        let webgpu = Sha256Digest::from_bytes([2; 32]);
        let routes = [
            Route {
                offer: Some(webgpu),
                ..Route::pending(Vendor::Nvidia, Backend::D3d12, false)
            },
            Route {
                offer: Some(cuda),
                ..Route::pending(Vendor::Nvidia, Backend::Cuda, false)
            },
        ];
        assert_eq!(selected_offer(target, &detected, &routes), Some(cuda));
        assert_eq!(selected_offer(target, &detected, &routes[..1]), None);
        assert_eq!(
            force_profile(
                target,
                &detected,
                &routes,
                Vendor::Nvidia,
                Backend::D3d12,
                webgpu
            ),
            Some(webgpu)
        );
        assert_eq!(
            force_profile(
                target,
                &detected,
                &routes,
                Vendor::Nvidia,
                Backend::D3d12,
                cuda
            ),
            None
        );
        assert_eq!(
            Route::pending(Vendor::Radeon, Backend::D3d12, true).availability,
            Availability::Unverified
        );
    }

    #[test]
    fn windows_shared_gpu_accepts_a_webgpu_offer_without_changes_to_selection_policy() {
        let target = Target::WindowsX64;
        let digest = Sha256Digest::from_bytes([4; 32]);
        let offer = Route {
            vendor: Vendor::Nvidia,
            backend: Backend::D3d12,
            availability: Availability::Unverified,
            shared: true,
            offer: Some(digest),
        };
        for availability in [Availability::Unverified, Availability::Qualified] {
            assert_eq!(
                selected_offer(
                    target,
                    &[Vendor::Nvidia],
                    &[Route {
                        availability,
                        ..offer
                    }]
                ),
                Some(digest)
            );
        }
        assert_eq!(
            selected_offer(
                target,
                &[Vendor::Nvidia],
                &[Route {
                    shared: false,
                    ..offer
                }]
            ),
            None
        );
        assert_eq!(
            selected_offer(
                target,
                &[Vendor::Nvidia],
                &[Route {
                    offer: None,
                    ..offer
                }]
            ),
            None
        );
    }

    #[tokio::test]
    async fn web_dispatch_refuses_scoring_settings_before_owner_forwarding() -> anyhow::Result<()> {
        use airk_core::identity::Incarnation;
        use airk_core::service::ControlMethod;

        let request = serde_json::from_value(serde_json::json!({
            "expected_revision":"absent",
            "changes":[{"key": SEARCH_KEY, "value":true}]
        }))?;
        let web = super::super::admin_dispatch(
            std::path::PathBuf::new(),
            Incarnation::from_bytes([1; 16]),
        );
        assert!(matches!(
            web(ControlMethod::AgentSettingsApply { request }).await?,
            ControlResponse::Failure { code } if code == "owner_control_required"
        ));
        Ok(())
    }

    #[test]
    fn web_acquisition_is_refused_before_reading_settings() {
        let request = Request::Provision {
            expected_revision: "absent".into(),
            profile_sha256: Sha256Digest::from_bytes([1; 32]),
        };
        assert!(owner_failure(&request, false) == Some("scoring_owner_required"));
    }
}
