// SPDX-License-Identifier: Apache-2.0
//! Which file of a folder an import means. Only a rule of the language that
//! leaves one published file settles it; anything else stays unknown.
use airk_ingest::syntax::change_facts::Origin;
use anyhow::Result;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Module {
    /// The file, and the type inside it that the rest of the path names.
    File {
        path: String,
        within: Vec<String>,
    },
    /// A library that is not part of the folder.
    Library,
    Unknown,
}

/// What a reader knows of the folder's files.
pub(super) trait Files {
    /// Whether this path is published.
    fn holds(&mut self, path: &str) -> Result<bool>;
    /// Whether the Rust file at `path` says `mod name;` and nothing else about
    /// where that module is. `None` for a file that is not read here. The
    /// asking file lies `below` the module, or the module is another one.
    fn declares(&mut self, path: &str, name: &str, below: bool) -> Result<Option<bool>>;
}

pub(super) fn resolve(from: &str, origin: &Origin, files: &mut dyn Files) -> Result<Module> {
    match origin {
        Origin::Rust(segments) => rust(from, segments, files),
        Origin::Python { level, module } => python(from, *level, module, files),
        Origin::Script(specifier) => script(from, specifier, files),
    }
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn join(directory: &str, rest: &str) -> String {
    match (directory.is_empty(), rest.is_empty()) {
        (true, _) => rest.to_owned(),
        (_, true) => directory.to_owned(),
        _ => format!("{directory}/{rest}"),
    }
}

/// The one of `paths` that exists.
fn only(paths: impl IntoIterator<Item = String>, files: &mut dyn Files) -> Result<Option<String>> {
    let mut found = None;
    for path in paths {
        if files.holds(&path)? && found.replace(path).is_some() {
            return Ok(None);
        }
    }
    Ok(found)
}

/// The directories from `directory` up to the root.
fn upward(directory: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(directory), |at| (!at.is_empty()).then(|| split(at).0))
}

/// A Rust path is followed from the root of its crate, module by module, as each
/// file declares the next one.
fn rust(from: &str, segments: &[String], files: &mut dyn Files) -> Result<Module> {
    let mut rest = segments;
    let whole = match segments.first().map(String::as_str) {
        Some("std" | "core" | "alloc") => return Ok(Module::Library),
        Some("crate") => true,
        Some("self" | "super") => false,
        _ => return Ok(Module::Unknown),
    };
    if rest[0] != "super" {
        rest = &rest[1..];
    }
    let above = rest.iter().take_while(|part| *part == "super").count();
    rest = &rest[above..];
    let mut found = None;
    for (root, own) in positions(from, files)? {
        let mut path = if whole { Vec::new() } else { own.clone() };
        if above > path.len() {
            return Ok(Module::Unknown);
        }
        path.truncate(path.len() - above);
        path.extend(rest.iter().map(String::as_str));
        let Some((path, within)) = descend(root, &path, &own, files)? else {
            return Ok(Module::Unknown);
        };
        let module = Module::File { path, within };
        // A file of two crates means the same in both, or nothing certain.
        if found
            .replace(module)
            .is_some_and(|other| Some(&other) != found.as_ref())
        {
            return Ok(Module::Unknown);
        }
    }
    Ok(found.unwrap_or(Module::Unknown))
}

/// The crate roots that reach this file by plain declarations, with the file's
/// own module path in each.
fn positions<'a>(from: &'a str, files: &mut dyn Files) -> Result<Vec<(String, Vec<&'a str>)>> {
    let directory = split(from).0;
    let test_source = if let Some(tests) = upward(directory).find(|at| split(at).1 == "tests") {
        // A tests directory can be a module only through its source tree.
        // A library file beside or within it cannot establish that chain.
        let Some(src) = upward(split(tests).0).find(|at| split(at).1 == "src") else {
            return Ok(Vec::new());
        };
        Some(src)
    } else {
        None
    };
    for at in upward(directory) {
        if matches!(split(at).1, "bin" | "examples" | "benches") {
            return Ok(Vec::new());
        }
        if let Some(src) = test_source {
            if at.len() > src.len() {
                continue;
            }
            if at != src {
                break;
            }
        }
        let mut roots = Vec::new();
        for name in ["lib.rs", "main.rs"] {
            let root = join(at, name);
            if files.holds(&root)? {
                roots.push(root);
            }
        }
        if roots.is_empty() {
            continue;
        }
        if roots.iter().any(|root| root == from) {
            return Ok(vec![(from.to_owned(), Vec::new())]);
        }
        let own = from[at.len()..].trim_start_matches('/');
        let own = own.strip_suffix(".rs").unwrap_or(own);
        let own: Vec<&str> = own.strip_suffix("/mod").unwrap_or(own).split('/').collect();
        let mut found = Vec::new();
        for root in roots {
            let reached = descend(root.clone(), &own, &own, files)?;
            if reached.is_some_and(|(path, within)| path == from && within.is_empty()) {
                found.push((root, own.clone()));
            }
        }
        return Ok(found);
    }
    Ok(Vec::new())
}

