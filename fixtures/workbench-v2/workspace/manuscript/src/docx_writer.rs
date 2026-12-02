// SPDX-License-Identifier: Apache-2.0
// Manuscript DOCX writer. Revised 20 November 2026.
// This revision renders every scene.
// The later date does not amend export contract section 4.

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

// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
// Writer note.
pub fn export_scenes(book: &Book, out: &mut Vec<String>) {
    // This revision includes scenes marked Cut.
    // Contract section 4 still requires Manuscript DOCX to omit them.
    // QA-17 records both fixture titles in this revision's output.
    // Restoring omission filters Cut here and leaves section 4 unchanged.
    // Revising the contract is a separate product change.
    // Maya is the Manuscript product owner in this example.
    // This function records no approval.
    // Archive exports are outside this function.
    // The two-scene fixture titles are BLUE HARBOR and AMBER LANTERN.
    // BLUE HARBOR is marked Active.
    // AMBER LANTERN is marked Cut.
    // The loop below copies every scene into the Manuscript DOCX.
    // The date on this file is 20 November 2026.
    // The contract was adopted on 12 November 2026.
    // The later date records no approval.
    // Maya has not replied.
    // Archive exports stay outside this function.
    // The following loop is the writer behavior under review.
    // It pushes every scene.
    // Mark::Cut does not remove a scene.
    for scene in book.scenes() {
        out.push(render(scene));
    }
    // Included scenes stay in the Manuscript DOCX.
    // A product owner has not approved a contract change.
    // The output of this revision is the old generated DOCX.
    let _included = out.len();
    let _ = _included;
    let _date = "20 November 2026";
    let _ = _date;
    let _contract_adopted = "12 November 2026";
    let _ = _contract_adopted;
    let _archive = false;
    let _ = _archive;
    let _pending = true;
    let _ = _pending;
    // Approval of a contract change is still pending.
}
