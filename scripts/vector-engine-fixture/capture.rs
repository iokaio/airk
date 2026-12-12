// SPDX-License-Identifier: Apache-2.0
//! Link this observer against the pinned predecessor build.
use airk_core::model_objects::ModelObjectSet;
use airk_kernel::{Kernel, inference_owner::run_service_inference};
use airk_retrieval::{
    embedding_worker::{self, Connector, ModelLocation, RemoteSession, Request, Response},
    model::{EmbeddingCacheStats, EmbeddingModel, inspect_object_plan},
};
use airk_store::service::{ServiceLease, model_files::ServiceModelFiles};
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// The shared path uses the native reader and forward under the same service lease.
struct Model {
    directory: PathBuf,
    reference: ModelObjectSet,
}
impl Connector for Model {
    fn open(&self, location: ModelLocation, identity: &str) -> Result<Arc<dyn RemoteSession>> {
        ensure!(matches!(location, ModelLocation::Shared { objects } if objects == self.reference));
        ensure!(identity == self.reference.legacy_identity);
        Ok(Arc::new(NativeSession(self.directory.clone())))
    }
}

struct NativeSession(PathBuf);
impl RemoteSession for NativeSession {
    fn request(&self, request: Request) -> Result<Response> {
        let model = EmbeddingModel::open(&self.0)?;
        match request {
            Request::Plan { text } => Ok(Response::Planned {
                tokens: model.planning_tokens(&text)?,
            }),
            Request::Embed { texts, .. } => Ok(Response::Embedded {
                vectors: texts
                    .iter()
                    .map(|text| model.embed_text(text))
                    .collect::<Result<_>>()?,
                execution: Box::new(EmbeddingCacheStats::default()),
            }),
            Request::Peak => Ok(Response::Peak {
                bytes: model.plan_cache_peak_bytes()?,
            }),
            _ => anyhow::bail!("unexpected predecessor embedding request"),
        }
    }
}

fn capture(output: &Path, model: &Path, sample: &Path) -> Result<()> {
    let root = output.join("source");
    fs::create_dir(&root)?;
    fs::copy(sample, root.join("sample.md"))?;
    let runtime = output.join("control");
    fs::create_dir(&runtime)?;
    let lease = Arc::new(ServiceLease::acquire(&runtime).context("acquire fixture service lease")?);
    run_service_inference(lease, || -> Result<()> {
        airk_retrieval::ensure_runtime_environment()?;
        let plan = inspect_object_plan(model)?;
        for kind in ["local", "shared"] {
            let data = output.join(kind);
            let mut kernel = Kernel::open_service_collection(&root, Some(data.clone()), kind)?;
            let installed = if kind == "shared" {
                let mut files = ServiceModelFiles::open(&runtime)?;
                let held = files.install_readers(&plan, |name| {
                    Ok(Box::new(fs::File::open(model.join(name.filename()))?))
                })?;
                let reference = files.publish_default(&plan)?;
                embedding_worker::install_connector(Arc::new(Model {
                    directory: model.to_owned(),
                    reference,
                }))?;
                kernel = kernel.with_service_models(&runtime, plan.clone())?;
                Some(held)
            } else {
                let target = data.join("models/local");
                fs::create_dir_all(&target)?;
                for name in plan.assets.keys() {
                    fs::copy(model.join(name.filename()), target.join(name.filename()))?;
                }
                None
            };
            kernel
                .index()
                .with_context(|| format!("index {kind} fixture"))?;
            let status = kernel.status()?;
            ensure!(
                status.indexed_vectors > 0,
                "predecessor must publish real vectors"
            );
            println!(
                "{}",
                serde_json::json!({"kind":kind,"indexed_vectors":status.indexed_vectors,
                "revision":status.publication.context("missing publication")?.token,
                "pipeline_digest":plan.pipeline_digest,"legacy_identity":plan.legacy_identity})
            );
            drop(installed);
        }
        Ok(())
    })?
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    ensure!(
        args.len() == 3,
        "expected fresh output directory, verified old model and fixture source file"
    );
    fs::create_dir(&args[0])?;
    capture(
        &args[0].canonicalize()?,
        &args[1].canonicalize()?,
        &args[2].canonicalize()?,
    )
}
