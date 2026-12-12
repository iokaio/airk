// SPDX-License-Identifier: Apache-2.0
// Manuscript DOCX writer. Patched revision.
// Scenes marked Cut are omitted. Section 4 of the export contract is unchanged.

pub enum Mark {
    Active,
    Cut,
}

pub struct Scene {
    pub title: String,
    pub mark: Mark,
}

pub struct Book {
    pub scenes: Vec<Scene>,
}

impl Book {
    pub fn scenes(&self) -> &[Scene] {
        &self.scenes
    }
}

fn render(scene: &Scene) -> String {
    scene.title.clone()
}

pub fn export_scenes(book: &Book, out: &mut Vec<String>) {
    for scene in book.scenes() {
        if matches!(scene.mark, Mark::Cut) {
            continue;
        }
        out.push(render(scene));
    }
}
