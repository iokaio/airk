// SPDX-License-Identifier: Apache-2.0
// Test-only observation of the production models at the pinned reference revision.
#[cfg(all(test, feature = "gte-model-tests"))]
#[test]
#[ignore = "one-time reference writer, requires approved private assets and fresh outputs"]
fn capture_migration_reference() -> anyhow::Result<()> {
    use airk_kernel::inference_owner::run_service_inference;
    use airk_retrieval::model::EmbeddingModel;
    use anyhow::{Context, ensure};
    use serde::Deserialize;
    use std::{fs, io::Write, sync::Arc, time::Duration};

    #[derive(Deserialize)]
    struct Input {
        text: String,
    }
    #[derive(Deserialize)]
    struct Group {
        query: String,
        passages: Vec<String>,
    }

    let path = |name| std::env::var_os(name).map(PathBuf::from).context(name);
    let output = path("AIRK_CAPTURE_OUT")?;
    let input = path("AIRK_CAPTURE_INPUT")?;
    let lease = Arc::new(airk_store::service::ServiceLease::acquire(&path("AIRK_CAPTURE_LEASE")?)?);
    run_service_inference(lease, || -> anyhow::Result<()> {
        airk_retrieval::ensure_runtime_environment()?;
        ensure!(airk_retrieval::available_execution_providers()? == ["CPUExecutionProvider"]);
        let inputs: Vec<Input> = serde_json::from_slice(&fs::read(input.join("minilm-inputs.json"))?)?;
        ensure!(inputs.len() >= 200);
        let model = EmbeddingModel::open(&path("AIRK_TEST_MODEL_DIR")?)?;
        let mut vectors = Vec::with_capacity(inputs.len() * 384 * 4);
        for row in inputs {
            let vector = model.embed_text(&row.text)?.context("missing vector")?;
            ensure!(vector.len() == 384 && vector.iter().all(|x| x.is_finite()));
            for x in vector {
                vectors.extend_from_slice(&x.to_le_bytes());
            }
        }
        fs::File::create_new(output.join("minilm.f32le"))?.write_all(&vectors)?;
        drop(model);

        let groups: Vec<Group> = serde_json::from_slice(&fs::read(input.join("gte-inputs.json"))?)?;
        ensure!(groups.len() == 10);
        let deadline = || Instant::now() + Duration::from_secs(10);
        let bundle = Bundle::read(&path("AIRK_TEST_GTE_PAYLOAD")?.canonicalize()?, GteRoute::Cpu, deadline())
            .map_err(|error| anyhow::anyhow!("bundle read: {error:?}"))?;
        let mut resident = Resident::open(bundle, ThreadPolicy::DEFAULT, None)
            .map_err(|error| anyhow::anyhow!("resident open: {error:?}"))?;
        let options = RunOptions::new()?;
        let mut results = Vec::new();
        for group in groups {
            ensure!(group.passages.len() == 3);
            let result = resident.score(&group.query, &group.passages, &options, deadline())
                .map_err(|error| anyhow::anyhow!("score: {error:?}"))?;
            ensure!(result.logits.len() == 3 && result.logits.iter().all(|x| x.is_finite()));
            let ranked = super::presentation::order(result.logits.clone());
            results.push(serde_json::json!({"logits":result.logits,"ranked":ranked}));
        }
        let mut file = fs::File::create_new(output.join("gte-scores.json"))?;
        serde_json::to_writer_pretty(&mut file, &results)?;
        file.write_all(b"\n")?;
        Ok(())
    })?
}
