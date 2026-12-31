// SPDX-License-Identifier: Apache-2.0
//! What a source file says about one name, for a map of a change: where it is
//! declared, written, read, called, imported and asserted, what the name is
//! tied to, and under which written conditions.
//!
//! The facts come from one parse of the saved text at query time; nothing is
//! stored. They state only what the file itself proves. A name is tied to a
//! declaration of the same file by scope, by `self` or by a written type, and
//! to another file by an import. A spelling alone ties nothing. A condition
//! that this module cannot write out completely is reported as incomplete,
//! never left out.
//!
//! Rust, Python, JavaScript, TypeScript, Go, Java and C# have their own rules.
//! Every other language with a grammar tells only calls from other places, ties
//! nothing, and reports each condition as incomplete.
use super::profile_id;
use airk_core::{
    change_map::{
        forms::{ASSERTIONS, EXPECT_MODULES, EXPECTATIONS, MACRO_CRATES, Provider, READING_MACROS},
        member::UseKind,
    },
    project_profile::MAX_CLAIM_TEXT,
};
use std::{cell::RefCell, collections::HashMap, ops::ControlFlow, rc::Rc};
use tree_sitter::{Node, ParseOptions, Parser};

/// The longest text that is parsed, the nodes that its tree may have and how
/// deep they may lie. A file past one of them is a cut.
const MAX_TEXT: usize = 8 * 1024 * 1024;
const MAX_NODES: usize = 2_000_000;
const MAX_NODE_DEPTH: usize = 1_024;
/// The start of a callee that has no name, as a row shows it.
const MAX_CALLEE: usize = 80;
/// Conditions around one place. A row states far fewer.
const MAX_GUARDS: usize = 16;
/// Names looked at between two questions whether to stop.
const STOP_EVERY: usize = 256;
/// How deep the variables of a written path may refer to each other.
const MAX_PATH_STEPS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lang {
    Rust,
    Python,
    Script,
    Go,
    Java,
    CSharp,
    /// A grammar without rules of its own.
    Other,
}

fn lang(language: &str) -> Lang {
    match language {
        "rust" => Lang::Rust,
        "python" => Lang::Python,
        "javascript" | "typescript" | "tsx" => Lang::Script,
        "go" => Lang::Go,
        "java" => Lang::Java,
        "csharp" => Lang::CSharp,
        _ => Lang::Other,
    }
}

/// Whether every call that a file of this language writes is found.
pub fn finds_every_call(language: &str) -> bool {
    lang(language) != Lang::Other
}

/// Where an imported name comes from, as the file writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Path segments, such as `crate`, `money`, `rates`.
    Rust(Vec<String>),
    /// Leading dots and the module's segments.
    Python { level: usize, module: Vec<String> },
    /// A module specifier, such as `./rates`.
    Script(String),
}

/// What the file ties a written name to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tie {
    /// The declaration that starts on this line of the same file.
    Here(usize),
    /// `name` at the top level of another module.
    Module {
        origin: Origin,
        name: String,
    },
    /// A parameter, or an item of a standard library.
    Elsewhere,
    /// A member of a value whose type the file does not write.
    Member,
    Open,
}

/// One written condition, with the lines that hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenGuard {
    pub expression: String,
    pub negated: bool,
    pub start_line: usize,
    pub end_line: usize,
}

/// Every condition around one place, outermost first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WrittenGuards {
    pub guards: Vec<WrittenGuard>,
    /// False when one of them has a form that is not written out here.
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenUse {
    pub line: usize,
    pub kind: UseKind,
    pub written: String,
    pub tie: Tie,
    /// `format:field` of a key that the source writes or reads.
    pub field: Option<String>,
    pub guards: WrittenGuards,
}

/// An import (or re-export / local export alias) that brings `original` into
/// scope or exports it under a different name `alias`, with its resolved `tie`
/// (`Tie::Module` for module imports/re-exports, or `SourceFacts::plain` for a
/// local JS/TS `export { name as alias }` without a `from` source).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamedImport {
    pub line: usize,
    pub tie: Tie,
    pub original: String,
    pub alias: String,
}

/// A field, a constant or a variable, by the lines of its declaration.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Declaration {
    pub start_line: usize,
    pub end_line: usize,
    /// The type that a member belongs to.
    pub owner: Option<String>,
}

/// An assertion that looks for literal text in a source file which the same
/// file opens by a path that it writes completely.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextAssertion {
    pub line: usize,
    pub literal: String,
    /// How many directories above the file's own one the path starts.
    pub above: usize,
    /// The path from there, joined with `/`.
    pub file: String,
    pub guards: WrittenGuards,
}

/// What came of reading one text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed<R> {
    Facts(R),
    /// The language has no grammar here, so there is nothing to read.
    NoGrammar,
    /// A limit of the text or `stop` ended the work. Nothing is known of what
    /// the text holds.
    Cut,
}

impl<R> Parsed<R> {
    pub fn facts(self) -> Option<R> {
        match self {
            Self::Facts(found) => Some(found),
            Self::NoGrammar | Self::Cut => None,
        }
    }
}

/// Parse `text` and read it. Text that does not parse without errors may hide a
/// declaration, so nothing in it is tied.
pub fn read<R>(
    language: &str,
    text: &str,
    stop: &dyn Fn() -> bool,
    with: impl FnOnce(&SourceFacts<'_>) -> R,
) -> Parsed<R> {
    let lang = lang(language);
    let mut parser = Parser::new();
    let known =
        profile_id(language).is_some_and(|profile| parser.set_language(&profile.grammar).is_ok());
    if !known {
        return Parsed::NoGrammar;
    }
    if text.len() > MAX_TEXT || stop() {
        return Parsed::Cut;
    }
    let bytes = text.as_bytes();
    let mut halted = |_: &tree_sitter::ParseState| stop();
    let tree = parser.parse_with_options(
        &mut |at, _| bytes.get(at..).unwrap_or_default(),
        None,
        Some(ParseOptions::new().progress_callback(&mut halted)),
    );
    let Some(tree) = tree.filter(|_| !stop()) else {
        return Parsed::Cut;
    };
    let mut names: HashMap<&str, Vec<Node<'_>>> = HashMap::new();
    let mut literals = Vec::new();
    let mut comments = Vec::new();
    let mut calls = Vec::new();
    let mut modules = Vec::new();
    let mut cursor = tree.walk();
    let (mut count, mut depth) = (0usize, 0usize);
    'walk: loop {
        let node = cursor.node();
        count += 1;
        if count > MAX_NODES || depth > MAX_NODE_DEPTH || (count.is_multiple_of(4096) && stop()) {
            return Parsed::Cut;
        }
        let kind = node.kind();
        let mut inside = true;
        if kind.contains("comment") {
            comments.push(node);
            inside = false;
        } else if is_string(kind) {
            literals.push(node);
        } else if CALLS.contains(&kind) {
            calls.push(node);
        } else if kind == "mod_item" && node.child_by_field_name("body").is_some() {
            modules.push(node);
        }
        let written = &text[node.byte_range()];
        let name = match lang {
            Lang::Other => node.child_count() == 0 && names_one(written),
            _ => {
                node.child_count() == 0 && kind.ends_with("identifier")
                    || kind.starts_with("shorthand_property_identifier")
            }
        };
        if inside && name {
            names.entry(written).or_default().push(node);
        }
        if inside && cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'walk;
            }
            depth -= 1;
        }
    }
    let facts = SourceFacts {
        lang,
        text,
        names,
        literals,
        comments,
        calls,
        modules,
        whole: !tree.root_node().has_error(),
        declared: RefCell::default(),
        stop,
    };
    Parsed::Facts(with(&facts))
}

