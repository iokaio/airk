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
    #[cfg(any(
        test,
        all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows")
    ))]
    fn from_profile(profile: airk_core::workbench_scoring::Profile) -> Option<Self> {
        Some(Self {
            vendor: profile.fit.vendor,
            backend: profile.runtime.backend,
            availability: Availability::Unverified,
            shared: profile.fit.unified,
            offer: Some(profile.digest().ok()?),
        })
    }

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

fn selected_offer(
    target: Target,
    detected: &[Vendor],
    routes: &[Route],
    use_gpu: bool,
) -> Option<Sha256Digest> {
    routes
        .iter()
        .filter(|row| {
            if row.backend == Backend::Cpu {
                return true;
            }
            if !use_gpu {
                return false;
            }
            let selected_backend = if target == Target::WindowsX64 && row.shared {
                Backend::D3d12
            } else {
                backend(target, row.vendor)
            };
            detected.contains(&row.vendor) && row.backend == selected_backend
        })
        .filter_map(|row| {
            row.offer.map(|offer| {
                (
                    row.backend == Backend::Cpu,
                    row.backend != Backend::Cuda,
                    row.vendor,
                    offer,
                )
            })
        })
        .min()
        .map(|(_, _, _, offer)| offer)
}

fn routes(target: Option<Target>, detected: &[Vendor]) -> Vec<Route> {
    let mut routes: Vec<Route> = Vec::new();
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    if let Ok(profiles) = crate::windows_scoring_candidate::available_profiles() {
        routes.extend(profiles.into_iter().filter_map(Route::from_profile));
    }
    if let Some(target) = target {
        for &vendor in detected {
            if routes
                .iter()
                .any(|route| route.vendor == vendor && route.backend != Backend::Cpu)
            {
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

pub(super) fn scoring_requested(settings: &SettingsDocument) -> bool {
    enabled(settings, SEARCH_KEY) || enabled(settings, CONTEXT_KEY)
}

#[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
pub(super) fn configured_gpu_allowed(state: &super::State) -> bool {
    matches!(state.supervisor.resource_status(),
        ControlResponse::Resources { observation, configuration_error: false, .. }
        if observation.configuration.allow_gpu)
}

#[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
pub(super) fn gpu_allowed(state: &super::State) -> bool {
    state.scoring_runtime.gpu_policy_permits() && configured_gpu_allowed(state)
}

#[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
fn published_parts(profile: &airk_core::workbench_scoring::Profile) -> bool {
    const PENDING: &str = "/resolve/0000000000000000000000000000000000000000/";
    profile
        .assets
        .iter()
        .flat_map(|asset| &asset.parts)
        .all(|part| !part.url.contains(PENDING))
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
    let binding = request
        .owner_binding()
        .map(|(revision, digest)| (revision.to_owned(), digest));
    if let Some(code) = owner_failure(&request, owner_channel) {
        return failure(code);
    }
    let Some(store) = store() else {
        return failure("agent_settings_unavailable");
    };
    let settings = store.document("");
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    let (mut request, mut settings) = (request, settings);
    let target = Target::HOST;
    let detected = probe::vendors();
    let routes = routes(target, &detected);
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    let use_gpu = gpu_allowed(_state);
    #[cfg(not(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows")))]
    let use_gpu = false;
    let offer = target.and_then(|target| selected_offer(target, &detected, &routes, use_gpu));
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
        if matches!(request, Request::Enable { .. } | Request::Provision { .. })
            && offer != Some(digest)
        {
            return failure("scoring_offer_unavailable");
        }
        if matches!(request, Request::Provision { .. }) && !scoring_requested(&settings) {
            return failure("scoring_download_confirmation_required");
        }
        #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
        {
            let Ok(Some(chosen)) = crate::windows_scoring_candidate::admitted_profile(digest)
            else {
                return failure("scoring_offer_unavailable");
            };
            let enabling = matches!(request, Request::Enable { .. });
            let ready =
                enabling && acquisition::ready_model_path(&_state.control_root, &chosen).is_ok();
            if matches!(request, Request::Enable { .. } | Request::Provision { .. })
                && !published_parts(&chosen)
                && !ready
            {
                return failure("scoring_asset_publication_pending");
            }
            let permit = if matches!(request, Request::Cancel { .. }) {
                None
            } else {
                match _state.scoring_runtime.exclusive_acquisition() {
                    Ok(permit) => Some(permit),
                    Err(code) => return failure(code),
                }
            };
            if let Request::Enable { purpose, .. } = &request {
                use airk_core::agent_assist::settings::{SettingChange, SettingsApply};
                let change = SettingsApply {
                    expected_revision: settings.revision.clone(),
                    section: String::new(),
                    changes: vec![SettingChange {
                        key: purpose.key().into(),
                        value: Some(serde_json::Value::Bool(true)),
                    }],
                    restore_all: false,
                    remove_section: false,
                };
                match _state.scoring_runtime.apply_settings(&change) {
                    ControlResponse::AgentSettings { document } => settings = document,
                    refused => return refused,
                }
                request = Request::Provision {
                    expected_revision: settings.revision.clone(),
                    profile_sha256: digest,
                };
            }
            if !ready
                && let Err(code) = _state.scoring_acquisition.request(
                    _state.control_root.clone(),
                    chosen,
                    request,
                    permit,
                )
            {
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
    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    let acquisition = profile.as_ref().and_then(|profile| {
        _state
            .scoring_acquisition
            .observation(&_state.control_root, profile)
    });
    #[cfg(not(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows")))]
    let acquisition: Option<airk_core::workbench_scoring::AcquisitionStatus> = None;
    let verified = acquisition.is_some_and(|status| {
        status.phase == airk_core::workbench_scoring::AcquisitionPhase::Ready
    });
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
                    availability: if verified && offer.is_some() && route.offer == offer {
                        Availability::Verified
                    } else {
                        route.availability
                    },
                })
                .collect(),
            offer,
            ordinary_retrieval: true,
            #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
            download: profile.as_ref().and_then(|profile| {
                if !published_parts(profile)
                    && acquisition::ready_model_path(&_state.control_root, profile).is_err()
                {
                    return None;
                }
                let bytes = profile
                    .assets
                    .iter()
                    .try_fold(0_u64, |total, item| total.checked_add(item.asset.bytes))?;
                Some(airk_core::workbench_scoring::DownloadOffer {
                    profile_id: profile.profile_id.clone(),
                    model: airk_core::workbench_scoring::MODEL_NAME.into(),
                    bytes,
                    adapter: if profile.runtime.backend == Backend::Cpu {
                        "CPU".into()
                    } else {
                        format!("{} ({})", profile.fit.class, profile.fit.device_id)
                    },
                    backend: profile.runtime.backend,
                })
            }),
            #[cfg(not(all(
                windows,
                target_arch = "x86_64",
                feature = "workbench-scoring-windows"
            )))]
            download: None,
            acquisition,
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
        assert_eq!(selected_offer(target, &detected, &routes, true), Some(cuda));
        assert_eq!(selected_offer(target, &detected, &routes[..1], true), None);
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
    fn supported_windows_scoring_offers_match_the_pinned_fixture() -> anyhow::Result<()> {
        use airk_core::workbench_scoring::{Catalog, FilePin};

        let bytes = include_bytes!(
            "../../../../../scripts/workbench-scoring/windows-manual-06b-catalog.json"
        );
        let catalog = Catalog::decode_pinned(
            bytes,
            &FilePin {
                bytes: 25_896,
                sha256: "49d48494a57851a866877439eb2af1f9ce473a2be3b68ad105d2f7e71245de49"
                    .parse()?,
            },
        )?;
        let routes: Vec<_> = catalog
            .profiles
            .into_iter()
            .filter_map(Route::from_profile)
            .collect();
        let cpu = "59dae8a1224945baf09ee4f9e3cd0235f92560d6a05a865b18a73b0650898354".parse()?;
        let cuda = "26c99fb50935629d0a882f37c78837707dbdc6a2b12fb43beefc0afa80180195".parse()?;
        for (vendor, backend, digest) in [
            (Vendor::Other, Backend::Cpu, cpu),
            (Vendor::Nvidia, Backend::Cuda, cuda),
        ] {
            assert!(routes.iter().any(|route| route.vendor == vendor
                && route.backend == backend
                && route.offer == Some(digest)));
        }
        let target = Target::WindowsX64;
        let nvidia = [Vendor::Nvidia];
        assert_eq!(selected_offer(target, &nvidia, &routes, false), Some(cpu));
        assert_eq!(selected_offer(target, &nvidia, &routes, true), Some(cuda));
        assert_eq!(selected_offer(target, &[], &routes, true), Some(cpu));
        Ok(())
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
        for availability in [Availability::Unverified, Availability::Verified] {
            assert_eq!(
                selected_offer(
                    target,
                    &[Vendor::Nvidia],
                    &[Route {
                        availability,
                        ..offer
                    }],
                    true,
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
                }],
                true,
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
                }],
                true,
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
