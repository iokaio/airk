// SPDX-License-Identifier: Apache-2.0
//! Stored provenance for OCR artifacts created by older AIRK versions.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OcrProvenance {
    pub schema: u32,
    pub source_sha256: String,
    pub tesseract_sha256: String,
    pub renderer_sha256: Option<String>,
    pub traineddata_sha256: BTreeMap<String, String>,
    pub language: String,
    pub first_page: usize,
    pub last_page: usize,
    pub pages_with_text: usize,
    pub dpi: u32,
    pub coverage: String,
}
