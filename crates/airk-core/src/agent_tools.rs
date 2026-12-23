// SPDX-License-Identifier: Apache-2.0
//! The read-only tools of an agent: their names, their schemas and the
//! translation of their arguments into the one native read.
//!
//! Every transport (`/mcp`, `/api/v1/tools`, `airk mcp call`) lists
//! [`catalog`] and hands a call to the service, which translates it here. The
//! native types judge each value, so a schema states a rule and never owns it.
//! Nothing here knows a folder: an argument is judged before any selection
//! exists, and its refusal names the argument and never the value.
use crate::{
    change_map::{ChangeMapRequest, MAX_CHANGE_BYTES, MAX_TARGET_BYTES},
    evidence_read::{
        DEFAULT_READ_LINES, EvidenceOperation, EvidenceReadError, EvidenceReadRequest,
        EvidenceRefused, LineSpan, MAX_READ_LINES, MIN_REPLY_BYTES, ReadInput, SearchInput,
    },
    location_selection::{LocationRequest, LocationSelector},
    location_tree::RequestedLimits,
    project_profile::ProfileRequest,
    read_attempt::ReadAttemptBudget,
    read_scope::EvidenceBase,
    search_expression::{self, MAX_EXPRESSION_BYTES},
    usage::ClientFamily,
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use std::sync::OnceLock;

pub use crate::tool_names::{
    AGENT_HELP as HELP, AGENT_MAP_CHANGE as MAP_CHANGE, AGENT_PROJECT_OVERVIEW as PROJECT_OVERVIEW,
    AGENT_READ_SOURCE as READ_SOURCE, AGENT_RELATED_CODE as RELATED_CODE, AGENT_SEARCH as SEARCH,
};

/// The reply of a read when the call names no size: a page of 8 results from
/// up to 12 folders, or 200 lines.
pub const DEFAULT_REPLY_BYTES: u64 = MIN_REPLY_BYTES;
/// Common clients cut or refuse a longer tool result, and a cut reply loses
/// its page token.
pub const MAX_REPLY_BYTES: u64 = 64 * 1024;

/// The bounds of a Help answer.
pub const HELP_REPLY_BYTES: std::ops::RangeInclusive<usize> = 4 * 1024..=32 * 1024;

type Arguments = Map<String, Value>;
type Refused = Box<EvidenceReadError>;

const SEARCH_FIELDS: &[(&str, &str)] = &[
    ("query", "query"),
    ("match", "match"),
    ("kind", "kind"),
    ("type", "filters/categories"),
    ("exclude_type", "filters/exclude_categories"),
    ("language", "filters/languages"),
    ("ext", "filters/extensions"),
    ("exclude_ext", "filters/exclude_extensions"),
];

const SEARCH_CONTROLS: &[(&str, &str)] =
    &[("sort", "order"), ("limit", "limit"), ("detail", "detail")];

/// The definition of every tool, as `tools/list` returns it.
pub fn catalog() -> &'static [Value] {
    static CATALOG: OnceLock<Vec<Value>> = OnceLock::new();
    CATALOG.get_or_init(definitions)
}

/// The names in the catalog, in its order.
pub fn names() -> impl Iterator<Item = &'static str> {
    catalog().iter().filter_map(|tool| tool["name"].as_str())
}

/// The definition of one tool, or the refusal of a name that is no tool.
pub fn definition(tool: &str) -> Result<&'static Value, Refused> {
    catalog()
        .iter()
        .find(|entry| entry["name"] == tool)
        .ok_or_else(|| {
            Box::new(EvidenceReadError {
                code: "unknown_tool".into(),
                message: format!("AIRK has these tools: {}.", joined(names())),
                retryable: false,
                retry_after_ms: None,
                details: None,
                context: None,
            })
        })
}

