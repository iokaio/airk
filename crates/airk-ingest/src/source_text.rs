// SPDX-License-Identifier: Apache-2.0
//! Parser events located in the original UTF-8 source, including its byte-order mark.

use pulldown_cmark::{Event as MarkdownEvent, Options, Parser};
use quick_xml::{Reader, events::Event as XmlEvent};
use std::ops::Range;

pub(crate) fn bom_len(text: &str) -> usize {
    if text.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    }
}

/// The XML slice reader consumes a BOM before it starts counting bytes.
/// Keep the original input to preserve Quick-XML's handling of the leading mark.
pub(crate) struct XmlReader<'a> {
    reader: Reader<&'a [u8]>,
    bom: usize,
}

impl<'a> XmlReader<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self {
            reader: Reader::from_str(text),
            bom: bom_len(text),
        }
    }

    pub(crate) fn read(&mut self) -> quick_xml::Result<(XmlEvent<'a>, Range<usize>)> {
        let start = self.bom + self.reader.buffer_position() as usize;
        let event = self.reader.read_event()?;
        let end = self.bom + self.reader.buffer_position() as usize;
        Ok((event, start..end))
    }
}

/// Pulldown-cmark reads the BOM as prose. Pass the text after it and translate
/// each event range back to the exact original source.
pub(crate) fn markdown_events(
    text: &str,
    options: Options,
) -> impl Iterator<Item = (MarkdownEvent<'_>, Range<usize>)> {
    let bom = bom_len(text);
    Parser::new_ext(&text[bom..], options)
        .into_offset_iter()
        .map(move |(event, range)| (event, range.start + bom..range.end + bom))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulldown_cmark::{CodeBlockKind, Tag};

    #[test]
    fn markdown_utf8_bom_keeps_the_first_fence_at_original_offsets() {
        let text = "\u{feff}\x60\x60\x60{r}\r\nx <- 1\r\n\x60\x60\x60\r\n";
        let (event, span) = markdown_events(text, Options::all()).next().unwrap();
        assert!(matches!(
            event,
            MarkdownEvent::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) if &*info == "{r}"
        ));
        assert_eq!(span.start, 3);
        assert_eq!(
            text[span].trim_end_matches(['\r', '\n']),
            text[3..].trim_end_matches(['\r', '\n'])
        );
    }
}
