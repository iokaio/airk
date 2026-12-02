// SPDX-License-Identifier: Apache-2.0
//! Reuse the native payload validators and field order, translating only typed locators.

use super::*;
use std::ops::Range;

fn object(s: &str) -> Checked<BTreeMap<&str, &RawValue>> {
    Ok(serde_json::from_str(s)?)
}

fn offset(input: &str, part: &str) -> usize {
    // The raw values come from serde's borrowed parser over input.
    part.as_ptr() as usize - input.as_ptr() as usize
}

fn map_objects(
    input: &str,
    visit: &mut impl FnMut(&str) -> Checked<Option<String>>,
) -> Checked<String> {
    fn collect(
        input: &str,
        part: &str,
        edits: &mut Vec<(Range<usize>, String)>,
        visit: &mut impl FnMut(&str) -> Checked<Option<String>>,
    ) -> Checked<()> {
        match part.as_bytes().first() {
            Some(b'{') => {
                if let Some(replacement) = visit(part)? {
                    let start = offset(input, part);
                    edits.push((start..start + part.len(), replacement));
                    return Ok(());
                }
                for value in object(part)?.values() {
                    collect(input, value.get(), edits, visit)?;
                }
            }
            Some(b'[') => {
                for value in serde_json::from_str::<Vec<&RawValue>>(part)? {
                    collect(input, value.get(), edits, visit)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    let mut edits = Vec::new();
    collect(input, input, &mut edits, visit)?;
    edits.sort_unstable_by_key(|(range, _)| range.start);
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    for (range, replacement) in edits {
        output.push_str(&input[cursor..range.start]);
        output.push_str(&replacement);
        cursor = range.end;
    }
    output.push_str(&input[cursor..]);
    Ok(output)
}

pub(super) fn from_native(
    input: &str,
    kind: Kind,
    root: impl Fn(SourceRootId) -> Checked<Sha256Digest>,
) -> Checked<Box<RawValue>> {
    let fields = object(input)?;
    let first = match kind {
        Kind::Record => "saved_at_ms",
        Kind::TrailEvent => "session_id",
    };
    let first_value = fields.get(first).ok_or(Refusal::BundleMalformed)?.get();
    // Native serialization puts the schema, ID and index before the payload.
    let first_field = offset(input, first_value) - first.len() - 3;
    let payload = format!("{{{}", &input[first_field..]);
    let portable = map_objects(&payload, &mut |part| {
        if !object(part)?.contains_key("source_root_id") {
            return Ok(None);
        }
        let native: SourceLocator = serde_json::from_str(part)?;
        let portable = PortableLocator::from_native(root(native.source_root_id)?, native);
        Ok(Some(serde_json::to_string(&portable)?))
    })?;
    Ok(RawValue::from_string(portable)?)
}

pub(super) fn inspect(item: &Item, roots: &BTreeSet<Sha256Digest>) -> Checked<ItemFacts> {
    let schema = match item.kind {
        Kind::Record => super::super::RECORD_SCHEMA,
        Kind::TrailEvent => super::super::TRAIL_SCHEMA,
    };
    require(
        item.source_schema == schema,
        Refusal::UnsupportedPayloadVersion,
    )?;
    let fields = object(item.payload.get())?;
    require(
        !["schema", "id", "index_id"]
            .iter()
            .any(|field| fields.contains_key(field)),
        Refusal::BundleMalformed,
    )?;
    // Surrogate local identities serve only the native validators. They never
    // leave this decoding step or grant lookup rights on the receiver.
    let index_id = IndexId::from_identity(Incarnation::from_bytes([1; 16]));
    let mut mapping = BTreeMap::new();
    let mut locators = Vec::new();
    let payload = map_objects(item.payload.get(), &mut |part| {
        let fields = object(part)?;
        require(
            !fields.contains_key("source_root_id") && !fields.contains_key("index_id"),
            Refusal::BundleMalformed,
        )?;
        if !fields.contains_key("root_scope") {
            return Ok(None);
        }
        let locator: PortableLocator = serde_json::from_str(part)?;
        require(
            roots.contains(&locator.root_scope),
            Refusal::ManifestMismatch,
        )?;
        let next = SourceRootId::from_identity(Incarnation::from_bytes(
            (mapping.len() as u128 + 1).to_be_bytes(),
        ));
        let source_root_id = *mapping.entry(locator.root_scope).or_insert(next);
        let native = SourceLocator {
            index_id,
            source_root_id,
            publication: locator.publication,
            source_relative_path: locator.source_relative_path.clone(),
            content_sha256: locator.content_sha256,
            lines: locator.lines,
        };
        locators.push(locator);
        Ok(Some(serde_json::to_string(&native)?))
    })?;
    let native = format!(
        "{{\"schema\":\"{schema}\",\"id\":\"{}\",\"index_id\":\"{index_id}\",{}",
        item.id,
        payload.strip_prefix('{').ok_or(Refusal::BundleMalformed)?,
    );
    let reverse: BTreeMap<_, _> = mapping.into_iter().map(|(key, id)| (id, key)).collect();
    let (canonical, class, capture, saved_at_ms, retention, references, witnesses, witness) =
        match item.kind {
            Kind::Record => {
                let row: WorkRecord = serde_json::from_str(&native)?;
                row.validate()?;
                let references = row
                    .body
                    .references()
                    .into_iter()
                    .map(|reference| PortableReference {
                        class: reference.class,
                        id: reference.id,
                        locator: reference.locator.clone().map(|locator| {
                            PortableLocator::from_native(reverse[&locator.source_root_id], locator)
                        }),
                    })
                    .collect();
                let witnesses = row
                    .body
                    .witnesses()
                    .iter()
                    .map(|reference| reference.event_id)
                    .collect();
                (
                    serde_json::to_string(&row)?,
                    row.body.class(),
                    row.body.capture(),
                    row.saved_at_ms,
                    row.retention,
                    references,
                    witnesses,
                    None,
                )
            }
            Kind::TrailEvent => {
                let row: TrailEvent = serde_json::from_str(&native)?;
                row.validate()?;
                (
                    serde_json::to_string(&row)?,
                    RecordClass::Activity,
                    Some(row.capture),
                    row.saved_at_ms,
                    row.retention,
                    Vec::new(),
                    Vec::new(),
                    Some(WitnessFacts::from_event(&row)),
                )
            }
        };
    let canonical = from_native(&canonical, item.kind, |id| {
        reverse.get(&id).copied().ok_or(Refusal::BundleMalformed)
    })?;
    require(
        canonical.get() == item.payload.get(),
        Refusal::BundleMalformed,
    )?;
    Ok(ItemFacts {
        class,
        capture,
        saved_at_ms,
        retention,
        locators,
        references,
        witnesses,
        witness,
    })
}