/// Refuse a name that is no tool and an argument that the tool does not have.
pub fn accept(tool: &str, arguments: &Arguments) -> Result<&'static Value, Refused> {
    let definition = definition(tool)?;
    let known = properties(definition);
    let Some(unknown) = arguments.keys().find(|name| !known.contains_key(*name)) else {
        return Ok(definition);
    };
    let plain = unknown.len() <= 64
        && unknown
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    let unknown = if plain { unknown } else { "" };
    Err(invalid(format!(
        "unknown argument `{unknown}`. {tool} takes {}.",
        joined(known.keys().map(String::as_str))
    )))
}

/// One call as the native read that answers it. The base is held by the
/// service and never named: the placeholder only enters the request digest,
/// which is the same for every page of one request.
pub fn request(
    tool: &str,
    arguments: Arguments,
    usage_client: ClientFamily,
    read_attempt: ReadAttemptBudget,
) -> Result<EvidenceReadRequest, Refused> {
    let mut call = Call {
        schema: properties(accept(tool, &arguments)?),
        arguments,
    };
    let operation = match tool {
        PROJECT_OVERVIEW => EvidenceOperation::Overview(call.overview()?),
        SEARCH => EvidenceOperation::Search(call.search()?),
        READ_SOURCE => EvidenceOperation::Read(call.read()?),
        MAP_CHANGE | RELATED_CODE => EvidenceOperation::Map(call.map(tool == RELATED_CODE)?),
        // Help reads no evidence, and `accept` refused every other name.
        _ => return Err(Box::new(EvidenceRefused::ScopedReadUnavailable.error())),
    };
    let request = EvidenceReadRequest {
        base: EvidenceBase::Named {
            name: "selection".into(),
        },
        locations: call.locations()?,
        operation,
        limits: RequestedLimits {
            time_ms: None,
            max_bytes: Some(call.reply_bytes()?),
        },
        continuation: call.value("continuation")?,
        context: None,
        refresh: Vec::new(),
        usage_client,
        read_attempt,
    };
    debug_assert!(call.arguments.is_empty(), "an argument was not used");
    Ok(request)
}

struct Call {
    schema: &'static Map<String, Value>,
    arguments: Arguments,
}

impl Call {
    fn overview(&mut self) -> Result<ProfileRequest, Refused> {
        if self.arguments.contains_key("component") && self.arguments.contains_key("at") {
            return Err(invalid(
                "`component` and `at` cannot be used together.".into(),
            ));
        }
        let at = self
            .value::<String>("at")?
            .map(|at| self.place("at", &at))
            .transpose()?;
        let mut input = json!({});
        if let Some(at) = at {
            input["active_path"] = json!(at);
        }
        self.native(
            input,
            &[
                ("component", "component"),
                ("focus", "focus"),
                ("brief", "brief"),
            ],
        )
    }

    fn search(&mut self) -> Result<SearchInput, Refused> {
        let fields = if self.arguments.contains_key("expr") {
            if let Some((name, _)) = SEARCH_FIELDS
                .iter()
                .find(|(name, _)| self.arguments.contains_key(*name))
            {
                return Err(invalid(format!("Give `{name}` or `expr`, never both.")));
            }
            let expr = self
                .value::<String>("expr")?
                .ok_or_else(|| self.refuse("expr"))?;
            let parsed =
                search_expression::parse(&expr).map_err(|error| invalid(error.to_string()))?;
            json!(parsed)
        } else {
            if !self.arguments.contains_key("query") {
                return Err(self.refuse("query"));
            }
            json!({"query": "any"})
        };
        let input: SearchInput =
            self.native(fields, SEARCH_FIELDS.iter().chain(SEARCH_CONTROLS))?;
        input.check_terms().map_err(|_| self.refuse("query"))?;
        Ok(input)
    }

