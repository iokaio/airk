// SPDX-License-Identifier: Apache-2.0
//! The proof that an edit changed only AIRK's entry. It compares the two texts
//! byte by byte and knows nothing of how the edit was made.
//!
//! Each text has cuts: the places of AIRK's entries. Around a cut the spaces,
//! line breaks and commas may differ, because they separate an entry from its
//! neighbors. A comma that stands before or after a comment there may differ
//! too. Everything else must be equal, comments and spacing included.
use super::{
    Agent, jsonc,
    recognize::{Declaration, Parser, Recognized},
    setup::seen,
    toml,
};
use airk_core::{agent_clients::Scope, identity::Incarnation};

/// One place that belongs to AIRK's entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cut {
    pub start: usize,
    pub end: usize,
    /// Only one comma. The spaces around it still count.
    pub comma: bool,
}

/// AIRK's entries in one text.
pub(super) struct Own<'a> {
    pub agent: Agent,
    pub rows: &'a [Declaration],
    /// The credential inputs for VS Code that these entries name.
    pub inputs: Vec<Incarnation>,
}

impl<'a> Own<'a> {
    pub fn new(agent: Agent, scope: Scope, rows: &'a [Declaration]) -> Self {
        let inputs = rows
            .iter()
            .filter(|_| agent == Agent::Copilot)
            .filter_map(|row| match seen(agent, scope, row) {
                Some(Recognized::Https { id, .. }) => id,
                _ => None,
            })
            .collect();
        Self {
            agent,
            rows,
            inputs,
        }
    }

    /// The cuts in `source`. With `container`, the group of servers itself is
    /// new and holds nothing else.
    fn cuts(&self, source: &str, container: bool) -> Result<Vec<Cut>, String> {
        if Parser::of(self.agent) == Parser::Codex {
            let keys: Vec<_> = self.rows.iter().map(|row| row.server_key.clone()).collect();
            return toml::own_cuts(source, &keys);
        }
        let tree = jsonc::parse(source)?;
        let mut cuts = Vec::new();
        let only = |node: &jsonc::Node| match &node.kind {
            jsonc::Kind::Object(members) => members.len() == self.rows.len(),
            _ => false,
        };
        let group = [self.agent.container().to_owned()];
        if container && tree.at(&group).is_some_and(only) {
            jsonc::member_cuts(source, &tree, &group[0], &mut cuts);
        } else {
            for row in self.rows {
                if let Some(node) = tree.at(&row.container) {
                    jsonc::member_cuts(source, node, &row.server_key, &mut cuts);
                }
            }
        }
        if let Some(node) = tree.at(&["inputs".to_owned()])
            && let jsonc::Kind::Array(items) = &node.kind
        {
            for (index, item) in items.iter().enumerate() {
                let own = item.value()["id"].as_str().is_some_and(|name| {
                    self.inputs
                        .iter()
                        .any(|id| name == format!("airkToken_{id}"))
                });
                if own {
                    jsonc::child_cuts(source, node, index, &mut cuts);
                }
            }
        }
        cuts.sort_by_key(|cut| (cut.start, cut.end));
        Ok(cuts)
    }
}

/// Whether `before` and `after` differ only in AIRK's entries.
pub(super) fn is_unchanged(
    agent: Agent,
    scope: Scope,
    before: (&str, &[Declaration]),
    after: (&str, &[Declaration]),
) -> Result<bool, String> {
    let had_group = Parser::of(agent) == Parser::Codex
        || jsonc::parse(before.0)?
            .at(&[agent.container().to_owned()])
            .is_some();
    let own = Own::new(agent, scope, before.1);
    let cuts = own.cuts(before.0, false)?;
    // What the entry named before is AIRK's in both texts.
    let own = Own {
        rows: after.1,
        ..own
    };
    let cuts_after = own.cuts(after.0, !had_group)?;
    // A new table ends an unfinished last line first.
    let ended = format!("{}{}", before.0, toml::eol(before.0));
    let unfinished = Parser::of(agent) == Parser::Codex && !before.0.ends_with('\n');
    let text = if unfinished && after.0.starts_with(&ended) {
        &ended
    } else {
        before.0
    };
    Ok(same(text, &cuts, after.0, &cuts_after))
}

/// One text and the position in it.
struct Side<'a> {
    text: &'a [u8],
    cuts: std::iter::Peekable<std::slice::Iter<'a, Cut>>,
    at: usize,
}

impl Side<'_> {
    /// Pass the cuts that begin here. Answers which kinds there were.
    fn pass(&mut self) -> (bool, bool) {
        let (mut entry, mut comma) = (false, false);
        while let Some(cut) = self.cuts.next_if(|cut| cut.start <= self.at) {
            self.at = self.at.max(cut.end);
            entry |= !cut.comma;
            comma |= cut.comma;
        }
        (entry, comma)
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn skip(&mut self, separator: fn(u8) -> bool) {
        while self.peek().is_some_and(separator)
            && self.cuts.peek().is_none_or(|cut| cut.start > self.at)
        {
            self.at += 1;
        }
    }
}

pub(super) fn separator(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b',')
}

fn same(before: &str, cuts: &[Cut], after: &str, cuts_after: &[Cut]) -> bool {
    let mut one = Side {
        text: before.as_bytes(),
        cuts: cuts.iter().peekable(),
        at: 0,
    };
    let mut two = Side {
        text: after.as_bytes(),
        cuts: cuts_after.iter().peekable(),
        at: 0,
    };
    loop {
        loop {
            let ((entry, comma), (entry_two, comma_two)) = (one.pass(), two.pass());
            if entry || entry_two {
                one.skip(separator);
                two.skip(separator);
            } else if comma != comma_two {
                // The other text can have a comma here, or none.
                let other = if comma { &mut two } else { &mut one };
                if other.peek() == Some(b',') {
                    other.at += 1;
                }
            } else {
                break;
            }
        }
        match (one.peek(), two.peek()) {
            (None, None) => return true,
            (left, right) if left == right => {
                one.at += 1;
                two.at += 1;
            }
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests;