/// The file that the modules lead to, and the segments that it does not declare
/// as files. Nothing when a declared module has no single file. `own` is the
/// path of the module that asks.
fn descend(
    root: String,
    segments: &[&str],
    own: &[&str],
    files: &mut dyn Files,
) -> Result<Option<(String, Vec<String>)>> {
    let mut directory = split(&root).0.to_owned();
    let mut file = root;
    for (at, name) in segments.iter().enumerate() {
        let below = own.starts_with(&segments[..=at]);
        match files.declares(&file, name, below)? {
            None => return Ok(None),
            Some(false) => {
                let within = segments[at..].iter().map(|part| (*part).to_owned());
                return Ok(Some((file, within.collect())));
            }
            Some(true) => {}
        }
        directory = join(&directory, name);
        let places = [format!("{directory}.rs"), join(&directory, "mod.rs")];
        let Some(next) = only(places, files)? else {
            return Ok(None);
        };
        file = next;
    }
    Ok(Some((file, Vec::new())))
}

fn python(from: &str, level: usize, module: &[String], files: &mut dyn Files) -> Result<Module> {
    let directory = split(from).0;
    let places = |base: &str| {
        let module = join(base, &module.join("/"));
        [
            if module.is_empty() || module == base {
                String::new()
            } else {
                format!("{module}.py")
            },
            join(&module, "__init__.py"),
        ]
        .into_iter()
        .filter(|path| !path.is_empty())
    };
    let found = if level > 0 {
        let Some(base) = upward(directory).nth(level - 1) else {
            return Ok(Module::Unknown);
        };
        only(places(base), files)?
    } else {
        // Every directory above the file may be on the search path, and so may
        // a `src` directory there.
        let mut paths = Vec::new();
        for at in upward(directory) {
            paths.extend(places(at));
            paths.extend(places(&join(at, "src")));
        }
        paths.sort();
        paths.dedup();
        // A file with the name of a library may hide it, or not.
        if module.first().is_some_and(|name| python_library(name)) {
            for path in &paths {
                if files.holds(path)? {
                    return Ok(Module::Unknown);
                }
            }
            return Ok(Module::Library);
        }
        only(paths, files)?
    };
    Ok(found.map_or(Module::Unknown, |path| Module::File {
        path,
        within: Vec::new(),
    }))
}

fn python_library(name: &str) -> bool {
    matches!(
        name,
        "__future__"
            | "abc"
            | "argparse"
            | "array"
            | "ast"
            | "asyncio"
            | "atexit"
            | "base64"
            | "binascii"
            | "bisect"
            | "calendar"
            | "codecs"
            | "collections"
            | "concurrent"
            | "configparser"
            | "contextlib"
            | "copy"
            | "csv"
            | "ctypes"
            | "dataclasses"
            | "datetime"
            | "decimal"
            | "difflib"
            | "email"
            | "enum"
            | "errno"
            | "fnmatch"
            | "fractions"
            | "functools"
            | "gc"
            | "getpass"
            | "glob"
            | "gzip"
            | "hashlib"
            | "heapq"
            | "hmac"
            | "html"
            | "http"
            | "importlib"
            | "inspect"
            | "io"
            | "ipaddress"
            | "itertools"
            | "json"
            | "locale"
            | "logging"
            | "math"
            | "mimetypes"
            | "multiprocessing"
            | "numbers"
            | "operator"
            | "os"
            | "pathlib"
            | "pickle"
            | "platform"
            | "pprint"
            | "queue"
            | "random"
            | "re"
            | "secrets"
            | "select"
            | "shlex"
            | "shutil"
            | "signal"
            | "socket"
            | "sqlite3"
            | "ssl"
            | "stat"
            | "statistics"
            | "string"
            | "struct"
            | "subprocess"
            | "sys"
            | "tempfile"
            | "textwrap"
            | "threading"
            | "time"
            | "timeit"
            | "tomllib"
            | "traceback"
            | "types"
            | "typing"
            | "unicodedata"
            | "unittest"
            | "urllib"
            | "uuid"
            | "warnings"
            | "weakref"
            | "xml"
            | "zipfile"
            | "zlib"
            | "zoneinfo"
    )
}