fn names_one(text: &str) -> bool {
    text.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// Whether a node of a grammar without rules of its own may be a condition.
fn conditional(kind: &str) -> bool {
    kind.split('_').any(|part| {
        part.starts_with("if")
            || matches!(
                part,
                "elif"
                    | "elsif"
                    | "elseif"
                    | "else"
                    | "unless"
                    | "case"
                    | "switch"
                    | "when"
                    | "while"
                    | "until"
                    | "match"
                    | "conditional"
                    | "ternary"
                    | "guard"
                    | "cond"
                    | "and"
                    | "or"
                    | "binary"
                    | "rescue"
                    | "catch"
            )
    })
}

/// Names that a language gives every file, unless the file declares its own.
fn built_in(lang: Lang, name: &str) -> bool {
    match lang {
        Lang::Rust => matches!(
            name,
            "Some"
                | "None"
                | "Ok"
                | "Err"
                | "Box"
                | "Vec"
                | "String"
                | "Option"
                | "Result"
                | "Default"
                | "From"
                | "Into"
                | "Iterator"
                | "drop"
                | "str"
                | "char"
                | "bool"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
                | "f32"
                | "f64"
        ),
        Lang::Python => matches!(
            name,
            "abs"
                | "all"
                | "any"
                | "bool"
                | "bytes"
                | "dict"
                | "enumerate"
                | "filter"
                | "float"
                | "format"
                | "frozenset"
                | "getattr"
                | "hasattr"
                | "hash"
                | "id"
                | "input"
                | "int"
                | "isinstance"
                | "issubclass"
                | "iter"
                | "len"
                | "list"
                | "map"
                | "max"
                | "min"
                | "next"
                | "object"
                | "open"
                | "ord"
                | "print"
                | "range"
                | "repr"
                | "reversed"
                | "round"
                | "set"
                | "setattr"
                | "sorted"
                | "str"
                | "sum"
                | "super"
                | "tuple"
                | "type"
                | "vars"
                | "zip"
                | "Exception"
                | "KeyError"
                | "RuntimeError"
                | "TypeError"
                | "ValueError"
        ),
        Lang::Script => matches!(
            name,
            "Array"
                | "BigInt"
                | "Boolean"
                | "Date"
                | "Error"
                | "JSON"
                | "Map"
                | "Math"
                | "Number"
                | "Object"
                | "Promise"
                | "Reflect"
                | "RegExp"
                | "Set"
                | "String"
                | "Symbol"
                | "WeakMap"
                | "clearInterval"
                | "clearTimeout"
                | "console"
                | "document"
                | "fetch"
                | "globalThis"
                | "parseFloat"
                | "parseInt"
                | "process"
                | "queueMicrotask"
                | "require"
                | "setInterval"
                | "setTimeout"
                | "window"
        ),
        Lang::Go => matches!(
            name,
            "append"
                | "cap"
                | "clear"
                | "close"
                | "copy"
                | "delete"
                | "error"
                | "len"
                | "make"
                | "max"
                | "min"
                | "new"
                | "panic"
                | "print"
                | "println"
                | "recover"
                | "string"
        ),
        Lang::Java | Lang::CSharp | Lang::Other => false,
    }
}

fn is_string(kind: &str) -> bool {
    matches!(
        kind,
        "string" | "string_literal" | "raw_string_literal" | "interpreted_string_literal"
    )
}

fn line_of(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

fn end_line_of(node: Node<'_>) -> usize {
    node.end_position().row + 1
}

fn mentions(text: &str, name: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '$')
        .any(|word| word == name)
}

fn has_field(parent: Node<'_>, field: &str, child: Node<'_>) -> bool {
    parent
        .children_by_field_name(field, &mut parent.walk())
        .any(|node| node == child)
}

fn up(node: Node<'_>) -> impl Iterator<Item = (Node<'_>, Node<'_>)> {
    std::iter::successors(node.parent().map(|parent| (node, parent)), |(_, parent)| {
        parent.parent().map(|next| (*parent, next))
    })
}

fn inside<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    up(node)
        .map(|(_, parent)| parent)
        .find(|parent| kinds.contains(&parent.kind()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sort {
    /// A function, a type or another named item.
    Item,
    Variable,
    Parameter,
    /// A field or a method of the type `owner`.
    Member,
    Import,
}

#[derive(Clone, Debug)]
struct Decl {
    sort: Sort,
    start_line: usize,
    end_line: usize,
    /// The bytes in which the plain name means this declaration.
    scope: (usize, usize),
    owner: Option<String>,
    /// The written or constructed type of a variable or a parameter.
    typed: Option<String>,
    writes_value: bool,
    /// The declaration of a type.
    is_type: bool,
    origin: Option<(Origin, String)>,
    name: (usize, usize),
}

/// One parsed file.
pub struct SourceFacts<'t> {
    lang: Lang,
    text: &'t str,
    names: HashMap<&'t str, Vec<Node<'t>>>,
    literals: Vec<Node<'t>>,
    comments: Vec<Node<'t>>,
    /// Every call and every macro, in file order.
    calls: Vec<Node<'t>>,
    /// The Rust modules with a body here, each after the one around it.
    modules: Vec<Node<'t>>,
    /// The text parsed without errors.
    whole: bool,
    declared: RefCell<HashMap<String, Rc<Vec<Decl>>>>,
    /// Asked inside every long scan. A scan that it ends is incomplete, so the
    /// caller asks it again before it uses the result.
    stop: &'t dyn Fn() -> bool,
}

const CALLS: &[&str] = &[
    "call_expression",
    "call",
    "invocation_expression",
    "new_expression",
    "method_invocation",
    "object_creation_expression",
    "macro_invocation",
];
/// A name with type arguments.
const GENERIC: &[&str] = &["generic_function", "generic_type", "generic_name"];
const FUNCTIONS: &[&str] = &[
    "function_item",
    "closure_expression",
    "function_definition",
    "lambda",
    "function_declaration",
    "generator_function_declaration",
    "function_expression",
    "function",
    "generator_function",
    "arrow_function",
    "method_definition",
    "method_declaration",
    "constructor_declaration",
    "func_literal",
    "lambda_expression",
    "local_function_statement",
    "anonymous_method_expression",
];
const TYPES: &[&str] = &[
    "impl_item",
    "trait_item",
    "struct_item",
    "enum_item",
    "union_item",
    "class_definition",
    "class_declaration",
    "class",
    "interface_declaration",
    "type_alias_declaration",
    "enum_declaration",
    "record_declaration",
    "struct_declaration",
    "type_spec",
];
const BLOCKS: &[&str] = &[
    "block",
    "statement_block",
    "function_body",
    "constructor_body",
];

impl<'t> SourceFacts<'t> {
    fn text(&self, node: Node<'_>) -> &'t str {
        &self.text[node.byte_range()]
    }

    fn root(&self) -> (usize, usize) {
        (0, self.text.len())
    }

    /// The name of the type that `node` lies in directly, not through a
    /// function.
    fn owner(&self, node: Node<'t>) -> Option<String> {
        for (_, parent) in up(node) {
            if TYPES.contains(&parent.kind()) {
                let name = parent
                    .child_by_field_name("type")
                    .filter(|_| parent.kind() == "impl_item")
                    .or_else(|| parent.child_by_field_name("name"))?;
                return Some(self.type_name(name));
            }
            if FUNCTIONS.contains(&parent.kind()) {
                return None;
            }
        }
        None
    }

    /// The type that `self` or `this` has at `node`.
    fn own_type(&self, node: Node<'t>) -> Option<String> {
        let parent = inside(node, TYPES)?;
        let name = parent
            .child_by_field_name("type")
            .filter(|_| parent.kind() == "impl_item")
            .or_else(|| parent.child_by_field_name("name"))?;
        Some(self.type_name(name))
    }

    /// A type as it is written, with its path and without its references and
    /// arguments. A type with a path is never the plain name of another one.
    fn type_name(&self, node: Node<'t>) -> String {
        let written = self.text(node);
        let plain = written
            .split(['<', '[', '(', '{'])
            .next()
            .unwrap_or(written);
        plain
            .rsplit([' ', '\n', '&', '*', '\''])
            .find(|part| !part.is_empty())
            .unwrap_or(plain)
            .trim_start_matches(':')
            .trim_end_matches('?')
            .to_owned()
    }

    fn scope_of(&self, node: Node<'t>, kinds: &[&[&str]]) -> (usize, usize) {
        up(node)
            .map(|(_, parent)| parent)
            .find(|parent| kinds.iter().any(|kinds| kinds.contains(&parent.kind())))
            .map_or_else(
                || self.root(),
                |found| (found.start_byte(), found.end_byte()),
            )
    }

    fn declared(&self, name: &str) -> Rc<Vec<Decl>> {
        if let Some(known) = self.declared.borrow().get(name) {
            return known.clone();
        }
        let mut found: Vec<Decl> = self
            .names
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|node| self.declaration(*node))
            .collect();
        if self.lang == Lang::Python {
            // A second assignment in one scope writes the same variable.
            let mut first: Vec<Decl> = Vec::new();
            for decl in found {
                let again = decl.sort == Sort::Variable || decl.sort == Sort::Member;
                if !(again
                    && first.iter().any(|known| {
                        known.sort == decl.sort
                            && known.scope == decl.scope
                            && known.owner == decl.owner
                    }))
                {
                    first.push(decl);
                }
            }
            found = first;
        }
        let found = Rc::new(found);
        self.declared
            .borrow_mut()
            .insert(name.to_owned(), found.clone());
        found
    }

    /// What `node` declares, when it is the name in a declaration.
    fn declaration(&self, node: Node<'t>) -> Option<Decl> {
        if self.lang == Lang::Other {
            return None;
        }
        let parent = node.parent()?;
        let decl = |sort, at: Node<'t>, scope| Decl {
            sort,
            start_line: line_of(at),
            end_line: end_line_of(at),
            scope,
            owner: None,
            typed: None,
            writes_value: false,
            is_type: false,
            origin: None,
            name: (node.start_byte(), node.end_byte()),
        };
        if let Some(import) = self.import(node) {
            let at = import.0;
            return Some(Decl {
                origin: Some((import.1, import.2)),
                ..decl(
                    Sort::Import,
                    at,
                    self.scope_of(at, &[BLOCKS, &["declaration_list"]]),
                )
            });
        }
        let named = has_field(parent, "name", node);
        let kind = parent.kind();
        let item = matches!(
            kind,
            "function_item"
                | "function_signature_item"
                | "struct_item"
                | "enum_item"
                | "union_item"
                | "trait_item"
                | "type_item"
                | "mod_item"
                | "const_item"
                | "static_item"
                | "macro_definition"
                | "function_definition"
                | "class_definition"
                | "function_declaration"
                | "generator_function_declaration"
                | "function_signature"
                | "class_declaration"
                | "interface_declaration"
                | "type_alias_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "struct_declaration"
                | "method_definition"
                | "method_declaration"
                | "constructor_declaration"
                | "local_function_statement"
                | "type_spec"
        );
        if named && item {
            let owner = self.owner(parent).or_else(|| self.receiver_type(parent));
            let value = matches!(kind, "const_item" | "static_item");
            return Some(Decl {
                sort: if owner.is_some() {
                    Sort::Member
                } else {
                    Sort::Item
                },
                owner,
                writes_value: value && parent.child_by_field_name("value").is_some(),
                is_type: TYPES.contains(&kind),
                ..decl(
                    Sort::Item,
                    parent,
                    self.scope_of(parent, &[BLOCKS, &["declaration_list"]]),
                )
            });
        }
        let field = matches!(
            kind,
            "field_declaration"
                | "enum_variant"
                | "property_signature"
                | "public_field_definition"
                | "field_definition"
                | "property_declaration"
        ) && (named || has_field(parent, "property", node));
        if field {
            return Some(Decl {
                owner: self.owner(parent),
                typed: parent
                    .child_by_field_name("type")
                    .map(|written| self.type_name(written)),
                writes_value: parent.child_by_field_name("value").is_some(),
                ..decl(Sort::Member, parent, (0, 0))
            });
        }
        if let Some(parameter) = self.parameter(node) {
            let function = inside(parameter, FUNCTIONS)?;
            return Some(Decl {
                typed: parameter
                    .child_by_field_name("type")
                    .map(|written| self.type_name(written)),
                ..decl(
                    Sort::Parameter,
                    parameter,
                    (function.start_byte(), function.end_byte()),
                )
            });
        }
        self.variable(node, decl)
    }

    /// Go writes the owner of a method as its receiver.
    fn receiver_type(&self, node: Node<'t>) -> Option<String> {
        let receiver = node.child_by_field_name("receiver")?;
        let parameter = receiver.named_child(0)?;
        Some(self.type_name(parameter.child_by_field_name("type")?))
    }

    fn parameter(&self, node: Node<'t>) -> Option<Node<'t>> {
        for (child, parent) in up(node) {
            match parent.kind() {
                "parameter"
                | "typed_parameter"
                | "default_parameter"
                | "typed_default_parameter"
                | "required_parameter"
                | "optional_parameter"
                | "formal_parameter"
                | "parameter_declaration" => {
                    let written = parent
                        .child_by_field_name("pattern")
                        .or_else(|| parent.child_by_field_name("name"));
                    let mine = match written {
                        Some(name) => name == child,
                        None => parent.named_child(0) == Some(child),
                    };
                    return mine.then_some(parent);
                }
                "parameters" | "closure_parameters" | "formal_parameters" | "lambda_parameters" => {
                    return Some(child);
                }
                "arrow_function" => return has_field(parent, "parameter", child).then_some(child),
                "identifier"
                | "tuple_pattern"
                | "list_splat_pattern"
                | "dictionary_splat_pattern"
                | "mut_pattern"
                | "ref_pattern"
                | "reference_pattern"
                | "rest_pattern"
                | "object_pattern"
                | "array_pattern"
                | "pair_pattern"
                | "tuple_struct_pattern"
                | "slice_pattern" => {}
                _ => return None,
            }
        }
        None
    }

    /// A variable, bound by a statement or by a pattern.
    fn variable(
        &self,
        node: Node<'t>,
        decl: impl Fn(Sort, Node<'t>, (usize, usize)) -> Decl,
    ) -> Option<Decl> {
        // Python names a member through `self`.
        if self.lang == Lang::Python
            && let Some(attribute) = node.parent().filter(|parent| parent.kind() == "attribute")
        {
            let assignment = attribute.parent()?;
            let own = attribute
                .child_by_field_name("object")
                .is_some_and(|object| self.text(object) == "self")
                && has_field(attribute, "attribute", node)
                && assignment.kind() == "assignment"
                && has_field(assignment, "left", attribute);
            return own.then(|| Decl {
                owner: self.own_type(node),
                writes_value: assignment.child_by_field_name("right").is_some(),
                ..decl(Sort::Member, assignment, (0, 0))
            });
        }
        let mut child = node;
        while let Some(parent) = child.parent() {
            let (pattern, value) = match parent.kind() {
                "let_declaration" => ("pattern", "value"),
                "assignment" if self.lang == Lang::Python => ("left", "right"),
                "variable_declarator" => ("name", "value"),
                "short_var_declaration" => ("left", "right"),
                "var_spec" | "const_spec" => ("name", "value"),
                "for_expression" => ("pattern", ""),
                "for_statement" if self.lang == Lang::Python => ("left", ""),
                "for_in_statement" | "for_in_clause" => ("left", ""),
                "enhanced_for_statement" => ("name", ""),
                "foreach_statement" => ("left", ""),
                "let_condition" => ("pattern", "value"),
                "match_arm" => ("pattern", ""),
                "catch_clause" => ("parameter", ""),
                "as_pattern" => ("alias", ""),
                "identifier"
                | "tuple_pattern"
                | "pattern_list"
                | "expression_list"
                | "mut_pattern"
                | "ref_pattern"
                | "reference_pattern"
                | "tuple_struct_pattern"
                | "struct_pattern"
                | "field_pattern"
                | "slice_pattern"
                | "captured_pattern"
                | "match_pattern"
                | "object_pattern"
                | "array_pattern"
                | "pair_pattern"
                | "rest_pattern"
                | "as_pattern_target" => {
                    // The left part of these is a name of something else.
                    let named = has_field(parent, "type", child)
                        || (parent.kind() == "field_pattern"
                            && has_field(parent, "name", child)
                            && parent.child_by_field_name("pattern").is_some())
                        || has_field(parent, "key", child);
                    if named {
                        return None;
                    }
                    child = parent;
                    continue;
                }
                _ => return None,
            };
            if !has_field(parent, pattern, child) {
                return None;
            }
            let written = parent.child_by_field_name(value).or_else(|| {
                // C# writes the value without a field.
                (self.lang == Lang::CSharp && parent.kind() == "variable_declarator")
                    .then(|| parent.named_child(1))
                    .flatten()
            });
            let functional = written.is_some_and(|value| {
                FUNCTIONS.contains(&value.kind()) || TYPES.contains(&value.kind())
            });
            let typed = parent
                .child_by_field_name("type")
                .map(|written| self.type_name(written))
                .or_else(|| self.constructed(written?));
            let at = match parent.parent() {
                // The statement of a Java, a C# or a script declaration.
                Some(statement)
                    if matches!(
                        statement.kind(),
                        "field_declaration" | "local_variable_declaration" | "variable_declaration"
                    ) =>
                {
                    statement
                }
                _ => parent,
            };
            if inside(parent, &["field_declaration"]).is_some() && self.lang != Lang::Go {
                return Some(Decl {
                    owner: self.owner(parent),
                    typed,
                    writes_value: written.is_some(),
                    ..decl(Sort::Member, at, (0, 0))
                });
            }
            let mut scope = match parent.kind() {
                "for_expression"
                | "for_in_statement"
                | "enhanced_for_statement"
                | "foreach_statement"
                | "match_arm"
                | "catch_clause" => (parent.start_byte(), parent.end_byte()),
                "let_condition" => {
                    let holder = inside(
                        parent,
                        &["if_expression", "while_expression", "match_arm", "block"],
                    )
                    .unwrap_or(parent);
                    (holder.start_byte(), holder.end_byte())
                }
                "for_in_clause" => {
                    let holder = parent.parent().unwrap_or(parent);
                    (holder.start_byte(), holder.end_byte())
                }
                _ if self.lang == Lang::Python => {
                    if self.owner(parent).is_some() {
                        return Some(Decl {
                            owner: self.owner(parent),
                            typed,
                            writes_value: written.is_some(),
                            ..decl(Sort::Member, at, (0, 0))
                        });
                    }
                    self.scope_of(parent, &[FUNCTIONS])
                }
                _ => self.scope_of(parent, &[BLOCKS, FUNCTIONS]),
            };
            if parent.kind() == "let_declaration" {
                // The value of a `let` still means the earlier name.
                scope.0 = parent.end_byte();
            }
            return Some(Decl {
                typed,
                writes_value: written.is_some() && !functional,
                ..decl(Sort::Variable, at, scope)
            });
        }
        None
    }

    /// The type that a value constructs by the syntax of the language:
    /// `Payout {…}`, `new Payout(…)` or, in Python, a call of a class of this
    /// file. Any other call may return anything.
    fn constructed(&self, value: Node<'t>) -> Option<String> {
        match value.kind() {
            "struct_expression" => Some(self.type_name(value.child_by_field_name("name")?)),
            "composite_literal" | "object_creation_expression" => {
                Some(self.type_name(value.child_by_field_name("type")?))
            }
            "new_expression" => Some(self.type_name(value.child_by_field_name("constructor")?)),
            "call" if self.lang == Lang::Python => {
                let function = value.child_by_field_name("function")?;
                let name = self.text(function);
                let class = self.names.get(name).into_iter().flatten().any(|node| {
                    node.parent().is_some_and(|parent| {
                        parent.kind() == "class_definition" && has_field(parent, "name", *node)
                    })
                });
                (function.kind() == "identifier" && class).then(|| name.to_owned())
            }
            _ => None,
        }
    }

    /// The statement that imports the name `node`, where it comes from and its
    /// name there.
    fn import(&self, node: Node<'t>) -> Option<(Node<'t>, Origin, String)> {
        let own = self.text(node).to_owned();
        match self.lang {
            Lang::Rust => {
                let statement = inside(node, &["use_declaration"])?;
                let parent = node.parent()?;
                let named = match parent.kind() {
                    "use_as_clause" => has_field(parent, "alias", node),
                    "scoped_identifier" => {
                        has_field(parent, "name", node)
                            && !matches!(
                                parent.parent()?.kind(),
                                "scoped_identifier"
                                    | "scoped_use_list"
                                    | "use_as_clause"
                                    | "use_wildcard"
                            )
                    }
                    "use_list" | "use_declaration" => true,
                    _ => false,
                };
                if !named {
                    return None;
                }
                let (mut segments, first) = if parent.kind() == "use_as_clause" {
                    let path = parent.child_by_field_name("path")?;
                    (self.segments(path), parent)
                } else if parent.kind() == "scoped_identifier" {
                    (self.segments(parent), parent)
                } else {
                    (vec![own.clone()], node)
                };
                for (_, holder) in up(first) {
                    if holder.kind() == "scoped_use_list"
                        && let Some(path) = holder.child_by_field_name("path")
                    {
                        let mut outer = self.segments(path);
                        outer.append(&mut segments);
                        segments = outer;
                    }
                }
                let name = segments.pop()?;
                let segments = self.path_from_top(segments, node.start_byte());
                Some((statement, Origin::Rust(segments), name))
            }
            Lang::Python => {
                let statement = inside(node, &["import_from_statement", "import_statement"])?;
                let parent = node.parent()?;
                let grand = parent.parent()?;
                let aliased = parent.kind() == "aliased_import" && has_field(parent, "alias", node);
                let plain = parent.kind() == "dotted_name"
                    && parent.named_child_count() == 1
                    && (has_field(statement, "name", parent))
                    && grand == statement;
                if !aliased && !plain {
                    return None;
                }
                let written = if aliased {
                    parent.child_by_field_name("name")?
                } else {
                    parent
                };
                let mut segments = self.segments(written);
                if statement.kind() == "import_statement" {
                    // The name stands for the module itself.
                    return Some((
                        statement,
                        Origin::Python {
                            level: 0,
                            module: segments,
                        },
                        String::new(),
                    ));
                }
                let from = self.text(statement.child_by_field_name("module_name")?);
                let level = from.bytes().take_while(|byte| *byte == b'.').count();
                Some((
                    statement,
                    Origin::Python {
                        level,
                        module: from[level..]
                            .split('.')
                            .filter(|part| !part.is_empty())
                            .map(|part| part.trim().to_owned())
                            .collect(),
                    },
                    segments.pop()?,
                ))
            }
            Lang::Script => {
                let statement = inside(node, &["import_statement"])?;
                let specifier = self.literal(statement.child_by_field_name("source")?);
                let parent = node.parent()?;
                let name = match parent.kind() {
                    "import_specifier" => {
                        let name = parent.child_by_field_name("name")?;
                        let alias = parent.child_by_field_name("alias");
                        if alias.is_some_and(|alias| alias != node) {
                            return None;
                        }
                        self.text(name).to_owned()
                    }
                    "namespace_import" => String::new(),
                    "import_clause" => "default".to_owned(),
                    _ => return None,
                };
                Some((statement, Origin::Script(specifier), name))
            }
            Lang::Go | Lang::Java | Lang::CSharp | Lang::Other => None,
        }
    }

    fn segments(&self, node: Node<'t>) -> Vec<String> {
        self.text(node)
            .split(['.', ':'])
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// The content of a string literal, without its quotes or its prefix.
    fn literal(&self, node: Node<'t>) -> String {
        let written = self.text(node);
        let start = written.find(['"', '\'', '`']).unwrap_or(0);
        written[start..]
            .trim_start_matches(['"', '\'', '`'])
            .trim_end_matches(['"', '\'', '`', '#'])
            .to_owned()
    }

    /// Imports (and JS/TS re-exports and local export aliases) in this file
    /// that name `name` under a different alias. Refuses only an individual
    /// import or export statement that has a syntax error (`statement.has_error()`),
    /// not an unrelated syntax error elsewhere in the file.
    ///
    /// Covers Python (`from mod import name as alias`), JS/TS/TSX
    /// (`import { name as alias } from "..."`,
    /// `export { name as alias } from "..."`, and local
    /// `export { name as alias }`), and Rust (`use path::name as alias;` and
    /// `use path::{name as alias};`). Module aliases (`import lib as l`),
    /// normal imports, local renames, comments, and strings are ignored.
    pub fn renamed_imports(&self, name: &str) -> Vec<RenamedImport> {
        let mut found = Vec::new();
        for node in self.names.get(name).into_iter().flatten() {
            if let Some(item) = self.renamed_import(*node, name) {
                found.push(item);
            }
        }
        found.sort_by_key(|item| item.line);
        found
    }

    fn renamed_import(&self, node: Node<'t>, name: &str) -> Option<RenamedImport> {
        match self.lang {
            Lang::Python => {
                let statement = inside(node, &["import_from_statement"])?;
                if statement.has_error() {
                    return None;
                }
                let parent = node.parent()?;
                if parent.kind() != "dotted_name" || parent.named_child_count() != 1 {
                    return None;
                }
                let aliased = parent.parent()?;
                if aliased.kind() != "aliased_import" || !has_field(aliased, "name", parent) {
                    return None;
                }
                let alias = self.text(aliased.child_by_field_name("alias")?).trim();
                if alias.is_empty() || alias == name {
                    return None;
                }
                let from = self.text(statement.child_by_field_name("module_name")?);
                let level = from.bytes().take_while(|byte| *byte == b'.').count();
                Some(RenamedImport {
                    line: line_of(node),
                    tie: Tie::Module {
                        origin: Origin::Python {
                            level,
                            module: from[level..]
                                .split('.')
                                .filter(|part| !part.is_empty())
                                .map(|part| part.trim().to_owned())
                                .collect(),
                        },
                        name: name.to_owned(),
                    },
                    original: name.to_owned(),
                    alias: alias.to_owned(),
                })
            }
            Lang::Script => {
                let parent = node.parent()?;
                let tie = match parent.kind() {
                    "import_specifier" => {
                        let statement = inside(parent, &["import_statement"])?;
                        if statement.has_error() {
                            return None;
                        }
                        Tie::Module {
                            origin: Origin::Script(
                                self.literal(statement.child_by_field_name("source")?),
                            ),
                            name: name.to_owned(),
                        }
                    }
                    "export_specifier" => {
                        let statement = inside(parent, &["export_statement"])?;
                        if statement.has_error() {
                            return None;
                        }
                        match statement.child_by_field_name("source") {
                            Some(src) => Tie::Module {
                                origin: Origin::Script(self.literal(src)),
                                name: name.to_owned(),
                            },
                            None => self.plain(node, name),
                        }
                    }
                    _ => return None,
                };
                if !has_field(parent, "name", node) {
                    return None;
                }
                let alias = self.text(parent.child_by_field_name("alias")?).trim();
                if alias.is_empty() || alias == name {
                    return None;
                }
                Some(RenamedImport {
                    line: line_of(node),
                    tie,
                    original: name.to_owned(),
                    alias: alias.to_owned(),
                })
            }
            Lang::Rust => {
                let statement = inside(node, &["use_declaration"])?;
                if statement.has_error() {
                    return None;
                }
                let parent = node.parent()?;
                let (as_clause, mut segments) =
                    if parent.kind() == "use_as_clause" && has_field(parent, "path", node) {
                        (parent, vec![self.text(node).to_owned()])
                    } else if parent.kind() == "scoped_identifier"
                        && has_field(parent, "name", node)
                        && let Some(grand) = parent.parent()
                        && grand.kind() == "use_as_clause"
                        && has_field(grand, "path", parent)
                    {
                        (grand, self.segments(parent))
                    } else {
                        return None;
                    };
                let alias = self.text(as_clause.child_by_field_name("alias")?).trim();
                if alias.is_empty() || alias == name || alias == "_" {
                    return None;
                }
                for (_, holder) in up(as_clause) {
                    if holder.kind() == "scoped_use_list"
                        && let Some(path) = holder.child_by_field_name("path")
                    {
                        let mut outer = self.segments(path);
                        outer.append(&mut segments);
                        segments = outer;
                    }
                }
                let original = segments.pop()?;
                if original != name {
                    return None;
                }
                let segments = self.path_from_top(segments, node.start_byte());
                Some(RenamedImport {
                    line: line_of(node),
                    tie: Tie::Module {
                        origin: Origin::Rust(segments),
                        name: original.clone(),
                    },
                    original,
                    alias: alias.to_owned(),
                })
            }
            Lang::Go | Lang::Java | Lang::CSharp | Lang::Other => None,
        }
    }

    /// The modules that this script loads with `require("…")`: the line of
    /// each call and the module as written, in file order.
    ///
    /// A call counts when `require` is the plain name of the function, the
    /// file declares no `require` of its own, and the one argument is a string
    /// without a placeholder. A name computed at run time names no module
    /// here. Other languages give nothing.
    pub fn requires(&self) -> Vec<(usize, String)> {
        if self.lang != Lang::Script || !self.declared("require").is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(usize, String)> = self
            .names
            .get("require")
            .into_iter()
            .flatten()
            .filter_map(|node| {
                let call = node.parent().filter(|call| {
                    call.kind() == "call_expression" && has_field(*call, "function", *node)
                })?;
                let arguments = call.child_by_field_name("arguments")?;
                if call.has_error() || arguments.named_child_count() != 1 {
                    return None;
                }
                let module = arguments.named_child(0)?;
                let plain = match module.kind() {
                    "string" => true,
                    "template_string" => module
                        .named_children(&mut module.walk())
                        .all(|part| part.kind() != "template_substitution"),
                    _ => false,
                };
                plain.then(|| (line_of(*node), self.literal(module)))
            })
            .collect();
        found.sort();
        found
    }

    /// The fields, constants and variables that declare `name`, in file order.
    pub fn declarations(&self, name: &str) -> Vec<Declaration> {
        let mut found: Vec<Declaration> = self
            .declared(name)
            .iter()
            .filter(|decl| match decl.sort {
                Sort::Variable => true,
                Sort::Member => decl.scope == (0, 0),
                Sort::Item | Sort::Parameter | Sort::Import => false,
            })
            .map(|decl| Declaration {
                start_line: decl.start_line,
                end_line: decl.end_line,
                owner: decl.owner.clone(),
            })
            .collect();
        found.sort();
        found.dedup();
        found
    }

    /// Every use of `name`, in file order: in code, as the key of a value, and
    /// in comments and other text. Each one is worked out only when `each` asks
    /// for it.
    pub fn uses(&self, name: &str, each: &mut dyn FnMut(WrittenUse) -> ControlFlow<()>) {
        enum Spot {
            Name,
            Key,
            Text,
        }
        let mut found: Vec<(usize, usize, Spot, Node<'t>)> = Vec::new();
        for node in self.names.get(name).into_iter().flatten() {
            found.push((line_of(*node), node.start_byte(), Spot::Name, *node));
        }
        for (seen, node) in self.literals.iter().enumerate() {
            if self.halted(seen) {
                return;
            }
            if self.literal(*node) == name {
                found.push((line_of(*node), node.start_byte(), Spot::Key, *node));
            } else if mentions(self.text(*node), name) {
                found.push((line_of(*node), node.start_byte(), Spot::Text, *node));
            }
        }
        for (seen, node) in self.comments.iter().enumerate() {
            if self.halted(seen) {
                return;
            }
            for (offset, line) in self.text(*node).lines().enumerate() {
                if mentions(line, name) {
                    let line = line_of(*node) + offset;
                    found.push((line, node.start_byte(), Spot::Text, *node));
                }
            }
        }
        found.sort_by_key(|(line, at, ..)| (*line, *at));
        for (line, _, spot, node) in found {
            let used = match spot {
                Spot::Name => self.uses_at(node),
                Spot::Key => vec![self.key(node, name)],
                Spot::Text => vec![self.mention(node, line, name)],
            };
            for used in used {
                if each(self.proven(used)).is_break() {
                    return;
                }
            }
        }
    }

    /// Whether to end a scan at its `seen`th step.
    fn halted(&self, seen: usize) -> bool {
        seen.is_multiple_of(STOP_EVERY) && (self.stop)()
    }

    /// What the file ties, unless a part of it could not be parsed.
    fn proven(&self, used: WrittenUse) -> WrittenUse {
        if self.whole {
            used
        } else {
            WrittenUse {
                tie: Tie::Open,
                ..used
            }
        }
    }

    fn mention(&self, node: Node<'t>, line: usize, name: &str) -> WrittenUse {
        WrittenUse {
            line,
            kind: UseKind::Mention,
            written: name.to_owned(),
            tie: Tie::Open,
            field: None,
            guards: self.guards(node),
        }
    }

    /// The call sites that start on lines `start` to `end`, in file order. Of
    /// the calls whose callee has no name that this module reads, the first one
    /// stands for all: it is written as its callee and tied to nothing.
    pub fn calls(
        &self,
        start: usize,
        end: usize,
        each: &mut dyn FnMut(WrittenUse) -> ControlFlow<()>,
    ) {
        let mut found: Vec<(Node<'t>, Option<String>)> = Vec::new();
        if self.lang == Lang::Other {
            for (seen, node) in self.names.values().flatten().enumerate() {
                if self.halted(seen) {
                    return;
                }
                if (start..=end).contains(&line_of(*node)) && self.is_callee(*node) {
                    found.push((*node, None));
                }
            }
        }
        let first = self.calls.partition_point(|call| line_of(*call) < start);
        for (seen, call) in self.calls[first..].iter().enumerate() {
            if self.lang == Lang::Other || line_of(*call) > end {
                break;
            }
            if self.halted(seen) {
                return;
            }
            if call.kind() == "macro_invocation" {
                let name = self.macro_name(*call);
                if self.evaluates(name) {
                    self.called_in_macro(*call, &mut found);
                } else {
                    found.push((*call, Some(format!("{name}!"))));
                }
                continue;
            }
            match self.callee(*call) {
                Some(Ok(name)) => found.push((name, None)),
                Some(Err(callee)) => found.push((*call, Some(self.opening(callee)))),
                None => {}
            }
        }
        found.sort_by_key(|(node, _)| node.start_byte());
        let mut unnamed = false;
        for (node, opaque) in found {
            let called = match opaque {
                Some(_) if unnamed => continue,
                Some(written) => {
                    unnamed = true;
                    vec![WrittenUse {
                        written,
                        ..self.mention(node, line_of(node), "")
                    }]
                }
                None => self.uses_at(node),
            };
            for mut used in called {
                used.kind = UseKind::Call;
                if each(self.proven(used)).is_break() {
                    return;
                }
            }
        }
    }

    /// The name that a call names its callee by, or the callee as it stands.
    /// Nothing for a function that is written there and called at once: its
    /// body is read with the lines around it.
    fn callee(&self, call: Node<'t>) -> Option<std::result::Result<Node<'t>, Node<'t>>> {
        let written = ["function", "constructor", "name", "type"]
            .iter()
            .find_map(|field| call.child_by_field_name(field))
            .unwrap_or(call);
        let mut at = written;
        loop {
            if FUNCTIONS.contains(&at.kind()) {
                return None;
            }
            let within = match at.kind() {
                "parenthesized_expression" => at.named_child(0),
                kind if GENERIC.contains(&kind) => at
                    .child_by_field_name("function")
                    .or_else(|| at.named_child(0)),
                _ => ["name", "field", "attribute", "property"]
                    .iter()
                    .find_map(|field| at.child_by_field_name(field)),
            };
            match within {
                Some(within) => at = within,
                None => break,
            }
        }
        let named = at.child_count() == 0 && at.kind().ends_with("identifier");
        Some(if named && self.is_callee(at) {
            Ok(at)
        } else {
            Err(written)
        })
    }

    /// The calls among the tokens of a macro that evaluates its arguments.
    fn called_in_macro(&self, call: Node<'t>, found: &mut Vec<(Node<'t>, Option<String>)>) {
        let is_tokens = |node: &Node<'t>| node.kind() == "token_tree";
        let mut pending: Vec<Node<'t>> = call
            .children(&mut call.walk())
            .filter(|child| is_tokens(child))
            .collect();
        while let Some(tokens) = pending.pop() {
            for token in tokens.children(&mut tokens.walk()) {
                let before = token.prev_sibling();
                let next = token.next_sibling();
                if is_tokens(&token) {
                    pending.push(token);
                    // `values[0](…)` or `convert::<T>(…)`.
                    if let Some(before) = before.filter(|before| {
                        self.text(token).starts_with('(')
                            && (is_tokens(before) || self.text(*before) == ">")
                    }) {
                        found.push((token, Some(self.opening(before))));
                    }
                } else if token.kind().ends_with("identifier") {
                    let invoked = next.filter(|next| self.text(*next) == "!");
                    if invoked
                        .and_then(|next| next.next_sibling())
                        .is_some_and(|tokens| is_tokens(&tokens))
                    {
                        if !self.evaluates(self.text(token)) {
                            found.push((token, Some(format!("{}!", self.text(token)))));
                        }
                    } else if self.is_callee(token) {
                        found.push((token, None));
                    }
                }
            }
        }
    }

    /// The start of a text on one line.
    fn opening(&self, node: Node<'t>) -> String {
        let words: Vec<&str> = self.text(node).split_whitespace().collect();
        let line = words.join(" ");
        match line.char_indices().nth(MAX_CALLEE) {
            Some((at, _)) => format!("{}\u{2026}", &line[..at]),
            None => line,
        }
    }

    /// The name of an invoked macro, without the path of a known crate.
    fn macro_name(&self, call: Node<'t>) -> &'t str {
        let written = call
            .child_by_field_name("macro")
            .map_or("", |name| self.text(name));
        match written.split_once("::") {
            Some((from, name)) if MACRO_CRATES.contains(&from) => name,
            _ => written,
        }
    }

    /// Whether a macro reads its arguments as they are written.
    fn evaluates(&self, name: &str) -> bool {
        READING_MACROS.contains(&name) && !self.redefines(name)
    }

    /// Whether the file gives a known name a meaning of its own.
    fn redefines(&self, name: &str) -> bool {
        self.declared(name).iter().any(|decl| match &decl.origin {
            Some((Origin::Rust(from), _)) => from
                .first()
                .is_none_or(|first| !MACRO_CRATES.contains(&first.as_str())),
            Some((Origin::Script(_) | Origin::Python { .. }, _)) | None => true,
        })
    }

    /// Whether a name of the closed assertion table can have its known meaning
    /// here: the file does not declare it, and an import of it names what a
    /// module of `imported` calls it.
    fn stands_for(&self, name: &str, imported: &[Provider]) -> bool {
        let provides = |from: &str, member: &str| {
            imported.iter().any(|(module, members)| {
                *module == from
                    && if members.is_empty() {
                        member == name
                    } else {
                        members.contains(&member)
                    }
            })
        };
        self.declared(name).iter().all(|decl| match &decl.origin {
            Some((Origin::Rust(from), member)) => {
                from.first().is_some_and(|first| provides(first, member))
            }
            Some((Origin::Script(from), member)) => provides(from, member),
            Some((Origin::Python { .. }, _)) | None => false,
        }) && self
            .written_import(name)
            .is_none_or(|from| imported.iter().any(|(module, _)| from.starts_with(module)))
    }

    /// The path that a Java or a C# file imports `name` by. Those imports tie
    /// nothing else here, so they are not declarations.
    fn written_import(&self, name: &str) -> Option<&'t str> {
        self.names.get(name)?.iter().find_map(|node| {
            let own = match self.lang {
                Lang::Java => inside(*node, &["import_declaration"])
                    .and_then(|import| import.named_child(0))
                    .filter(|path| path.end_byte() == node.end_byte()),
                // `using Assert = Own.Assert;`
                Lang::CSharp => inside(*node, &["using_directive"])
                    .filter(|using| has_field(*using, "name", *node)),
                _ => None,
            };
            own.map(|path| self.text(path))
        })
    }

    /// The whole name that `node` ends: a path, a member of a value, or the
    /// name alone.
    fn expression(&self, node: Node<'t>) -> Node<'t> {
        match node.parent() {
            Some(parent)
                if matches!(
                    parent.kind(),
                    "scoped_identifier"
                        | "scoped_type_identifier"
                        | "field_expression"
                        | "attribute"
                        | "member_expression"
                        | "selector_expression"
                        | "qualified_type"
                        | "field_access"
                        | "member_access_expression"
                ) && ["name", "field", "attribute", "property"]
                    .iter()
                    .any(|field| has_field(parent, field, node)) =>
            {
                parent
            }
            _ => node,
        }
    }

    fn is_callee(&self, node: Node<'t>) -> bool {
        if node
            .parent()
            .is_some_and(|parent| parent.kind() == "token_tree")
        {
            // The arguments of a macro are tokens: a call is a name before a
            // parenthesis.
            let called = node.next_sibling().is_some_and(|next| {
                next.kind() == "token_tree" && self.text(next).starts_with('(')
            });
            return called && !self.follows(node, "fn");
        }
        let expression = self.expression(node);
        let Some(mut parent) = expression.parent() else {
            return false;
        };
        let mut child = expression;
        if GENERIC.contains(&parent.kind()) {
            child = parent;
            let Some(next) = parent.parent() else {
                return false;
            };
            parent = next;
        }
        match parent.kind() {
            kind if self.lang == Lang::Other => {
                kind.contains("call")
                    && !kind.contains("arguments")
                    && ["function", "method", "name"]
                        .iter()
                        .any(|field| has_field(parent, field, child))
            }
            "call_expression" | "call" | "invocation_expression" => {
                has_field(parent, "function", child)
            }
            "new_expression" => has_field(parent, "constructor", child),
            "method_invocation" => has_field(parent, "name", child),
            "object_creation_expression" => has_field(parent, "type", child),
            _ => false,
        }
    }

    /// Whether the token directly before `node` in a macro is `token`.
    fn follows(&self, node: Node<'t>, token: &str) -> bool {
        node.prev_sibling()
            .is_some_and(|before| self.text(before) == token)
    }

    fn uses_at(&self, node: Node<'t>) -> Vec<WrittenUse> {
        let name = self.text(node);
        let used = |kind, tie, field| WrittenUse {
            line: line_of(node),
            kind,
            written: self.written(node),
            tie,
            field,
            guards: self.guards(node),
        };
        let own = self
            .declared(name)
            .iter()
            .find(|decl| decl.name == (node.start_byte(), node.end_byte()))
            .cloned();
        if let Some(decl) = own {
            return match decl.sort {
                Sort::Import => vec![used(UseKind::Import, self.imported(&decl), None)],
                _ if decl.writes_value => {
                    vec![used(UseKind::Assignment, self.here(&decl, name), None)]
                }
                _ => Vec::new(),
            };
        }
        if self.names_something_else(node) {
            return Vec::new();
        }
        let parent = node.parent();
        // `T { name }` writes the field and reads the variable.
        if let Some(parent) = parent
            && matches!(parent.kind(), "shorthand_field_initializer")
        {
            let (tie, field) = self.literal_field(parent, name);
            return vec![
                used(UseKind::Assignment, tie, field),
                used(UseKind::Read, self.plain(node, name), None),
            ];
        }
        if node.kind() == "shorthand_property_identifier" {
            return vec![
                used(UseKind::Assignment, Tie::Open, self.written_key(node, name)),
                used(UseKind::Read, self.plain(node, name), None),
            ];
        }
        if let Some(parent) = parent {
            let key = (parent.kind() == "field_initializer" && has_field(parent, "field", node))
                || (parent.kind() == "field_initializer" && has_field(parent, "name", node));
            if key {
                let (tie, field) = self.literal_field(parent, name);
                return vec![used(UseKind::Assignment, tie, field)];
            }
            if parent.kind() == "pair" && has_field(parent, "key", node) {
                let field = self.written_key(parent, name);
                return vec![used(UseKind::Assignment, Tie::Open, field)];
            }
            if parent.kind() == "keyword_argument" && has_field(parent, "name", node) {
                return vec![used(UseKind::Assignment, Tie::Open, None)];
            }
        }
        let Some(kind) = self.role(node) else {
            return Vec::new();
        };
        // What an unknown macro does with its tokens is not known.
        let tie = if self.in_unknown_macro(node) {
            Tie::Open
        } else {
            self.tie(node, name)
        };
        vec![used(kind, tie, None)]
    }

    /// Names that are neither a use nor a declaration: a label, or the type
    /// that an `impl` block belongs to.
    fn names_something_else(&self, node: Node<'t>) -> bool {
        node.parent().is_some_and(|parent| {
            matches!(
                parent.kind(),
                "label" | "labeled_statement" | "lifetime" | "loop_label"
            ) || (parent.kind() == "impl_item" && has_field(parent, "type", node))
        })
    }

    /// The name with its path. The receiver of a member is not part of it.
    fn written(&self, node: Node<'t>) -> String {
        let name = self.text(node);
        let path = self.expression(node);
        match path.kind() {
            "scoped_identifier" | "scoped_type_identifier" | "qualified_type" => {
                self.text(path).split_whitespace().collect()
            }
            _ => name.to_owned(),
        }
    }

    fn in_unknown_macro(&self, node: Node<'t>) -> bool {
        inside(node, &["token_tree"])
            .and_then(|tokens| inside(tokens, &["macro_invocation", "macro_definition"]))
            .is_some_and(|call| {
                call.kind() == "macro_definition" || !self.evaluates(self.macro_name(call))
            })
    }

    fn role(&self, node: Node<'t>) -> Option<UseKind> {
        let mut child = self.expression(node);
        if self.in_unknown_macro(node) {
            return Some(UseKind::Mention);
        }
        if self.lang == Lang::Other && !self.is_callee(node) {
            return Some(UseKind::Mention);
        }
        if self.is_callee(node) {
            return Some(if self.asserted(node) {
                UseKind::Assertion
            } else {
                UseKind::Call
            });
        }
        if inside(
            node,
            &[
                "use_declaration",
                "import_statement",
                "import_from_statement",
            ],
        )
        .is_some()
        {
            return None;
        }
        if self.asserted(node) {
            return Some(UseKind::Assertion);
        }
        if inside(node, &["token_tree"]).is_some() {
            // The arguments of a macro are not parsed.
            return Some(UseKind::Read);
        }
        while let Some(parent) = child.parent() {
            let left = match parent.kind() {
                "assignment_expression"
                | "compound_assignment_expr"
                | "assignment"
                | "augmented_assignment"
                | "augmented_assignment_expression"
                | "assignment_statement" => has_field(parent, "left", child),
                "update_expression"
                | "inc_statement"
                | "dec_statement"
                | "postfix_unary_expression"
                | "prefix_unary_expression"
                    if self.text(parent).contains("++") || self.text(parent).contains("--") =>
                {
                    true
                }
                "expression_list" | "tuple_pattern" | "pattern_list" => {
                    child = parent;
                    continue;
                }
                _ => false,
            };
            return Some(if left {
                UseKind::Assignment
            } else {
                UseKind::Read
            });
        }
        Some(UseKind::Read)
    }

    /// Whether `node` lies in the asserted expression of a known assertion form.
    fn asserted(&self, node: Node<'t>) -> bool {
        for (child, parent) in up(node) {
            match parent.kind() {
                // The second part of a Python assertion is its message.
                "assert_statement" => return parent.named_child(0) == Some(child),
                "macro_invocation" => {
                    let place = child
                        .children(&mut child.walk())
                        .take_while(|token| token.end_byte() <= node.start_byte())
                        .filter(|token| self.text(*token) == ",")
                        .count();
                    return self.compares("", self.macro_name(parent), place);
                }
                "call_expression" | "call" | "invocation_expression" | "method_invocation"
                    if has_field(parent, "arguments", child) =>
                {
                    let place = child
                        .named_children(&mut child.walk())
                        .filter(|part| !part.kind().contains("comment"))
                        .position(|part| {
                            part.kind() != "keyword_argument"
                                && part.start_byte() <= node.start_byte()
                                && node.end_byte() <= part.end_byte()
                        });
                    if place.is_some_and(|place| self.asserts(parent, place)) {
                        return true;
                    }
                }
                kind if FUNCTIONS.contains(&kind) || BLOCKS.contains(&kind) => return false,
                _ => {}
            }
        }
        false
    }

    /// Whether the assertion `on.name` looks at its argument `place`.
    fn compares(&self, on: &str, name: &str, place: usize) -> bool {
        let provided = |module: &str| {
            let from = format!("{module}/{on}");
            self.literals.iter().any(|literal| {
                self.literal(*literal) == from && inside(*literal, &["import_spec"]).is_some()
            })
        };
        ASSERTIONS.iter().any(|forms| {
            let one = forms.one.contains(&name);
            forms.languages.iter().any(|known| lang(known) == self.lang)
                && if on.is_empty() {
                    forms.plain
                } else {
                    forms.on.contains(&on)
                }
                && (one || forms.two.contains(&name))
                && (forms.skip..forms.skip + 2 - usize::from(one)).contains(&place)
                && self.stands_for(
                    if matches!(on, "" | "self") { name } else { on },
                    forms.imported,
                )
                && forms.module.is_none_or(provided)
        })
    }

    /// Whether a call is a known assertion that looks at its argument `place`.
    fn asserts(&self, call: Node<'t>, place: usize) -> bool {
        let (on, name) = self.called(call);
        if self.compares(on.map_or("", |on| self.text(on)), name, place) {
            return true;
        }
        if self.lang != Lang::Script || !self.stands_for("expect", EXPECT_MODULES) {
            return false;
        }
        // `expect(value).not.toBe(other)` looks at both.
        let expects = |call: Node<'t>| self.called(call) == (None, "expect");
        if expects(call) {
            let mut at = call;
            while let Some(parent) = at.parent().filter(|parent| {
                parent.kind() == "member_expression" && has_field(*parent, "object", at)
            }) {
                at = parent;
            }
            return at.parent().is_some_and(|outer| {
                at != call
                    && has_field(outer, "function", at)
                    && EXPECTATIONS.contains(&self.called(outer).1)
            });
        }
        let mut at = on;
        while let Some(member) = at.filter(|node| node.kind() == "member_expression") {
            at = member.child_by_field_name("object");
        }
        EXPECTATIONS.contains(&name) && at.is_some_and(expects)
    }

    /// The value that a call is made on, and the plain name of what is called.
    fn called(&self, call: Node<'t>) -> (Option<Node<'t>>, &'t str) {
        let Some(function) = call
            .child_by_field_name("function")
            .or_else(|| call.child_by_field_name("name"))
        else {
            return (None, "");
        };
        let on = ["object", "operand", "expression", "value"]
            .iter()
            .find_map(|field| function.child_by_field_name(field))
            .or_else(|| call.child_by_field_name("object"));
        let name = ["attribute", "property", "field", "name"]
            .iter()
            .find_map(|field| function.child_by_field_name(field))
            .unwrap_or(function);
        (on, self.text(name))
    }

    /// The string literal `name` as a key, or as other text.
    fn key(&self, node: Node<'t>, name: &str) -> WrittenUse {
        let mention = self.mention(node, line_of(node), name);
        let Some(parent) = node.parent() else {
            return mention;
        };
        let keyed = |kind, holder: Node<'t>, field| WrittenUse {
            kind: if self.asserted(holder) {
                UseKind::Assertion
            } else {
                kind
            },
            field,
            ..mention.clone()
        };
        let read = |object: Node<'t>| {
            self.record(object, 0)
                .map(|format| format!("{format}:{name}"))
        };
        match parent.kind() {
            "pair" if has_field(parent, "key", node) => {
                let field = self.written_key(parent, name);
                keyed(UseKind::Assignment, parent, field)
            }
            "subscript" | "subscript_expression" | "index_expression" => {
                let object = parent
                    .child_by_field_name("value")
                    .or_else(|| parent.child_by_field_name("object"))
                    .or_else(|| parent.child_by_field_name("operand"))
                    .or_else(|| parent.named_child(0));
                let Some(object) = object.filter(|object| *object != node) else {
                    return mention;
                };
                let written = parent.parent().is_some_and(|holder| {
                    matches!(
                        holder.kind(),
                        "assignment"
                            | "assignment_expression"
                            | "assignment_statement"
                            | "augmented_assignment"
                    ) && has_field(holder, "left", parent)
                });
                if written {
                    keyed(UseKind::Assignment, parent, None)
                } else {
                    keyed(UseKind::Read, parent, read(object))
                }
            }
            "argument_list" if parent.named_child(0) == Some(node) => {
                match parent.parent().map(|call| self.called(call)) {
                    Some((Some(object), "get" | "pop")) if self.lang == Lang::Python => {
                        keyed(UseKind::Read, parent, read(object))
                    }
                    _ => mention,
                }
            }
            _ => mention,
        }
    }

    /// The value of the one assignment of a variable, or what a loop takes it
    /// from. `true` stands for the loop.
    fn value_of(&self, name: Node<'t>) -> Option<(Node<'t>, bool)> {
        let written = self.text(name);
        let decl = self.visible(written, name.start_byte())?;
        if name.child_count() != 0 || decl.sort != Sort::Variable {
            return None;
        }
        let mut found = None;
        for node in self.names.get(written)? {
            let Some(parent) = node.parent() else {
                continue;
            };
            let on = |field: &str| has_field(parent, field, *node);
            let value = match parent.kind() {
                "assignment" | "assignment_expression" | "augmented_assignment" if on("left") => {
                    (parent.child_by_field_name("right")?, false)
                }
                "variable_declarator" if on("name") => {
                    (parent.child_by_field_name("value")?, false)
                }
                "for_statement" | "for_in_clause" | "for_in_statement" if on("left") => {
                    (parent.child_by_field_name("right")?, true)
                }
                _ => continue,
            };
            if found.replace((node.start_byte(), value)).is_some() {
                return None;
            }
        }
        found
            .filter(|(at, _)| *at == decl.name.0)
            .map(|(_, value)| value)
    }

    /// Whether `value` is the module `name`, which the file imports.
    fn is_module(&self, value: Node<'t>, name: &str) -> bool {
        self.visible(self.text(value), value.start_byte())
            .and_then(|decl| decl.origin)
            .is_some_and(|(origin, own)| {
                own.is_empty()
                    && matches!(&origin, Origin::Python { level: 0, module } if *module == [name])
            })
    }

    /// The format that a value was read from as one record: a row of
    /// `csv.DictReader`, or what `json.load`, `json.loads` or `JSON.parse`
    /// returned.
    fn record(&self, value: Node<'t>, steps: usize) -> Option<&'static str> {
        if steps > MAX_PATH_STEPS {
            return None;
        }
        if value.child_count() == 0 {
            let (from, each) = self.value_of(value)?;
            return if each {
                self.records(from, steps + 1)
            } else {
                self.record(from, steps + 1)
            };
        }
        match (self.lang, self.called(value)) {
            (Lang::Python, (Some(on), "load" | "loads")) if self.is_module(on, "json") => {
                Some("json")
            }
            (Lang::Python, (None, "next")) if !self.redefines("next") => {
                let of = value.child_by_field_name("arguments")?.named_child(0)?;
                self.records(of, steps + 1)
                    .filter(|format| *format == "csv")
            }
            (Lang::Script, (Some(on), "parse"))
                if self.text(on) == "JSON" && !self.redefines("JSON") =>
            {
                Some("json")
            }
            _ => None,
        }
    }

    /// The format of the records that a loop over `value` takes.
    fn records(&self, value: Node<'t>, steps: usize) -> Option<&'static str> {
        if steps > MAX_PATH_STEPS {
            return None;
        }
        if value.child_count() == 0 {
            let (from, each) = self.value_of(value)?;
            return (!each).then(|| self.records(from, steps + 1)).flatten();
        }
        match self.called(value) {
            (Some(on), "DictReader") if self.lang == Lang::Python && self.is_module(on, "csv") => {
                Some("csv")
            }
            _ => self.record(value, steps + 1),
        }
    }

    /// `format:name` for a key of an object that is written there into a call
    /// which serializes it.
    fn written_key(&self, key: Node<'t>, name: &str) -> Option<String> {
        let object = inside(key, &["dictionary", "object"])?;
        let mut given = object;
        let mut holder = object.parent()?;
        let listed = matches!(holder.kind(), "list" | "array");
        if listed {
            given = holder;
            holder = holder.parent()?;
        }
        let call = holder
            .parent()
            .filter(|_| holder.named_child(0) == Some(given))?;
        let (on, called) = self.called(call);
        let on = on?;
        let format = match (self.lang, called) {
            (Lang::Python, "writerow") if !listed => self.writer(on)?,
            (Lang::Python, "writerows") if listed => self.writer(on)?,
            (Lang::Python, "dump" | "dumps") if self.is_module(on, "json") => "json",
            (Lang::Script, "stringify") if self.text(on) == "JSON" && !self.redefines("JSON") => {
                "json"
            }
            _ => return None,
        };
        Some(format!("{format}:{name}"))
    }

    /// `csv` for a variable that holds one `csv.DictWriter`.
    fn writer(&self, on: Node<'t>) -> Option<&'static str> {
        let (value, each) = self.value_of(on)?;
        let (module, name) = self.called(value);
        (!each && name == "DictWriter" && self.is_module(module?, "csv")).then_some("csv")
    }

    /// The name that serde writes for a member of a Rust type which derives
    /// serde's own `Serialize`, unless a rule that is not read here changes it.
    fn serialized_name(&self, decl: &Decl, name: &str) -> Option<String> {
        let node = *self
            .names
            .get(name)?
            .iter()
            .find(|node| (node.start_byte(), node.end_byte()) == decl.name)?;
        let field = node
            .parent()
            .filter(|node| node.kind() == "field_declaration")?;
        let item = inside(field, &["struct_item"])?;
        let attributes = |node: Node<'t>| -> Vec<&'t str> {
            preceding(node, "attribute_item")
                .into_iter()
                .map(|attribute| self.text(attribute))
                .collect()
        };
        let serde = self
            .visible("Serialize", item.start_byte())
            .and_then(|decl| decl.origin)
            .is_some_and(|(origin, own)| {
                own == "Serialize" && matches!(origin, Origin::Rust(from) if from == ["serde"])
            });
        let container = attributes(item);
        let derives = container.iter().any(|written| {
            written
                .strip_prefix("#[derive(")
                .and_then(|rest| rest.strip_suffix(")]"))
                .is_some_and(|list| {
                    list.split(',')
                        .map(str::trim)
                        .any(|name| name == "serde::Serialize" || (serde && name == "Serialize"))
                })
        });
        let changes = |written: &&str| {
            !written.starts_with("#[derive(")
                && (written.contains("serde") || written.contains("cfg_attr"))
        };
        if !derives || container.iter().any(changes) {
            return None;
        }
        let own: Vec<&str> = attributes(field).into_iter().filter(changes).collect();
        match own.as_slice() {
            [] => Some(name.to_owned()),
            [one] => one
                .strip_prefix("#[serde(rename = \"")?
                .strip_suffix("\")]")
                .filter(|value| !value.contains(['"', '\\']))
                .map(str::to_owned),
            _ => None,
        }
    }

    /// The format that a struct literal is written in, when it is given to a
    /// serializer there, or through a variable that holds it and that nothing
    /// can change: one that is not `mut`.
    fn serialized(&self, literal: Node<'t>) -> Option<&'static str> {
        // The argument that a value is, with the references around it.
        let given = |value: Node<'t>| {
            let mut value = value;
            loop {
                let parent = value.parent()?;
                match parent.kind() {
                    "reference_expression" => value = parent,
                    "arguments" => return Some((parent.parent()?, value)),
                    _ => return None,
                }
            }
        };
        if let Some((call, value)) = given(literal) {
            return self.serializer(call, value);
        }
        let statement = literal
            .parent()
            .filter(|parent| parent.kind() == "let_declaration")
            .filter(|parent| {
                !(parent.children(&mut parent.walk()))
                    .any(|part| part.kind() == "mutable_specifier")
            })?;
        let name = statement
            .child_by_field_name("pattern")
            .filter(|name| name.kind() == "identifier")?;
        let own = (name.start_byte(), name.end_byte());
        self.names
            .get(self.text(name))?
            .iter()
            .filter(|node| {
                self.visible(self.text(**node), node.start_byte())
                    .is_some_and(|decl| decl.name == own)
            })
            .find_map(|node| {
                let (call, value) = given(*node)?;
                self.serializer(call, value)
            })
    }

    /// The format of a Rust call that serializes `value`, its last argument.
    fn serializer(&self, call: Node<'t>, value: Node<'t>) -> Option<&'static str> {
        const JSON: [&str; 7] = [
            "to_string",
            "to_string_pretty",
            "to_vec",
            "to_vec_pretty",
            "to_value",
            "to_writer",
            "to_writer_pretty",
        ];
        let function = call.child_by_field_name("function")?;
        if value.next_named_sibling().is_some() {
            return None;
        }
        if let Some(name) = self.text(function).strip_prefix("serde_json::") {
            return JSON.contains(&name).then_some("json");
        }
        let on = function.child_by_field_name("value")?;
        if self.text(function.child_by_field_name("field")?) != "serialize" {
            return None;
        }
        let decl = self.visible(self.text(on), on.start_byte())?;
        let writer = match &decl.typed {
            Some(typed) => typed == "csv::Writer",
            // `csv::Writer::from_path(…)?` and its siblings return a writer.
            None => {
                let node = self
                    .names
                    .get(self.text(on))?
                    .iter()
                    .find(|node| node.start_byte() == decl.name.0)?;
                inside(*node, &["let_declaration"])
                    .and_then(|statement| statement.child_by_field_name("value"))
                    .is_some_and(|value| self.text(value).starts_with("csv::Writer::from_"))
            }
        };
        writer.then_some("csv")
    }

    /// The field that a struct literal writes.
    fn literal_field(&self, initializer: Node<'t>, name: &str) -> (Tie, Option<String>) {
        let Some(literal) = inside(initializer, &["struct_expression"]) else {
            return (Tie::Member, None);
        };
        let member =
            literal
                .child_by_field_name("name")
                .and_then(|written| match self.type_name(written) {
                    own if own == "Self" => self.member(&self.own_type(initializer)?, name),
                    other => self.typed_member(&other, name, literal.start_byte()),
                });
        let Some(decl) = member else {
            return (Tie::Member, None);
        };
        let field = self.serialized(literal).and_then(|format| {
            self.serialized_name(&decl, name)
                .map(|name| format!("{format}:{name}"))
        });
        (self.here(&decl, name), field)
    }

    /// The declaration, by its first line. Two declarations of the name on one
    /// line are not told apart.
    fn here(&self, decl: &Decl, name: &str) -> Tie {
        let same = self
            .declared(name)
            .iter()
            .filter(|other| {
                other.start_line == decl.start_line
                    && !matches!(other.sort, Sort::Parameter | Sort::Import)
            })
            .count();
        if same == 1 {
            Tie::Here(decl.start_line)
        } else {
            Tie::Open
        }
    }

    /// The one member `name` of the type `owner` that this file declares.
    fn member(&self, owner: &str, name: &str) -> Option<Decl> {
        let types = self.declared(owner);
        if types.iter().filter(|decl| decl.is_type).count() > 1 {
            return None;
        }
        let declared = self.declared(name);
        let mut found = declared
            .iter()
            .filter(|decl| decl.sort == Sort::Member && decl.owner.as_deref() == Some(owner));
        let only = found.next()?;
        found.next().is_none().then(|| only.clone())
    }

    /// The same for a type that is written at `at`. A plain name must mean a
    /// type of this file there. One with a path means the same path only.
    fn typed_member(&self, owner: &str, name: &str, at: usize) -> Option<Decl> {
        let own = match self.visible(owner, at) {
            Some(decl) => decl.is_type,
            None => {
                owner.contains([':', '.']) || self.declared(owner).iter().any(|decl| decl.is_type)
            }
        };
        own.then(|| self.member(owner, name)).flatten()
    }

    fn imported(&self, decl: &Decl) -> Tie {
        match &decl.origin {
            Some((Origin::Rust(segments), _))
                if segments
                    .first()
                    .is_some_and(|first| matches!(first.as_str(), "std" | "core" | "alloc")) =>
            {
                Tie::Elsewhere
            }
            Some((origin, name)) => Tie::Module {
                origin: origin.clone(),
                name: name.clone(),
            },
            None => Tie::Open,
        }
    }

    /// Whether this file says that the Rust module `name` is the file with its
    /// name: one `mod name;` at its top, without an attribute that names
    /// another file and without a condition. A condition on the module is not
    /// cited with what lies in it, so nothing is followed through it. With
    /// `test`, `#[cfg(test)]` is no condition: the asker lies in the module and
    /// is a test, which only a test build has.
    pub fn declares_module(&self, name: &str, test: bool) -> bool {
        let items: Vec<Node<'t>> = self
            .names
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|node| {
                let item = node.parent().filter(|item| item.kind() == "mod_item")?;
                (has_field(item, "name", *node) && item.parent()?.kind() == "source_file")
                    .then_some(item)
            })
            .collect();
        let [item] = items.as_slice() else {
            return false;
        };
        let top = item.parent();
        let conditions = top
            .into_iter()
            .flat_map(|top| top.named_children(&mut top.walk()).collect::<Vec<_>>())
            .take_while(|part| part.start_byte() < item.start_byte())
            .filter(|part| part.kind() == "inner_attribute_item");
        self.whole
            && item.child_by_field_name("body").is_none()
            && preceding(*item, "attribute_item")
                .into_iter()
                .filter(|attribute| {
                    let written = self.text(*attribute).split_whitespace();
                    !(test && written.collect::<String>() == "#[cfg(test)]")
                })
                .chain(conditions)
                .all(|attribute| {
                    let written = self.text(attribute);
                    !written.contains("path") && !written.contains("cfg")
                })
    }

    /// Whether a script exports its own top-level `name`, once and under that
    /// name.
    pub fn exports(&self, name: &str) -> bool {
        let mut exported = 0;
        for node in self.names.get(name).into_iter().flatten() {
            let (Some(statement), Some(parent)) =
                (inside(*node, &["export_statement"]), node.parent())
            else {
                continue;
            };
            if parent.kind() == "export_specifier" {
                let alias = parent.child_by_field_name("alias");
                if alias == Some(*node) || statement.child_by_field_name("source").is_some() {
                    return false;
                }
                exported += usize::from(alias.is_none());
                continue;
            }
            // `export function name`, `export class name` or `export const name`.
            let declaration = statement.child_by_field_name("declaration");
            let own = declaration.is_some_and(|written| {
                parent == written || parent.parent().is_some_and(|outer| outer == written)
            });
            let default = statement
                .children(&mut statement.walk())
                .any(|word| self.text(word) == "default");
            exported += usize::from(own && !default && has_field(parent, "name", *node));
        }
        self.whole && exported == 1
    }

    /// Whether a name declared at `from` is seen at `at`. A Rust module sees
    /// the names of the one around it only through `use super::*`.
    fn in_reach(&self, from: usize, at: usize) -> bool {
        self.modules
            .iter()
            .filter(|module| {
                let range = module.byte_range();
                range.contains(&at) && !range.contains(&from)
            })
            .all(|module| {
                module.child_by_field_name("body").is_some_and(|body| {
                    body.named_children(&mut body.walk())
                        .any(|item| self.text(item) == "use super::*;")
                })
            })
    }

    /// The declaration that a plain name means at `at`.
    fn visible(&self, name: &str, at: usize) -> Option<Decl> {
        self.declared(name)
            .iter()
            .filter(|decl| {
                decl.sort != Sort::Member
                    && decl.scope.0 <= at
                    && at < decl.scope.1.max(1)
                    && self.in_reach(decl.name.0, at)
            })
            // The narrowest scope, and the later one of two in one block.
            .min_by_key(|decl| (decl.scope.1 - decl.scope.0, std::cmp::Reverse(decl.scope.0)))
            .cloned()
    }

    fn plain(&self, node: Node<'t>, name: &str) -> Tie {
        match self.visible(name, node.start_byte()) {
            Some(decl) => match decl.sort {
                Sort::Import => self.imported(&decl),
                Sort::Parameter => Tie::Elsewhere,
                _ => self.here(&decl, name),
            },
            None if built_in(self.lang, name) => Tie::Elsewhere,
            None => Tie::Open,
        }
    }

    fn tie(&self, node: Node<'t>, name: &str) -> Tie {
        if self.lang == Lang::Other {
            return Tie::Open;
        }
        if node
            .parent()
            .is_some_and(|parent| parent.kind() == "token_tree")
        {
            return if self.follows(node, ".") {
                Tie::Member
            } else if self.follows(node, "::") {
                Tie::Open
            } else {
                self.plain(node, name)
            };
        }
        let expression = self.expression(node);
        if expression == node {
            if let Some(call) = node
                .parent()
                .filter(|parent| parent.kind() == "method_invocation")
                && let Some(object) = call.child_by_field_name("object")
            {
                return self.of_value(object, name);
            }
            return self.plain(node, name);
        }
        let on = ["path", "value", "object", "operand", "expression"]
            .iter()
            .find_map(|field| expression.child_by_field_name(field))
            .or_else(|| expression.named_child(0));
        let Some(on) = on.filter(|on| *on != node) else {
            return Tie::Open;
        };
        if matches!(
            expression.kind(),
            "scoped_identifier" | "scoped_type_identifier"
        ) {
            return self.of_path(on, name);
        }
        self.of_value(on, name)
    }

    /// The modules with a body of this file that `at` lies in.
    fn depth(&self, at: usize) -> usize {
        self.modules
            .iter()
            .filter(|module| module.byte_range().contains(&at))
            .count()
    }

    /// A path that is written at `at`, as the top of this file would write it.
    /// Nothing for one that stays in a module with a body.
    fn path_from_top(&self, segments: Vec<String>, at: usize) -> Vec<String> {
        let depth = self.depth(at);
        let own = usize::from(segments.first().is_some_and(|first| first == "self"));
        let above = segments[own..]
            .iter()
            .take_while(|part| *part == "super")
            .count();
        if depth == 0 || own + above == 0 {
            return segments;
        }
        if above < depth {
            return Vec::new();
        }
        let mut path = segments[own + depth..].to_vec();
        if above == depth {
            path.insert(0, "self".into());
        }
        path
    }

    /// `path::name`.
    fn of_path(&self, path: Node<'t>, name: &str) -> Tie {
        let mut segments = self.segments(path);
        let Some(first) = segments.first().cloned() else {
            return Tie::Open;
        };
        if segments.len() == 1 {
            let member = if first == "Self" {
                self.own_type(path)
                    .and_then(|owner| self.member(&owner, name))
            } else {
                self.typed_member(&first, name, path.start_byte())
            };
            if let Some(decl) = member {
                return self.here(&decl, name);
            }
        }
        match first.as_str() {
            "std" | "core" | "alloc" => return Tie::Elsewhere,
            "crate" | "self" | "super" => {
                segments = self.path_from_top(segments, path.start_byte());
                if segments.is_empty() {
                    return Tie::Open;
                }
            }
            _ => match self.visible(&first, path.start_byte()) {
                Some(Decl {
                    origin: Some((Origin::Rust(from), own)),
                    ..
                }) => {
                    let rest = segments.split_off(1);
                    segments = from;
                    segments.push(own);
                    segments.extend(rest);
                    if matches!(segments[0].as_str(), "std" | "core" | "alloc") {
                        return Tie::Elsewhere;
                    }
                }
                // A module that this file declares lies below it.
                Some(decl) if decl.sort == Sort::Item && self.depth(decl.name.0) == 0 => {
                    segments.insert(0, "self".into());
                }
                None if built_in(self.lang, &first) => return Tie::Elsewhere,
                _ => return Tie::Open,
            },
        }
        Tie::Module {
            origin: Origin::Rust(segments),
            name: name.to_owned(),
        }
    }

    /// `value.name`.
    fn of_value(&self, value: Node<'t>, name: &str) -> Tie {
        let written = self.text(value);
        if matches!(written, "self" | "this" | "cls") {
            return self
                .own_type(value)
                .and_then(|owner| self.member(&owner, name))
                .map_or(Tie::Member, |decl| self.here(&decl, name));
        }
        let owner = if value.child_count() == 0 {
            match self.visible(written, value.start_byte()) {
                Some(Decl {
                    sort: Sort::Import,
                    origin: Some((origin, own)),
                    ..
                }) => {
                    // A member of an imported module; one of an imported value
                    // has a type that this file does not write.
                    let module = match origin {
                        origin if own.is_empty() => Some(origin),
                        Origin::Python { level, mut module } => {
                            module.push(own);
                            Some(Origin::Python { level, module })
                        }
                        _ => None,
                    };
                    return module.map_or(Tie::Member, |origin| Tie::Module {
                        origin,
                        name: name.to_owned(),
                    });
                }
                // A type of this file, for a static member.
                Some(decl) if decl.is_type => Some(written.to_owned()),
                Some(decl) => decl.typed,
                None if built_in(self.lang, written) => return Tie::Elsewhere,
                None => Some(written.to_owned()),
            }
        } else {
            None
        };
        owner
            .and_then(|owner| self.typed_member(&owner, name, value.start_byte()))
            .map_or(Tie::Member, |decl| self.here(&decl, name))
    }

    /// Every written condition around `node`, outermost first.
    fn guards(&self, node: Node<'t>) -> WrittenGuards {
        let mut found: Vec<WrittenGuard> = Vec::new();
        let mut complete = true;
        self.conditions_on(node, &mut found, &mut complete);
        for (child, parent) in up(node) {
            if found.len() > MAX_GUARDS {
                break;
            }
            complete &= parent.kind() != "ERROR"
                && if self.lang == Lang::Other {
                    !conditional(parent.kind())
                } else {
                    self.condition(child, parent, &mut found)
                };
            self.conditions_on(parent, &mut found, &mut complete);
        }
        if self.lang == Lang::Go {
            for comment in &self.comments {
                let written = self.text(*comment);
                // The older form is not written out here.
                complete &= !written.starts_with("// +build");
                if let Some(built) = written.strip_prefix("//go:build ") {
                    found.push(WrittenGuard {
                        expression: condition_text(built),
                        negated: false,
                        start_line: line_of(*comment),
                        end_line: line_of(*comment),
                    });
                }
            }
        }
        // A condition that is too long to state is not stated in part.
        complete &= found.len() <= MAX_GUARDS;
        found.truncate(MAX_GUARDS);
        let read = found.len();
        found.retain(|guard| !guard.expression.is_empty());
        complete &= found.len() == read;
        found.reverse();
        WrittenGuards {
            guards: found,
            complete,
        }
    }

    /// The conditions on the definition of `name` that starts on line `start`
    /// and lies within the lines to `end`. Two of them on one line are not told
    /// apart, so their conditions stay incomplete.
    pub fn guards_at(&self, name: &str, start: usize, end: usize) -> Option<WrittenGuards> {
        let nodes = self.names.get(name)?;
        let named = |node: &&Node<'t>| {
            let own = (node.start_byte(), node.end_byte());
            self.declared(name).iter().any(|decl| {
                decl.name == own
                    && decl.start_line == start
                    && !matches!(decl.sort, Sort::Parameter | Sort::Import)
            })
        };
        let mut declared = nodes.iter().filter(named);
        let first = declared.next().or_else(|| {
            nodes
                .iter()
                .find(|node| (start..=end).contains(&line_of(**node)))
        });
        let more = declared.next().is_some();
        first.map(|node| {
            if more {
                WrittenGuards::default()
            } else {
                self.guards(*node)
            }
        })
    }

    /// The lines of comments and other text that `holds` accepts, in file
    /// order and with their conditions.
    pub fn texts(
        &self,
        holds: &dyn Fn(&str) -> bool,
        each: &mut dyn FnMut(usize, WrittenGuards) -> ControlFlow<()>,
    ) {
        let mut found: Vec<(usize, Node<'t>)> = Vec::new();
        for (seen, node) in self.comments.iter().chain(&self.literals).enumerate() {
            if self.halted(seen) {
                return;
            }
            for (offset, line) in self.text(*node).lines().enumerate() {
                if holds(line) {
                    found.push((line_of(*node) + offset, *node));
                }
            }
        }
        found.sort_by_key(|(line, _)| *line);
        found.dedup_by_key(|(line, _)| *line);
        for (line, node) in found {
            if each(line, self.guards(node)).is_break() {
                return;
            }
        }
    }

    fn guard(&self, condition: Node<'t>, negated: bool) -> WrittenGuard {
        let mut node = condition;
        while node.kind() == "parenthesized_expression" && node.named_child_count() == 1 {
            match node.named_child(0) {
                Some(within) => node = within,
                None => break,
            }
        }
        WrittenGuard {
            expression: condition_text(self.text(node)),
            negated,
            start_line: line_of(node),
            end_line: end_line_of(node),
        }
    }

    /// The `cfg` attributes on `node`, last one first.
    fn conditions_on(&self, node: Node<'t>, found: &mut Vec<WrittenGuard>, complete: &mut bool) {
        if self.lang != Lang::Rust {
            if node.kind().starts_with("preproc_if") {
                *complete = false;
            }
            return;
        }
        let mut attributes = preceding(node, "attribute_item");
        if matches!(node.kind(), "source_file" | "declaration_list" | "block") {
            attributes.extend(
                node.named_children(&mut node.walk())
                    .filter(|child| child.kind() == "inner_attribute_item"),
            );
        }
        for attribute in attributes.into_iter().rev() {
            let written = self.text(attribute);
            let inner = written
                .trim_start_matches('#')
                .trim_start_matches('!')
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .trim();
            if let Some(condition) = inner
                .strip_prefix("cfg")
                .map(str::trim_start)
                .and_then(|rest| rest.strip_prefix('('))
                .and_then(|rest| rest.strip_suffix(')'))
            {
                found.push(WrittenGuard {
                    expression: condition_text(condition),
                    negated: false,
                    start_line: line_of(attribute),
                    end_line: end_line_of(attribute),
                });
            } else if inner.starts_with("cfg_attr") && inner["cfg_attr".len()..].contains("cfg") {
                // It adds a condition only under another one.
                *complete = false;
            }
        }
    }

    /// The conditions that `parent` puts on its part `child`, innermost first.
    /// False when it puts one on it that is not written out here.
    fn condition(&self, child: Node<'t>, parent: Node<'t>, found: &mut Vec<WrittenGuard>) -> bool {
        let on = |field: &str| has_field(parent, field, child);
        let condition = parent.child_by_field_name("condition");
        match parent.kind() {
            "if_expression" | "if_statement" => {
                let Some(condition) = condition else {
                    return on("condition");
                };
                if child == condition {
                    return true;
                }
                if on("consequence") {
                    found.push(self.guard(condition, false));
                    return true;
                }
                if on("alternative") {
                    if self.lang == Lang::Python {
                        // An earlier `elif` is negated too, the nearest first.
                        let mut earlier: Vec<Node<'t>> = parent
                            .children_by_field_name("alternative", &mut parent.walk())
                            .take_while(|other| *other != child)
                            .collect();
                        earlier.reverse();
                        for other in earlier {
                            if found.len() > MAX_GUARDS {
                                return false;
                            }
                            match other.child_by_field_name("condition") {
                                Some(condition) => found.push(self.guard(condition, true)),
                                None => return false,
                            }
                        }
                    }
                    found.push(self.guard(condition, true));
                }
                true
            }
            "elif_clause" => {
                match condition {
                    Some(condition) if on("consequence") => {
                        found.push(self.guard(condition, false));
                    }
                    _ => {}
                }
                true
            }
            "while_expression" | "while_statement" if on("body") => match condition {
                Some(condition) => {
                    found.push(self.guard(condition, false));
                    true
                }
                None => false,
            },
            "ternary_expression" | "conditional_expression" => {
                if self.lang == Lang::Python {
                    let part = |at| parent.named_child(at);
                    let Some(condition) = part(1) else {
                        return false;
                    };
                    if part(0) == Some(child) {
                        found.push(self.guard(condition, false));
                    } else if part(2) == Some(child) {
                        found.push(self.guard(condition, true));
                    }
                    return true;
                }
                let Some(condition) = condition else {
                    return false;
                };
                if on("consequence") {
                    found.push(self.guard(condition, false));
                } else if on("alternative") {
                    found.push(self.guard(condition, true));
                }
                true
            }
            "binary_expression" | "boolean_operator" if on("right") => {
                let operator = parent
                    .child_by_field_name("operator")
                    .map(|operator| self.text(operator));
                let negated = match operator {
                    Some("&&" | "and") => false,
                    Some("||" | "or") => true,
                    Some("??") => return false,
                    _ => return true,
                };
                match parent.child_by_field_name("left") {
                    Some(left) => {
                        found.push(self.guard(left, negated));
                        true
                    }
                    None => false,
                }
            }
            "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression"
                if on("body") =>
            {
                let mut clauses: Vec<Node<'t>> = parent
                    .named_children(&mut parent.walk())
                    .filter(|part| part.kind() == "if_clause")
                    .collect();
                clauses.reverse();
                for clause in clauses {
                    if found.len() > MAX_GUARDS {
                        return false;
                    }
                    match clause.named_child(0) {
                        Some(condition) => found.push(self.guard(condition, false)),
                        None => return false,
                    }
                }
                true
            }
            "match_arm" if on("value") => self.arm(parent, found),
            "match_arm" | "switch_expression_arm" if on("pattern") => true,
            // A case of these can be reached from the one before it, or tests
            // a pattern that no expression of the language writes.
            "case_clause"
            | "switch_case"
            | "switch_default"
            | "expression_case"
            | "default_case"
            | "type_case"
            | "communication_case"
            | "switch_section"
            | "switch_expression_arm"
            | "switch_block_statement_group"
            | "switch_rule" => false,
            _ => true,
        }
    }

    /// A Rust match arm as `matches!(value, pattern)`. The arms before it come
    /// first, so their patterns are negated.
    fn arm(&self, arm: Node<'t>, found: &mut Vec<WrittenGuard>) -> bool {
        let whole = inside(arm, &["match_expression"]);
        let (Some(whole), Some(pattern)) = (whole, arm.child_by_field_name("pattern")) else {
            return false;
        };
        let Some(value) = whole.child_by_field_name("value") else {
            return false;
        };
        let value = self.text(value).trim();
        let written = self.text(pattern).trim();
        let takes_rest = written == "_"
            || (written.starts_with(|c: char| c.is_lowercase() || c == '_')
                && written.chars().all(|c| c.is_alphanumeric() || c == '_')
                && !matches!(written, "true" | "false"));
        let mut complete = true;
        if !takes_rest {
            match matches_any(value, std::iter::once((written, true)), MAX_CLAIM_TEXT) {
                Some(expression) => found.push(WrittenGuard {
                    expression,
                    negated: false,
                    start_line: line_of(pattern),
                    end_line: end_line_of(pattern),
                }),
                None => complete = false,
            }
        }
        let Some(block) = arm.parent() else {
            return complete;
        };
        let mut span: Option<(usize, usize)> = None;
        let mut halted = false;
        let expression = matches_any(
            value,
            (block.named_children(&mut block.walk()))
                .take_while(|other| other.start_byte() < arm.start_byte())
                .filter(|other| other.kind() == "match_arm")
                .filter_map(|other| other.child_by_field_name("pattern"))
                .enumerate()
                .map_while(|(seen, pattern)| {
                    halted = self.halted(seen + 1);
                    let start = span.map_or(line_of(pattern), |(start, _)| start);
                    span = Some((start, end_line_of(pattern)));
                    let alone = pattern.child_by_field_name("condition").is_some();
                    (!halted).then(|| (self.text(pattern).trim(), alone))
                }),
            MAX_CLAIM_TEXT,
        );
        match (span, expression) {
            _ if halted => return false,
            (None, _) => {}
            (Some((start_line, end_line)), Some(expression)) => found.push(WrittenGuard {
                expression,
                negated: true,
                start_line,
                end_line,
            }),
            (Some(_), None) => return false,
        }
        complete
    }

    /// The comments directly above the lines `start` to `end` and on them, line
    /// by line with their line numbers.
    pub fn comments_about(&self, start: usize, end: usize) -> Vec<(usize, &'t str)> {
        let mut above = start;
        let mut found: Vec<Node<'t>> = Vec::new();
        let after = self
            .comments
            .partition_point(|comment| line_of(*comment) <= end);
        for comment in self.comments[..after].iter().rev() {
            // The Rust grammar counts the line break into a doc comment.
            let written = self.text(*comment).trim_end();
            let from = line_of(*comment);
            let to = from + written.matches('\n').count();
            if from >= start {
                found.push(*comment);
            } else if to < above && to + 1 >= above && self.alone(*comment) {
                above = from;
                found.push(*comment);
            } else {
                break;
            }
        }
        found.reverse();
        found
            .into_iter()
            .flat_map(|comment| {
                let from = line_of(comment);
                let lines = self.text(comment).lines().enumerate();
                lines.map(move |(offset, line)| (from + offset, line))
            })
            .collect()
    }

    /// Nothing but white space stands before the comment on its line.
    fn alone(&self, comment: Node<'t>) -> bool {
        let before = &self.text[..comment.start_byte()];
        before[before.rfind('\n').map_or(0, |at| at + 1)..]
            .trim()
            .is_empty()
    }

    /// Assertions that literal text occurs in a file that this file opens.
    /// Only Python tests are read this way.
    pub fn text_assertions(&self) -> Vec<TextAssertion> {
        if self.lang != Lang::Python {
            return Vec::new();
        }
        let mut found = Vec::new();
        for literal in &self.literals {
            let Some((subject, call)) = self.contained_in(*literal) else {
                continue;
            };
            let written = self.literal(*literal);
            let Some((above, file)) = self.opened_file(subject) else {
                continue;
            };
            // An escape in the literal would need decoding to be compared.
            if written.trim().is_empty() || written.contains('\\') {
                continue;
            }
            found.push(TextAssertion {
                line: line_of(call),
                literal: written,
                above,
                file,
                guards: self.guards(call),
            });
        }
        found.sort_by_key(|check| check.line);
        found
    }

    /// The name in `assertIn(literal, NAME)` or `assert literal in NAME`, and
    /// the assertion.
    fn contained_in(&self, literal: Node<'t>) -> Option<(Node<'t>, Node<'t>)> {
        let parent = literal.parent()?;
        match parent.kind() {
            "argument_list" => {
                let call = parent.parent()?;
                let own = self.called(call).1 == "assertIn"
                    && self.asserts(call, 0)
                    && parent.named_child(0) == Some(literal);
                let subject = parent.named_child(1)?;
                (own && subject.kind() == "identifier").then_some((subject, call))
            }
            "comparison_operator" => {
                let statement = parent
                    .parent()
                    .filter(|node| node.kind() == "assert_statement")?;
                let operator = parent
                    .child_by_field_name("operators")
                    .map(|operator| self.text(operator));
                let subject = parent.named_child(1)?;
                (operator == Some("in")
                    && parent.named_child_count() == 2
                    && parent.named_child(0) == Some(literal)
                    && subject.kind() == "identifier")
                    .then_some((subject, statement))
            }
            _ => None,
        }
    }

    /// The file whose text a variable holds, when its one assignment reads it
    /// with `read_text()` or `open(…).read()` through a path that the file
    /// writes completely from `__file__`.
    fn opened_file(&self, subject: Node<'t>) -> Option<(usize, String)> {
        let (value, each) = self.value_of(subject)?;
        let (on, name) = self.called(value);
        let path = match name {
            _ if each => return None,
            "read_text" => on?,
            "read" => {
                let open = on?;
                if self.called(open) != (None, "open") || self.redefines("open") {
                    return None;
                }
                open.child_by_field_name("arguments")?.named_child(0)?
            }
            _ => return None,
        };
        let (above, parts) = self.path(path, 0)?;
        (!parts.is_empty()).then(|| Some((above?, parts.join("/"))))?
    }

    /// A path of `pathlib` that starts at `__file__`: how many directories
    /// above the file's own one it starts, and its parts from there. Without a
    /// number it is the file itself.
    fn path(&self, node: Node<'t>, steps: usize) -> Option<(Option<usize>, Vec<String>)> {
        if steps > MAX_PATH_STEPS {
            return None;
        }
        let of = |node| self.path(node, steps + 1);
        let part = |node: Node<'t>| -> Option<Vec<String>> {
            let written = is_string(node.kind()).then(|| self.literal(node))?;
            let plain = |part: &str| !matches!(part, "" | "." | "..") && !part.contains('\\');
            written
                .split('/')
                .all(plain)
                .then(|| written.split('/').map(str::to_owned).collect())
        };
        match node.kind() {
            "parenthesized_expression" => of(node.named_child(0)?),
            "identifier" => {
                let (value, each) = self.value_of(node)?;
                (!each).then(|| of(value))?
            }
            "binary_operator" => {
                let (above, mut parts) = of(node.child_by_field_name("left")?)?;
                let operator = node.child_by_field_name("operator")?;
                let more = part(node.child_by_field_name("right")?)?;
                parts.extend(more);
                (above.is_some() && self.text(operator) == "/").then_some((above, parts))
            }
            "attribute" => {
                let (above, parts) = of(node.child_by_field_name("object")?)?;
                let name = self.text(node.child_by_field_name("attribute")?);
                (name == "parent" && parts.is_empty())
                    .then(|| (Some(above.map_or(0, |above| above + 1)), parts))
            }
            "subscript" => {
                let parents = node.child_by_field_name("value")?;
                let name = self.text(parents.child_by_field_name("attribute")?);
                let (above, parts) = of(parents.child_by_field_name("object")?)?;
                let at = self.text(node.child_by_field_name("subscript")?);
                (name == "parents" && above.is_none())
                    .then(|| Some((Some(at.parse().ok()?), parts)))?
            }
            "call" => {
                let arguments = node.child_by_field_name("arguments")?;
                let (on, name) = self.called(node);
                match (on, name) {
                    (Some(on), "resolve" | "absolute") if arguments.named_child_count() == 0 => {
                        of(on)
                    }
                    (Some(on), "joinpath") => {
                        let (above, mut parts) = of(on)?;
                        for argument in arguments.named_children(&mut arguments.walk()) {
                            parts.extend(part(argument)?);
                        }
                        above.is_some().then_some((above, parts))
                    }
                    (on, "Path") => {
                        let known = match on {
                            Some(module) => self.is_module(module, "pathlib"),
                            None => self
                                .visible("Path", node.start_byte())
                                .and_then(|decl| decl.origin)
                                .is_some_and(|(origin, own)| {
                                    own == "Path"
                                        && matches!(origin, Origin::Python { level: 0, module }
                                            if module == ["pathlib"])
                                }),
                        };
                        (known
                            && arguments.named_child_count() == 1
                            && self.text(arguments.named_child(0)?) == "__file__")
                            .then(|| (None, Vec::new()))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// `matches!(value, one | other) || ...` for the patterns of match arms, or
/// nothing once that takes more than `most` bytes. A pattern with a condition of
/// its own, which `true` tells, stands alone. Nothing is copied before it is
/// known to fit, and no pattern is asked for after one that does not.
fn matches_any<'a>(
    value: &str,
    patterns: impl Iterator<Item = (&'a str, bool)>,
    most: usize,
) -> Option<String> {
    let test = "matches!(, )".len() + value.len();
    let mut plain: Vec<&str> = Vec::new();
    let mut alone: Vec<&str> = Vec::new();
    let mut size = 0usize;
    for (pattern, conditional) in patterns {
        // Each test after the first has ` || ` before it, and each pattern after
        // the first plain one ` | `.
        size = size.saturating_add(pattern.len());
        size = size.saturating_add(if conditional || plain.is_empty() {
            test + if size == pattern.len() { 0 } else { 4 }
        } else {
            3
        });
        if size > most {
            return None;
        }
        if conditional { &mut alone } else { &mut plain }.push(pattern);
    }
    let mut tests: Vec<String> = Vec::with_capacity(alone.len() + 1);
    if !plain.is_empty() {
        tests.push(format!("matches!({value}, {})", plain.join(" | ")));
    }
    tests.extend((alone.iter()).map(|pattern| format!("matches!({value}, {pattern})")));
    Some(tests.join(" || "))
}

/// A condition as it is written, or nothing when it is too long to be stated.
fn condition_text(written: &str) -> String {
    let written = written.trim();
    if written.len() > MAX_CLAIM_TEXT {
        String::new()
    } else {
        written.to_owned()
    }
}

/// The nodes of `kind` directly before `node`, in file order. Comments may
/// stand between them.
fn preceding<'t>(node: Node<'t>, kind: &str) -> Vec<Node<'t>> {
    let mut found = Vec::new();
    let mut before = node.prev_named_sibling();
    while let Some(sibling) = before {
        if sibling.kind() == kind {
            found.push(sibling);
        } else if !sibling.kind().contains("comment") {
            break;
        }
        before = sibling.prev_named_sibling();
    }
    found.reverse();
    found
}

#[cfg(test)]
mod tests;