    fn map(&mut self, related: bool) -> Result<ChangeMapRequest, Refused> {
        let target = self.value::<String>("target")?;
        let change = self.value::<String>("change")?;
        let (name, subject) = match (target, change) {
            (Some(target), None) => ("target", json!({"kind": "target", "target": target})),
            (None, Some(change)) if !related => {
                ("change", json!({"kind": "change", "change": change}))
            }
            (None, _) if related => return Err(self.refuse("target")),
            _ => return Err(invalid("Give exactly one of `target` and `change`.".into())),
        };
        let subject: crate::change_map::ChangeSubject =
            serde_json::from_value(subject).map_err(|_| self.refuse(name))?;
        if related && !self.arguments.contains_key("focus") {
            return Err(self.refuse("focus"));
        }
        // The map already returns the evidence for every relationship. The
        // compatibility flag selects no extra details.
        self.value::<bool>("detail")?;
        self.native(
            json!({"subject": subject}),
            &[
                ("focus", "focus"),
                ("type", "filters/categories"),
                ("exclude_type", "filters/exclude_categories"),
                ("language", "filters/languages"),
                ("ext", "filters/extensions"),
                ("exclude_ext", "filters/exclude_extensions"),
                ("sort", "order"),
                ("limit", "limit"),
            ],
        )
    }

    fn read(&mut self) -> Result<ReadInput, Refused> {
        const PLACES: [&str; 10] = [
            "lines", "section", "slide", "block", "table", "row", "sheet", "range", "column",
            "phrase",
        ];
        let given: Vec<String> = PLACES
            .into_iter()
            .filter(|name| self.arguments.contains_key(*name))
            .map(|name| format!("`{name}`"))
            .collect();
        if let Some(reference) = self.value::<String>("ref")? {
            if self.arguments.contains_key("path") || !given.is_empty() {
                return Err(invalid(
                    "`ref` cannot be used with `path` or a passage selector.".into(),
                ));
            }
            let input: ReadInput =
                self.native(json!({"ref": reference}), &[("detail", "detail")])?;
            input.validate().map_err(|error| {
                Box::new(
                    error
                        .downcast::<EvidenceRefused>()
                        .unwrap_or(EvidenceRefused::InvalidArguments)
                        .error(),
                )
            })?;
            return Ok(input);
        }
        let path = self
            .value::<String>("path")?
            .ok_or_else(|| invalid("Give `path` or `ref`.".into()))?;
        let at = self.place("path", &path)?;
        let mut input = json!({"path": at.path, "folder": at.folder});
        if let Some(lines) = self.value::<String>("lines")? {
            let lines = LineSpan::written(&lines)
                .filter(LineSpan::validate)
                .ok_or_else(|| self.refuse("lines"))?;
            input["lines"] = json!(lines);
        }
        let input: ReadInput = self.native(
            input,
            &[
                ("section", "section"),
                ("slide", "slide"),
                ("block", "block"),
                ("table", "table"),
                ("row", "row"),
                ("sheet", "sheet"),
                ("range", "range"),
                ("column", "header"),
                ("phrase", "phrase"),
                ("detail", "detail"),
            ],
        )?;
        input.validate().map_err(|_| match given.as_slice() {
            [] => self.refuse("path"),
            given => invalid(format!(
                "{} is no valid place in one file. Give `lines` alone, or one of `section`, `slide`, `block`, `table` and `sheet`; `row` needs `table` or `sheet`; `range` and `column` need `sheet`.",
                joined(given.iter().map(String::as_str))
            )),
        })?;
        Ok(input)
    }

    fn locations(&mut self) -> Result<LocationRequest, Refused> {
        let mut native = Map::new();
        let mut include = Vec::new();
        let mut given = Vec::new();
        for (name, mode) in [
            ("path", Some("subtree")),
            ("repo", Some("repository")),
            ("exclude_path", None),
        ] {
            let Some(places) = self.value::<Vec<String>>(name)? else {
                continue;
            };
            if places.is_empty() {
                return Err(self.refuse(name));
            }
            given.push(name);
            let places = places
                .iter()
                .map(|place| self.place(name, place))
                .collect::<Result<Vec<_>, _>>()?;
            match mode {
                Some(mode) => {
                    include.extend(places.iter().map(|at| json!({"mode": mode, "at": at})));
                    native.insert("include".into(), json!(include));
                }
                None => {
                    native.insert("exclude".into(), json!(places));
                }
            }
        }
        serde_json::from_value(Value::Object(native)).map_err(|_| {
            refused(
                EvidenceRefused::LocationMalformed,
                format!(
                    "{} names a place twice, or more than 128 places.",
                    joined(given.into_iter())
                ),
            )
        })
    }