fn script(from: &str, specifier: &str, files: &mut dyn Files) -> Result<Module> {
    if !specifier.starts_with('.') {
        let library = specifier.starts_with("node:")
            || matches!(
                specifier.split('/').next().unwrap_or(specifier),
                "assert"
                    | "buffer"
                    | "child_process"
                    | "crypto"
                    | "events"
                    | "fs"
                    | "http"
                    | "https"
                    | "net"
                    | "os"
                    | "path"
                    | "process"
                    | "readline"
                    | "stream"
                    | "tls"
                    | "url"
                    | "util"
                    | "worker_threads"
                    | "zlib"
            );
        return Ok(if library {
            Module::Library
        } else {
            Module::Unknown
        });
    }
    let mut parts: Vec<&str> = split(from)
        .0
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    for part in specifier.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Ok(Module::Unknown);
                }
            }
            name => parts.push(name),
        }
    }
    let path = parts.join("/");
    const EXTENSIONS: [&str; 6] = ["ts", "tsx", "js", "jsx", "mjs", "cjs"];
    let written = path
        .rsplit_once('.')
        .filter(|(_, extension)| EXTENSIONS.contains(extension));
    let mut paths = Vec::new();
    match written {
        // TypeScript writes the name of the compiled file.
        Some((stem, "js" | "jsx")) => {
            paths.extend([path.clone(), format!("{stem}.ts"), format!("{stem}.tsx")]);
        }
        Some(_) => paths.push(path.clone()),
        None => {
            for extension in EXTENSIONS {
                paths.push(format!("{path}.{extension}"));
                paths.push(join(&path, &format!("index.{extension}")));
            }
        }
    }
    Ok(
        only(paths, files)?.map_or(Module::Unknown, |path| Module::File {
            path,
            within: Vec::new(),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files, and the modules that each one declares.
    struct Folder<'a>(&'a [(&'a str, &'a [&'a str])]);

    impl Files for Folder<'_> {
        fn holds(&mut self, path: &str) -> Result<bool> {
            Ok(self.0.iter().any(|(held, _)| *held == path))
        }

        fn declares(&mut self, path: &str, name: &str, _: bool) -> Result<Option<bool>> {
            let held = self.0.iter().find(|(held, _)| *held == path);
            Ok(held.map(|(_, modules)| modules.contains(&name)))
        }
    }

    fn rust_module(files: &[(&str, &[&str])], from: &str, path: &str) -> Module {
        let origin = Origin::Rust(path.split("::").map(str::to_owned).collect());
        resolve(from, &origin, &mut Folder(files)).unwrap()
    }

    fn file(path: &str, within: &[&str]) -> Module {
        Module::File {
            path: path.into(),
            within: within.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    #[test]
    fn a_rust_path_starts_at_the_crate_this_module_or_the_one_above() {
        let files: [(&str, &[&str]); 5] = [
            ("app/src/lib.rs", &["money", "net"]),
            ("app/src/money.rs", &["rates"]),
            ("app/src/money/rates.rs", &[]),
            ("app/src/net/mod.rs", &[]),
            ("app/src/bin/x.rs", &[]),
        ];
        let at = |from, path| rust_module(&files, from, path);
        assert_eq!(
            at("app/src/net/mod.rs", "crate::money"),
            file("app/src/money.rs", &[])
        );
        assert_eq!(
            at("app/src/money.rs", "self::rates"),
            file("app/src/money/rates.rs", &[])
        );
        assert_eq!(
            at("app/src/money/rates.rs", "super"),
            file("app/src/money.rs", &[])
        );
        assert_eq!(
            at("app/src/money/rates.rs", "super::super"),
            file("app/src/lib.rs", &[])
        );
        assert_eq!(
            at("app/src/lib.rs", "crate::money::Rate"),
            file("app/src/money.rs", &["Rate"])
        );
        assert_eq!(at("app/src/lib.rs", "self"), file("app/src/lib.rs", &[]));
        assert_eq!(at("app/src/lib.rs", "std::fs"), Module::Library);
        assert_eq!(at("app/src/lib.rs", "serde::de"), Module::Unknown);
        assert_eq!(at("app/src/bin/x.rs", "crate::money"), Module::Unknown);
        // Two files for one module settle nothing.
        let twice: [(&str, &[&str]); 3] = [
            ("src/lib.rs", &["a"]),
            ("src/a.rs", &[]),
            ("src/a/mod.rs", &[]),
        ];
        assert_eq!(
            rust_module(&twice, "src/lib.rs", "crate::a::b"),
            Module::Unknown
        );
    }

    #[test]
    fn a_rust_file_is_a_module_only_where_the_crate_declares_it() {
        // `rates` is another file, so `rates.rs` beside it is a decoy.
        let decoy: [(&str, &[&str]); 3] = [
            ("src/lib.rs", &["money"]),
            ("src/money.rs", &[]),
            ("src/rates.rs", &[]),
        ];
        assert_eq!(
            rust_module(&decoy, "src/lib.rs", "crate::rates"),
            file("src/lib.rs", &["rates"])
        );
        // Nor does the decoy know its own place.
        assert_eq!(
            rust_module(&decoy, "src/rates.rs", "crate::money"),
            Module::Unknown
        );
        // Of two roots, the one that declares the file is its crate.
        let two: [(&str, &[&str]); 4] = [
            ("src/lib.rs", &["money", "rates"]),
            ("src/main.rs", &["other"]),
            ("src/money.rs", &[]),
            ("src/rates.rs", &[]),
        ];
        assert_eq!(
            rust_module(&two, "src/rates.rs", "crate::money"),
            file("src/money.rs", &[])
        );
    }

    #[test]
    fn a_python_module_is_one_file_of_the_folder_or_a_known_library() {
        let files: [(&str, &[&str]); 6] = [
            ("app/money.py", &[]),
            ("app/pkg/__init__.py", &[]),
            ("app/pkg/one.py", &[]),
            ("app/csv.py", &[]),
            ("twice.py", &[]),
            ("app/twice.py", &[]),
        ];
        let at = |from: &str, level, module: &[&str]| {
            let origin = Origin::Python {
                level,
                module: module.iter().map(|part| (*part).to_owned()).collect(),
            };
            resolve(from, &origin, &mut Folder(&files)).unwrap()
        };
        assert_eq!(
            at("app/pkg/one.py", 1, &[]),
            file("app/pkg/__init__.py", &[])
        );
        assert_eq!(
            at("app/pkg/one.py", 2, &["money"]),
            file("app/money.py", &[])
        );
        assert_eq!(
            at("app/pkg/one.py", 0, &["money"]),
            file("app/money.py", &[])
        );
        assert_eq!(at("app/money.py", 0, &["json"]), Module::Library);
        assert_eq!(at("app/money.py", 0, &["requests"]), Module::Unknown);
        // Two places, and a file with the name of a library, settle nothing.
        assert_eq!(at("app/money.py", 0, &["twice"]), Module::Unknown);
        assert_eq!(at("app/money.py", 0, &["csv"]), Module::Unknown);
    }

    #[test]
    fn a_script_specifier_is_a_relative_file() {
        let files: [(&str, &[&str]); 4] = [
            ("web/a.ts", &[]),
            ("web/lib/index.ts", &[]),
            ("web/b.ts", &[]),
            ("web/b.js", &[]),
        ];
        let at = |specifier: &str| {
            resolve(
                "web/main.ts",
                &Origin::Script(specifier.into()),
                &mut Folder(&files),
            )
            .unwrap()
        };
        assert_eq!(at("./a"), file("web/a.ts", &[]));
        assert_eq!(at("./a.js"), file("web/a.ts", &[]));
        assert_eq!(at("./lib"), file("web/lib/index.ts", &[]));
        assert_eq!(at("./b"), Module::Unknown);
        assert_eq!(at("../../a"), Module::Unknown);
        assert_eq!(at("node:fs"), Module::Library);
        assert_eq!(at("react"), Module::Unknown);
    }
}
