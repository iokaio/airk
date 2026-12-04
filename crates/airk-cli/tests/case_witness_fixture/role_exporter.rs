// SPDX-License-Identifier: Apache-2.0
//! Compiled in the disposable role fixture beside its checked-in patched writer and DOCX encoder.
use std::io::{self, Read, Write};
mod docx;
mod docx_writer;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() != Some("manuscript_docx") {
        return Err("expected the Manuscript DOCX format".into());
    }
    let mut input = Vec::new();
    io::stdin().read_to_end(&mut input)?;
    let fixture: serde_json::Value = serde_json::from_slice(&input)?;
    let mut scenes = Vec::new();
    for scene in fixture["scenes"].as_array().ok_or("scenes missing")? {
        let mark = match scene["mark"].as_str() {
            Some("Active") => docx_writer::Mark::Active,
            Some("Cut") => docx_writer::Mark::Cut,
            _ => return Err("unknown scene mark".into()),
        };
        scenes.push(docx_writer::Scene {
            title: scene["title"]
                .as_str()
                .ok_or("scene title missing")?
                .to_owned(),
            mark,
        });
    }
    let mut titles = Vec::new();
    docx_writer::export_scenes(&docx_writer::Book { scenes }, &mut titles);
    io::stdout().write_all(&docx::document(&titles.join("\n")))?;
    Ok(())
}
