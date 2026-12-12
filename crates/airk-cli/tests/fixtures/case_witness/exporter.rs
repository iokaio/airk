// SPDX-License-Identifier: Apache-2.0
//! Standalone native fixture producer. No dependency or path outside std I/O.
use std::io::{self, Read, Write};

mod docx;

fn main() -> io::Result<()> {
    assert_eq!(std::env::args().nth(1).as_deref(), Some("manuscript_docx"));
    let mut fixture = String::new();
    io::stdin().read_to_string(&mut fixture)?;
    io::stdout().write_all(&docx::document(&fixture))
}
