// SPDX-License-Identifier: Apache-2.0
//! Native service-lease adapter for the service's dedicated compute thread.
use anyhow::Result;
use std::sync::Arc;

/// One actual provider owner may drive separate bounded native lanes. The
/// provider's completion barrier must join every lane before releasing this
/// capability; thread count is not a second independently checkpointed owner.
#[cfg(feature = "local-inference")]
#[derive(Clone)]
pub struct NativeInferenceOwner {
    _lease: Arc<airk_store::service::ServiceLease>,
}
#[cfg(feature = "local-inference")]
impl NativeInferenceOwner {
    pub fn admit(ownership: Arc<airk_store::service::ServiceLease>) -> Result<Self> {
        ownership.admit_inference_owner()?;
        Ok(Self { _lease: ownership })
    }
    pub fn run<T>(&self, work: impl FnOnce() -> T) -> Result<T> {
        Ok(work())
    }
}

#[cfg(feature = "local-inference")]
pub fn run_service_inference<T>(
    ownership: Arc<airk_store::service::ServiceLease>,
    work: impl FnOnce() -> T,
) -> Result<T> {
    NativeInferenceOwner::admit(ownership)?.run(work)
}

#[cfg(not(feature = "local-inference"))]
pub fn run_service_inference<T>(
    _ownership: Arc<airk_store::service::ServiceLease>,
    _work: impl FnOnce() -> T,
) -> Result<T> {
    anyhow::bail!("native inference is not linked into this image")
}
