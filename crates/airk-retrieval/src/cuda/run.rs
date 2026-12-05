// SPDX-License-Identifier: Apache-2.0
//! Actual transfer buffers survive native run errors until observed GPU settlement.
use super::*;
use ort::{
    session::{
        Session,
        run_options::{HasSelectedOutputs, OutputSelector, RunOptions},
    },
    value::{DynValue, Tensor},
};
use std::{
    cell::{Cell, RefCell},
    mem::ManuallyDrop,
};
struct Transfers {
    inputs: ManuallyDrop<Vec<(&'static str, DynValue)>>,
    options: ManuallyDrop<RunOptions<HasSelectedOutputs>>,
    claim: RefCell<Option<DeviceReservation>>,
    device: Arc<CudaDevice>,
    settled: Cell<bool>,
}
impl Transfers {
    fn finish(&self) -> Result<()> {
        let Some(claim) = self.claim.borrow_mut().take() else {
            ensure!(
                self.settled.get(),
                "GPU transfer settlement remains unknown"
            );
            return Ok(());
        };
        let result = claim.settle();
        self.settled.set(!self.device.poisoned());
        result
    }
}
impl Drop for Transfers {
    fn drop(&mut self) {
        let _ = self.finish();
        if self.settled.get() {
            // SAFETY: inputs and host preallocated output are released only
            // after the exact native context has really synchronized.
            unsafe {
                ManuallyDrop::drop(&mut self.inputs);
                ManuallyDrop::drop(&mut self.options);
            }
        } else {
            std::mem::forget(self.device.clone());
        }
    }
}
impl CudaDevice {
    pub(crate) fn configure_minilm_cuda(
        &self,
        builder: ort::session::builder::SessionBuilder,
        canonical_asset: &[u8],
        graph: &[u8],
        arena_limit: usize,
        deadline: Instant,
    ) -> Result<ort::session::builder::SessionBuilder> {
        crate::native_inference::require_service_compute()?;
        in_time(deadline)?;
        let external_name = "minilm-fp16.bin";
        let files = std::collections::BTreeMap::from([(
            external_name.to_owned(),
            canonical_asset.len().try_into()?,
        )]);
        let external = super::external_data::validate(graph, &files)?;
        ensure!(
            external.len() == 1 && external.contains(external_name),
            "MiniLM CUDA graph has an unexpected external weight reference"
        );
        let provider = ort::execution_providers::CUDAExecutionProvider::default()
            .with_device_id(self.ordinal())
            .with_tf32(false)
            .with_cuda_graph(false)
            .with_memory_limit(arena_limit);
        Ok(builder
            .with_execution_providers([provider.build().error_on_failure()])
            .map_err(run_failure)?
            .with_external_initializer_file_in_memory(
                external_name,
                std::borrow::Cow::Owned(canonical_asset.to_vec()),
            )?)
    }

    pub(crate) fn observe_minilm_placement(
        &self,
        session: &Session,
    ) -> Result<PlacementObservation> {
        self.placement(session)
    }

    pub(crate) fn run_minilm_cuda(
        self: &Arc<Self>,
        session: &mut Session,
        inputs: Vec<(&'static str, DynValue)>,
        shape: [usize; 3],
        extra_bytes: u64,
        headroom: u64,
        deadline: Instant,
    ) -> Result<DynValue> {
        crate::native_inference::require_service_compute()?;
        in_time(deadline)?;
        let output_name = "last_hidden_state";
        let options = RunOptions::new()?;
        let output = Tensor::from_array((shape, vec![0.0_f32; shape.iter().product()]))?;
        let options = options.with_outputs(
            OutputSelector::no_default()
                .with(output_name)
                .preallocate(output_name, output),
        );
        let claim = self.reserve_warm_work(extra_bytes, headroom, deadline)?;
        let transfers = Transfers {
            inputs: ManuallyDrop::new(inputs),
            options: ManuallyDrop::new(options),
            claim: RefCell::new(Some(claim)),
            device: self.clone(),
            settled: Cell::new(false),
        };
        let borrowed = transfers
            .inputs
            .iter()
            .map(|(name, value)| (*name, value))
            .collect::<Vec<_>>();
        let result = session
            .run_with_options(borrowed, &transfers.options)
            .map_err(run_failure);
        let wait = transfers.finish();
        match (result, wait) {
            (Ok(mut outputs), Ok(())) => outputs
                .remove(output_name)
                .context("MiniLM CUDA output was absent"),
            (Ok(outputs), Err(error)) => {
                if !transfers.settled.get() {
                    std::mem::forget(outputs);
                }
                Err(error)
            }
            (Err(error), Ok(())) => Err(error),
            (Err(error), Err(wait)) => Err(preserve_primary(
                error,
                format!("MiniLM GPU settlement also failed: {wait:#}"),
            )),
        }
    }
}

// After a failed MiniLM load, a poisoned resident remains in the runtime's
// weak-device map because unknown native work retains the strong device lease.
// Observe the exact adapter before the caller considers CPU fallback.
impl CudaRuntime {
    pub(crate) fn minilm_device_settled(&self, adapter_uuid: [u8; 16]) -> bool {
        !self.poisoned()
            && self.devices.lock().is_ok_and(|devices| {
                devices
                    .get(&adapter_uuid)
                    .and_then(Weak::upgrade)
                    .is_none_or(|device| !device.poisoned())
            })
    }
}