    fn reply_bytes(&mut self) -> Result<u64, Refused> {
        let bytes = self.value("max_bytes")?.unwrap_or(DEFAULT_REPLY_BYTES);
        (MIN_REPLY_BYTES..=MAX_REPLY_BYTES)
            .contains(&bytes)
            .then_some(bytes)
            .ok_or_else(|| self.refuse("max_bytes"))
    }

    /// `input` with the given arguments in their native fields. Each one is
    /// first decoded alone, so a refusal names the argument that caused it.
    fn native<'a, T: DeserializeOwned>(
        &mut self,
        mut input: Value,
        fields: impl IntoIterator<Item = &'a (&'static str, &'a str)>,
    ) -> Result<T, Refused> {
        for (name, field) in fields {
            let Some(value) = self.value::<Value>(name)? else {
                continue;
            };
            let mut target = &mut input;
            for part in field.split('/') {
                target = &mut target[part];
            }
            *target = value;
            serde_json::from_value::<T>(input.clone()).map_err(|_| self.refuse(name))?;
        }
        serde_json::from_value(input)
            .map_err(|_| Box::new(EvidenceRefused::InvalidArguments.error()))
    }

    /// Take one argument. An explicit null is no value and no omission.
    fn value<T: DeserializeOwned>(&mut self, name: &str) -> Result<Option<T>, Refused> {
        self.arguments
            .remove(name)
            .map(|value| {
                Some(value)
                    .filter(|value| !value.is_null())
                    .and_then(|value| serde_json::from_value(value).ok())
                    .ok_or_else(|| self.refuse(name))
            })
            .transpose()
    }

    fn place(&self, name: &str, written: &str) -> Result<LocationSelector, Refused> {
        LocationSelector::written(written).map_err(|_| {
            refused(
                EvidenceRefused::LocationMalformed,
                format!(
                    "argument `{name}` is not PATH or FOLDER:PATH. Use the indexed path, relative to its folder, with / between parts and . for the folder itself."
                ),
            )
        })
    }

    fn refuse(&self, name: &str) -> Refused {
        invalid(format!(
            "argument `{name}` is missing or not valid. It takes {}.",
            form(&self.schema[name])
        ))
    }
}

