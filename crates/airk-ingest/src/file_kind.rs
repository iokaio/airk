// SPDX-License-Identifier: Apache-2.0
//! What a file is, judged by its name alone. It says what a folder is probably
//! for. It does not say which files AIRK can parse.
use airk_core::size_exclusions::FileKind;

pub fn of(path: &str) -> FileKind {
    if is_source_code(path) {
        FileKind::SourceCode
    } else if is_document(path) {
        FileKind::Document
    } else {
        FileKind::Other
    }
}

/// Office documents and mail. Most of them hold work of a person.
fn is_document(path: &str) -> bool {
    let extension = path.rsplit_once('.').map_or("", |(_, extension)| extension);
    [
        "docx", "xlsx", "pptx", "pdf", "eml", "msg", "mbox", "odt", "ods", "odp", "rtf",
    ]
    .iter()
    .any(|known| extension.eq_ignore_ascii_case(known))
}

/// Source code, queries and styles, notebooks, and the files that describe how
/// a project is built.
fn is_source_code(name: &str) -> bool {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let name = name.to_ascii_lowercase();
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    matches!(
        extension,
        "rs" | "c"
            | "h"
            | "cc"
            | "cpp"
            | "cxx"
            | "hh"
            | "hpp"
            | "hxx"
            | "m"
            | "mm"
            | "cs"
            | "fs"
            | "vb"
            | "csproj"
            | "fsproj"
            | "vbproj"
            | "sln"
            | "slnx"
            | "java"
            | "kt"
            | "kts"
            | "scala"
            | "groovy"
            | "gradle"
            | "clj"
            | "cljs"
            | "go"
            | "py"
            | "pyi"
            | "ipynb"
            | "rb"
            | "php"
            | "pl"
            | "pm"
            | "lua"
            | "r"
            | "jl"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "mts"
            | "cts"
            | "vue"
            | "svelte"
            | "swift"
            | "dart"
            | "ex"
            | "exs"
            | "erl"
            | "hs"
            | "ml"
            | "mli"
            | "zig"
            | "nim"
            | "asm"
            | "s"
            | "sh"
            | "bash"
            | "zsh"
            | "ps1"
            | "psm1"
            | "bat"
            | "cmd"
            | "sql"
            | "proto"
            | "thrift"
            | "graphql"
            | "cshtml"
            | "razor"
            | "xaml"
            | "css"
            | "scss"
            | "less"
            | "tf"
            | "bicep"
            | "cmake"
    ) || matches!(
        &*name,
        "cargo.toml"
            | "package.json"
            | "pyproject.toml"
            | "setup.cfg"
            | "go.mod"
            | "cmakelists.txt"
            | "makefile"
            | "dockerfile"
            | "pom.xml"
            | "gemfile"
            | "composer.json"
    )
}
