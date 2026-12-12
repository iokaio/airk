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

/// Replace one top-level field of a compact object, keeping every other byte.
/// Decision 88 rows carry a source root without a full locator.
fn rename_field(part: &str, from: &str, to: &str, value: Option<String>) -> Checked<String> {
    let fields = object(part)?;
    let raw = fields.get(from).ok_or(Refusal::BundleMalformed)?.get();
    let value_start = offset(part, raw);
    let key_start = value_start
        .checked_sub(from.len() + 3)
        .ok_or(Refusal::BundleMalformed)?;
    require(
        part.get(key_start..value_start) == Some(&format!("\"{from}\":")),
        Refusal::BundleMalformed,
    )?;
    let replacement = match value {
        Some(value) => serde_json::to_string(&value)?,
        None => "null".into(),
    };
    Ok(format!(
        "{}\"{to}\":{replacement}{}",
        &part[..key_start],
        &part[value_start + raw.len()..]
    ))
}

fn is_workspace_row(fields: &BTreeMap<&str, &RawValue>) -> bool {
    fields.get("kind").is_some_and(|kind| {
        matches!(
            kind.get(),
            "\"workspace_change\"" | "\"workspace_change_coverage\""
        )
    })
}

pub(super) fn from_native(
    input: &str,
    kind: Kind,
    convert: impl Fn(&SourceLocator) -> Checked<PortableLocator>,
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
        let fields = object(part)?;
        if !fields.contains_key("source_root_id") {
            return Ok(None);
        }
        if is_workspace_row(&fields) {
            let native: Option<SourceRootId> =
                serde_json::from_str(fields["source_root_id"].get())?;
            let portable = native
                .map(&root)
                .transpose()?
                .map(|scope| scope.to_string());
            return Ok(Some(rename_field(
                part,
                "source_root_id",
                "root_scope",
                portable,
            )?));
        }
        let native: SourceLocator = serde_json::from_str(part)?;
        let portable = convert(&native)?;
        Ok(Some(serde_json::to_string(&portable)?))
    })?;
    Ok(RawValue::from_string(portable)?)
}

pub(super) fn inspect(item: &Item) -> Checked<ItemFacts> {
    let schema = match item.kind {
        Kind::Record => super::super::RECORD_SCHEMA,
        Kind::TrailEvent if item.source_schema == super::super::WORKSPACE_TRAIL_SCHEMA => {
            super::super::WORKSPACE_TRAIL_SCHEMA
        }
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
    let mut indexes = BTreeMap::from([(item.origin_scope, index_id)]);
    let mut mapping = BTreeMap::new();
    let mut reverse = BTreeMap::new();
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
        if is_workspace_row(&fields) {
            require(!item.is_multi_index(), Refusal::BundleMalformed)?;
            let scope: Option<Sha256Digest> = serde_json::from_str(fields["root_scope"].get())?;
            let native = scope.map(|scope| {
                let next_root = SourceRootId::from_identity(Incarnation::from_bytes(
                    (mapping.len() as u128 + 1).to_be_bytes(),
                ));
                let source_root_id = *mapping
                    .entry((item.origin_scope, scope))
                    .or_insert(next_root);
                reverse.insert(source_root_id, (None, scope));
                source_root_id.to_string()
            });
            return Ok(Some(rename_field(
                part,
                "root_scope",
                "source_root_id",
                native,
            )?));
        }
        let locator: PortableLocator = serde_json::from_str(part)?;
        require(
            locator.origin_scope.is_some() == item.is_multi_index(),
            Refusal::BundleMalformed,
        )?;
        let origin = locator.origin(item.origin_scope);
        let next_index = IndexId::from_identity(Incarnation::from_bytes(
            (indexes.len() as u128 + 2).to_be_bytes(),
        ));
        let citation_index = *indexes.entry(origin).or_insert(next_index);
        let next_root = SourceRootId::from_identity(Incarnation::from_bytes(
            (mapping.len() as u128 + 1).to_be_bytes(),
        ));
        let source_root_id = *mapping
            .entry((origin, locator.root_scope))
            .or_insert(next_root);
        reverse.insert(source_root_id, (locator.origin_scope, locator.root_scope));
        let native = SourceLocator {
            index_id: citation_index,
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
    require(
        !item.is_multi_index() || (indexes.len() > 1 && locators.len() <= MAX_CITATIONS),
        Refusal::BundleMalformed,
    )?;
    let (canonical, class, capture, saved_at_ms, retention, references, witnesses, witness) =
        match item.kind {
            Kind::Record => {
                let row = if item.is_multi_index() {
                    WorkRecord::decode_project_disposition(native.as_bytes())?
                } else {
                    let row: WorkRecord = serde_json::from_str(&native)?;
                    row.validate()?;
                    row
                };
                let references = row
                    .body
                    .references()
                    .into_iter()
                    .map(|reference| PortableReference {
                        class: reference.class,
                        id: reference.id,
                        locator: reference.locator.as_ref().map(|locator| {
                            let (origin, root) = reverse[&locator.source_root_id];
                            PortableLocator::from_native(origin, root, locator)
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
                let row = if item.is_multi_index() {
                    TrailEvent::decode_project(native.as_bytes())?
                } else {
                    let row: TrailEvent = serde_json::from_str(&native)?;
                    row.validate()?;
                    row
                };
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
    let canonical = from_native(
        &canonical,
        item.kind,
        |locator| {
            let (origin, root) = reverse
                .get(&locator.source_root_id)
                .copied()
                .ok_or(Refusal::BundleMalformed)?;
            Ok(PortableLocator::from_native(origin, root, locator))
        },
        |source_root_id| {
            reverse
                .get(&source_root_id)
                .map(|(_, root)| *root)
                .ok_or(Refusal::BundleMalformed)
        },
    )?;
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