/// What one argument takes, read from its schema.
fn form(schema: &Value) -> String {
    let values = |schema: &Value| {
        joined(
            schema["enum"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
    };
    let form = match schema["type"].as_str() {
        None => return format!("one of {}", values(schema)),
        Some("boolean") => return "true or false".into(),
        Some("integer") => {
            let from = &schema["minimum"];
            return match &schema["maximum"] {
                Value::Null => format!("a whole number from {from}"),
                to => format!("a whole number from {from} to {to}"),
            };
        }
        Some("array") if schema["items"]["enum"].is_array() => {
            return format!("a list of {}", values(&schema["items"]));
        }
        Some("array") => "a list of texts",
        Some(_) => "text",
    };
    match (&schema["maxLength"], schema["description"].as_str()) {
        (Value::Number(bytes), _) => format!("{form} of 1 to {bytes} bytes"),
        (_, Some(description)) => format!("{form}: {}", description.trim_end_matches('.')),
        _ => form.into(),
    }
}

fn properties(definition: &'static Value) -> &'static Map<String, Value> {
    definition["inputSchema"]["properties"]
        .as_object()
        .expect("every tool has properties")
}

fn joined<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names.collect::<Vec<_>>().join(", ")
}

fn invalid(message: String) -> Refused {
    refused(EvidenceRefused::InvalidArguments, message)
}

fn refused(code: EvidenceRefused, message: String) -> Refused {
    let mut error = code.error();
    error.message = message;
    Box::new(error)
}

/// A tool whose arguments are the listed groups of properties together.
fn tool(name: &str, description: &str, required: &[&str], groups: &[Value]) -> Value {
    let mut properties = Map::new();
    for group in groups {
        properties.extend(group.as_object().expect("a group of properties").clone());
    }
    let mut schema =
        json!({"type": "object", "properties": properties, "additionalProperties": false});
    let alternatives = match name {
        READ_SOURCE => Some(["path", "ref"]),
        MAP_CHANGE => Some(["target", "change"]),
        _ => None,
    };
    if name == SEARCH {
        let expression_conflicts: Vec<_> = SEARCH_FIELDS
            .iter()
            .map(|(name, _)| json!({"required": [name]}))
            .collect();
        schema["oneOf"] = json!([
            {"required": ["query"], "not": {"required": ["expr"]}},
            {"required": ["expr"], "not": {"anyOf": expression_conflicts}},
        ]);
    } else if let Some([first, second]) = alternatives {
        schema["oneOf"] = json!([{"required": [first]}, {"required": [second]}]);
    }
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    json!({
        "name": name, "description": description, "inputSchema": schema,
        "annotations": {"readOnlyHint": true, "openWorldHint": false},
    })
}

fn definitions() -> Vec<Value> {
    let places = |description| json!({"type": "array", "items": {"type": "string"}, "maxItems": 128, "description": description});
    let texts = |description| json!({"type": "array", "items": {"type": "string"}, "maxItems": 32, "description": description});
    let number = json!({"type": "integer", "minimum": 1});
    let categories = json!({"type": "array", "items": {"enum": ["code", "tests", "configuration", "documents", "misc"]}});
    let scope = json!({
        "path": places("Only these directories: PATH or FOLDER:PATH."),
        "repo": places("Only these repositories, by directory."),
        "exclude_path": places("Without these directories."),
    });
    let page = json!({
        "continuation": {"type": "string", "description": "From the previous reply; repeat the other arguments."},
        "max_bytes": {"type": "integer", "minimum": MIN_REPLY_BYTES, "maximum": MAX_REPLY_BYTES, "description": "Reply size. Default 16384."},
    });
    let results = |default: usize| {
        json!({
            "type": categories, "exclude_type": categories,
            "language": texts("Indexed languages, such as rust."),
            "ext": texts("File-name endings with the dot, such as .cs."),
            "exclude_ext": texts("As ext."),
            "sort": {"enum": ["best", "code_first", "documents_first", "category", "path"]},
            "limit": {"type": "integer", "minimum": 1, "maximum": crate::result_page::MAX_PAGE, "description": format!("Results on a page. Default {default}.")},
        })
    };
    let map_focus = json!({"enum": ["callers", "callees", "tests", "contracts", "consumers", "trace"], "description": "Follow one kind of link."});
    let map_target = json!({"type": "string", "maxLength": MAX_TARGET_BYTES, "description": "A symbol, path, path:line, phrase or requirement ID."});
    let map_detail = json!({"detail": {"type": "boolean", "description": "Relationships already include their evidence."}});
    vec![
        tool(
            PROJECT_OVERVIEW,
            "Describe the project: components, entry points, stack, interfaces, dependencies, deployment, tests and guidance, each claim with its source. Start with brief=true. focus=locations lists what you may read.",
            &[],
            &[
                json!({
                    "brief": {"type": "boolean", "description": "A briefing of at most 4096 bytes instead of the detail."},
                    "focus": {"enum": ["locations", "stack", "components", "interfaces", "dependencies", "deployment", "tests", "guidance", "requirements"], "description": "One section."},
                    "component": {"type": "string", "description": "One component by its declared name."},
                    "at": {"type": "string", "description": "PATH or FOLDER:PATH you work in, for the component that contains it. Not with component."},
                }),
                scope.clone(),
                page.clone(),
            ],
        ),
        tool(
            SEARCH,
            "Find a name, phrase, ID or value in the indexed code and documents. Use query and typed options to compose a search. Use expr for an expression a person gave you.",
            &[],
            &[
                json!({
                    "query": {"type": "string", "maxLength": crate::agent_assist::tools::MAX_QUERY_BYTES},
                    "expr": {"type": "string", "maxLength": MAX_EXPRESSION_BYTES, "description": "Human-supplied expression, up to 512 UTF-8 bytes."},
                    "match": {"enum": ["terms", "phrase", "exact"], "description": "terms (default) needs every word in one passage, so send a few words, a name or an ID, not a question; phrase is contiguous text; exact is one identifier or ID."},
                    "kind": {"enum": ["definition", "reference", "file", "text"]},
                }),
                results(crate::result_page::SEARCH_PAGE),
                json!({"detail": {"type": "boolean", "description": "Add the signature of the enclosing definition."}}),
                scope.clone(),
                page.clone(),
            ],
        ),
        tool(
            READ_SOURCE,
            "Read one indexed file: lines of text or code, or a section, slide, table row or cells of a document. Use a path or reopen a passage with its issued ref.",
            &[],
            &[
                json!({
                    "path": {"type": "string", "description": "PATH or FOLDER:PATH of the file."},
                    "ref": {"type": "string", "description": "An issued citation reference, instead of path and place."},
                    "lines": {"type": "string", "description": format!("START:END, such as 81:97. Default 1:{DEFAULT_READ_LINES}. At most {MAX_READ_LINES} lines. Not with a document place.")},
                    "section": {"type": "string", "description": "Heading."},
                    "slide": number, "block": number, "table": number,
                    "row": {"type": "integer", "minimum": 1, "description": "With table or sheet."},
                    "sheet": {"type": "string"},
                    "range": {"type": "string", "description": "Cells of the sheet, such as B18:D18."},
                    "column": {"type": "string", "description": "Header text of a sheet column."},
                    "phrase": {"type": "string", "description": "The place where this text stands."},
                    "detail": {"type": "boolean"},
                }),
                page.clone(),
            ],
        ),
        tool(
            MAP_CHANGE,
            "Plan a change: find edit sites, requirements, tests, consumers and compatibility, with citations and gaps. Give target or change. To follow just one kind of link from a known target, use related_code.",
            &[],
            &[
                json!({
                    "target": map_target,
                    "change": {"type": "string", "maxLength": MAX_CHANGE_BYTES, "description": "The change in words."},
                    "focus": map_focus,
                }),
                results(crate::result_page::MAP_PAGE),
                map_detail.clone(),
                scope.clone(),
                page.clone(),
            ],
        ),
        tool(
            RELATED_CODE,
            "Follow one kind of link from a known target, such as callers, tests or contracts. To plan a change across several kinds of link, use map_change.",
            &["target", "focus"],
            &[
                json!({"target": map_target, "focus": map_focus}),
                results(crate::result_page::MAP_PAGE),
                map_detail,
                scope,
                page,
            ],
        ),
        tool(
            HELP,
            "How AIRK works, what this service offers and how to connect it. Needs no folder. topic=skills lists the skills; with skill=<name>, detail=guide returns the procedure. Without arguments it lists the topics.",
            &[],
            &[json!({
                "question": {"type": "string", "description": "In plain words."},
                "topic": {"type": "string"},
                "tool": {"type": "string", "description": "The schema of one tool."},
                "command": {"type": "string", "description": "The help of one airk command. Never runs it."},
                "skill": {"type": "string", "description": "With topic=skills."},
                "detail": {"enum": ["guide"]},
                "start_line": number,
                "max_bytes": {"type": "integer", "minimum": HELP_REPLY_BYTES.start(), "maximum": HELP_REPLY_BYTES.end(), "description": "Default 8192."},
            })],
        ),
    ]
}

#[cfg(test)]
mod tests;
