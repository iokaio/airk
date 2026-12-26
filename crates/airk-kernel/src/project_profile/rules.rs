// SPDX-License-Identifier: Apache-2.0
//! The profile's recognition rules and the support table each one publishes.
//! A claim names the rule and version that made it. Changing what a rule
//! accepts or emits means a new version: its name changes in
//! [`rule_versions`], which the service binds into every page token, so old
//! pages and anything derived from the old rule stop being served.
use airk_core::project_profile::{PROFILE_SCHEMA, ProfileFocus, RuleRef};
use std::num::NonZeroU32;

/// What one rule reads, how much work it may do, which way its relationships
/// point, which conditions it keeps and when it says nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleSupport {
    pub id: &'static str,
    pub version: u32,
    pub sections: &'static [ProfileFocus],
    pub accepts: &'static str,
    pub work: &'static str,
    pub direction: &'static str,
    pub conditions: &'static str,
    pub abstains: &'static str,
}

impl RuleSupport {
    pub fn reference(&self) -> RuleRef {
        RuleRef {
            id: self.id.to_owned(),
            version: NonZeroU32::new(self.version).expect("rule versions count from one"),
        }
    }

    /// The name bound into page tokens, such as `airk.profile.cargo-manifest/1`.
    pub fn version_name(&self) -> String {
        format!("airk.profile.{}/{}", self.id, self.version)
    }
}

use ProfileFocus::{Components, Dependencies, Guidance, Locations, Requirements, Stack, Tests};

/// Bounds every rule shares, published with the tables.
pub const COMMON_BOUNDS: &str = "Per member, at most 200,000 admitted files are listed; the selection predicate is applied inside the bounded lookup, so excluded files never use the bound. Across the selection, at most 4,096 saved-text reads, 64 MiB of saved text and 65,536 claims. The members take from these bounds in inventory order: each may use what the earlier ones left. What one member sends, its gaps and the live checks of the files it cites included, stays within the 1 MiB of a worker's reply; gaps that name a folder, a place or a count use at most a quarter of it, and claims past the rest are a size cut. A page reaches at most 512 claims into a section. A claim is counted as it is produced, so no rule builds past the claim budget. A claim carries every source it needs, each cited in its own file, with touching lines of one file as one span; a briefing that has no room for them leaves the claim out, counts it and names the detail read. Each read is admitted only up to the text bytes that remain. One saved file is read up to 1 MiB of text (4 MiB for a lockfile), or the remaining text budget if smaller, held in a stored object of at most eight times that; a larger file is a gap, not an error. Rules skip node_modules, vendor, third_party, target, obj, dist, .git, __pycache__, .venv and generated folders. The executor's deadline is checked while listing, before each saved-text read, in every rule, join and ownership loop, within a long document, for each claim's sort key and once more before the member's part is assembled: the claims made before it passed are kept, optional work stops, every section becomes a lower bound and the status reports a time gap, which a size cut found earlier never hides. Files that indexing left out of the selection for their format, or may have, make Requirements a lower bound. A budget cut marks the affected sections as lower bounds and the status reports a size gap. A member without evidence is reported unavailable and makes every section a lower bound. A component name or an active path centers on one component only when every component that could answer was looked at: with an unavailable member, a cut listing, or a manifest that was not read or not named, one match is shown as a candidate with a lower bound and no claims. An active path belongs to the component whose manifest it is, otherwise to the only component of the nearest directory around it, otherwise to each candidate there. Files that several components of one directory could own belong to that directory and are evidence for each. What fits a page is measured with the longest freshness and source check states, so their results never change the claims, totals or continuation. A claim page continues only over a section whose every input was read: a missing member, a cut or the deadline leaves the first page without a continuation, and a page resumed over it shows no claim and no continuation.";

pub const LAYOUT: RuleSupport = RuleSupport {
    id: "layout-directories",
    version: 1,
    sections: &[Locations],
    accepts: "Admitted paths of the selected members. Files no component owns are grouped at the shallowest admitted directory above them (the member's root when it is admitted, otherwise the admitted directory or the file itself).",
    work: "One pass over the listed files; no file is read.",
    direction: "None. Each claim is about one admitted directory.",
    conditions: "None.",
    abstains: "Directories that hold or lie inside a recognized component, and directories outside the selection. An admitted directory without a component is a navigation aid with an unknown build target, never an invented one.",
};

pub const LANGUAGES: RuleSupport = RuleSupport {
    id: "stack-languages",
    version: 1,
    sections: &[Stack],
    accepts: "Indexed language labels of admitted files that the test catalog classifies as source, outside fixture folders.",
    work: "One pass over the listed files; for each owner and language at most 4 files are tried for one cited read, and at most 128 reads per member.",
    direction: "None. The claim is about the component or folder that owns the files.",
    conditions: "None.",
    abstains: "Test, configuration, build and document files and fixture folders. A language none of whose tried files reads as text has an unknown basis with an unsupported-format gap, or a budget gap when the read bound stopped it.",
};

pub const CARGO: RuleSupport = RuleSupport {
    id: "cargo-manifest",
    version: 1,
    sections: &[Components, Stack, Dependencies],
    accepts: "Cargo.toml: [package] name and version, [lib] and [[bin]] paths, [workspace] members and exclude, [dependencies], [dev-dependencies], [build-dependencies] and their target.'…' forms, with a dependency's path, version and optional flag.",
    work: "One saved manifest, the structured parser's 100,000-node limit and 4,096 signals.",
    direction: "From the declaring component to the dependency. Only a written path resolves, to the Cargo package in that admitted directory, cited at the declaration, the header of its table and the package's own declaration; a registry name stays unresolved. A workspace contains the Cargo packages in admitted directories that its member patterns match, less those at or below a path it excludes; an excluded package is neither a member nor covered by the workspace lockfile.",
    conditions: "The written table, target specification and `optional`, joined as one grouped conjunction and cited at the table's header too. A version written beside a path stays a separate declared version, given only when the path's target is admitted: a withheld target is not named by its version either.",
    abstains: "Inherited versions, features, renamed packages, patches and anything that needs evaluation. A workspace whose manifest was not fully understood, or whose patterns use `**`, joins nothing: its membership and lock coverage are lower bounds. A statement whose spelling is outside the accepted form makes the file's sections lower bounds.",
};

pub const NPM: RuleSupport = RuleSupport {
    id: "npm-manifest",
    version: 1,
    sections: &[Components, Stack, Dependencies, Tests],
    accepts: "package.json: name, version, main, module, bin, workspaces, script names, dependencies, devDependencies, peerDependencies and optionalDependencies.",
    work: "One saved manifest.",
    direction: "From the declaring package to the dependency. Only a file: or link: path resolves, to the npm package in that admitted directory, cited at the declaration, its table and the package's own name. A bare name stays unresolved even when a workspace member has it: a registry requirement need not be met by the local package.",
    conditions: "The written dependency table, cited with the declaration.",
    abstains: "Script commands are never copied: a script named test or test:<name> is a declaration at its line, not a command to run or a check that passed. Registry aliases, URLs and other protocols stay unresolved, with the specifier kept as written as the declared requirement; one that carries credentials is refused and makes the file's sections lower bounds. A `!` workspace pattern excludes what it matches; a pattern with `**` joins nothing and leaves membership a lower bound. An entry path outside the selection is not named.",
};

pub const PYTHON: RuleSupport = RuleSupport {
    id: "python-pyproject",
    version: 1,
    sections: &[Components, Stack, Dependencies],
    accepts: "pyproject.toml: [project] name, version, dependencies and optional-dependencies, and [build-system] build-backend.",
    work: "One saved manifest.",
    direction: "From the declaring project to the requirement, which stays unresolved.",
    conditions: "The environment marker and the optional group (`extra == '<group>'`) as one grouped conjunction, so a marker with `or` keeps its meaning. The group's own line and its table are cited too.",
    abstains: "Tool sections such as [tool.poetry], dynamic metadata and direct URL requirements' locations. A marker outside the accepted spelling makes the file's sections lower bounds.",
};

pub const COMPOSER: RuleSupport = RuleSupport {
    id: "composer-manifest",
    version: 1,
    sections: &[Components, Stack, Dependencies],
    accepts: "composer.json: name, version, require and require-dev. `php` and `ext-*` are platform requirements.",
    work: "One saved manifest.",
    direction: "From the declaring package to the requirement, which stays unresolved.",
    conditions: "The written table (require-dev), cited with the declaration.",
    abstains: "Autoload rules, repositories, scripts and replacements.",
};

pub const DOTNET: RuleSupport = RuleSupport {
    id: "dotnet-project",
    version: 1,
    sections: &[Components, Stack, Dependencies],
    accepts: "*.csproj, *.fsproj and *.vbproj standing structure: the Project Sdk, and directly in Project/PropertyGroup TargetFramework(s), Version and an unconditional AssemblyName or PackageId (else the file name); directly in Project/ItemGroup PackageReference and ProjectReference.",
    work: "One saved project file of at most 500,000 XML events and depth 128.",
    direction: "From the declaring project to the package, which stays unresolved, or to the .NET project file a ProjectReference names, cited at both declarations.",
    conditions: "Every written Condition of the element and its groups, joined as one grouped conjunction and cited from the outermost conditioned group to the element. A conditional framework or version carries an ambiguous gap.",
    abstains: "Imports, Directory.Build.props, central package versions and property expansion. A name written under a condition is never the project's identity. A reference inside a target, a Choose or any other structure makes the file's sections lower bounds.",
};

pub const SOLUTION: RuleSupport = RuleSupport {
    id: "dotnet-solution",
    version: 1,
    sections: &[Components],
    accepts: "*.sln files: the format line and each top-level block from its Project(\"{type}\") = \"name\", \"path\", \"{id}\" line to its EndProject. *.slnx files: Project elements with a Path directly in Solution or in one of its Folder elements. The solution is named by its file, such as Shop.sln or Shop Tools.sln.",
    work: "One saved file, read line by line, or at most 500,000 XML events and depth 128.",
    direction: "From the solution to each project it lists, cited at that line. A listed .NET project file inside the selection resolves to its project, cited at its declaration too; another admitted path stays unresolved under its file name; one outside the selection is not named.",
    conditions: "None. Build configurations are not read.",
    abstains: "Solution folders, build dependencies, commented entries and everything in a project's or the solution's sections, whatever it looks like. An unended block, an unknown line, or an entry whose path is not understood, such as a web address or a path with a space, makes the components a lower bound. A solution without an accepted name contains nothing. A solution owns no file but its own, so it never centers an active path elsewhere.",
};

pub const GO: RuleSupport = RuleSupport {
    id: "go-module",
    version: 1,
    sections: &[Components, Stack, Dependencies],
    accepts: "go.mod: module, go, require, and replace of a module, or of one module version, by a local directory (./ or ../).",
    work: "One saved file, read line by line.",
    direction: "From the module to the required module, which stays unresolved. A local replace adds no dependency of its own: joined with the require it applies to, it makes one edge to the Go module in the admitted directory it names, cited at the require, the replace and that module.",
    conditions: "The module version a replacement is written for, such as v1.2.3, which must equal the required one; an unqualified replacement has none and applies unless another one, local or not, names the required version.",
    abstains: "The join, when the replacement that applies names another module, when two apply, or when a replacement matches no require: the requirement, if any, stays unresolved with an ambiguous gap and the dependencies are a lower bound. A line that is not understood may replace any module, so nothing in that file is joined and its sections are lower bounds. The required version is the written one; the version a build selects is not computed. Also go.work.",
};

pub const LOCKFILES: RuleSupport = RuleSupport {
    id: "lockfile-resolved",
    version: 1,
    sections: &[Dependencies],
    accepts: "Cargo.lock [[package]] entries and package-lock.json top-level packages, for names declared by the components the lockfile is proven to cover: the package of the same ecosystem in its directory, or the members of the workspace whose manifest is there.",
    work: "One saved lockfile of up to 4 MiB and the parser's node limit.",
    direction: "None. A resolved version is a property of the lockfile entry, never assigned to a component or merged into its declared requirement. A focused component read includes the entries for the names it declares. Each claim cites the lines of the entry's name and of its version.",
    conditions: "None.",
    abstains: "Nested node_modules copies, other lockfile formats, lockfiles of another ecosystem or workspace, and undeclared names.",
};

pub const TESTS: RuleSupport = RuleSupport {
    id: "tests-catalog",
    version: 1,
    sections: &[Tests],
    accepts: "Test project files that the test catalog recognizes, with an admitted test file of the same catalog entry: one the component itself owns, or for a project file that declares no component, one below its directory.",
    work: "One pass over the listed files to index test files, at most 2,048 project files per member and at most 128 reads of project and test files, of which at most 4 test files for one project.",
    direction: "None. The claim is about the test project. It cites the project's declaration, the statement that marks it as a test project and the test file. The marker is one its project reader recognized: the Cargo package, the npm script named test, or a .NET package reference or SDK that names a test framework.",
    conditions: "None.",
    abstains: "Projects without test files, and a marker that stands in a comment or outside the standing structure. CMakeLists.txt and Package.swift need a marker that no project reader recognizes, so they make the section a lower bound, as does a project or test file that cannot be read. The value is the catalog's command template with its placeholders unfilled, inert data whose arguments are the claim's subject, labeled inferred: discovery never counts as execution.",
};

pub const TEST_FILES: RuleSupport = RuleSupport {
    id: "test-files",
    version: 1,
    sections: &[Tests],
    accepts: "Admitted files that the test catalog classifies as tests, outside fixture folders and not covered by a recognized test project.",
    work: "One pass over the listed files; shares the 128 saved-text reads of the tests rule, and emits at most 8 test files per component or folder.",
    direction: "None. The claim is about the component or folder that owns the file.",
    conditions: "None.",
    abstains: "Files covered by a test project, fixture folders (fixtures, testdata, examples, samples), and unreadable or empty files. Leaving out an uncovered test file in a fixture folder, an unreadable file, or more than 8 test files for one owner makes the section a lower bound. A test file is never a test project or a test that ran.",
};

pub const ENTRIES: RuleSupport = RuleSupport {
    id: "entry-names",
    version: 1,
    sections: &[Components],
    accepts: "Admitted source files whose name is one of the configured entry names (map.entryNames).",
    work: "At most 64 saved files per member and at most 3 entry points per component or folder.",
    direction: "None.",
    conditions: "None.",
    abstains: "Test, fixture and dependency folders. A name match is a possible entry point, labeled inferred.",
};

pub const GUIDANCE: RuleSupport = RuleSupport {
    id: "guidance-paths",
    version: 1,
    sections: &[Guidance],
    accepts: "AGENTS.md, CLAUDE.md, GEMINI.md, .github/copilot-instructions.md, CONTRIBUTING.md, CONTRACT.md and Markdown files in adr, adrs or decisions folders.",
    work: "At most 128 saved files per member; the first 40 lines are read for a status line.",
    direction: "None.",
    conditions: "None.",
    abstains: "Everything a guidance file says except an explicit status word (proposed, draft, accepted, superseded, deprecated, rejected) after the whole-word label Status, outside fenced examples, comments, HTML blocks, quotations and indented code. Without one the status is unknown. The word is cited with its label, also when that is a heading above it. The client interprets the original under its own instruction hierarchy.",
};

pub const REQUIREMENTS: RuleSupport = RuleSupport {
    id: "requirement-ids",
    version: 1,
    sections: &[Requirements],
    accepts: "Markdown (.md, .markdown) headings marked # and AsciiDoc (.adoc) headings marked =, outside fenced and delimited examples, comments, HTML blocks and literal paragraphs, when the heading text begins with an identifier such as REQ-12. A Markdown fence closes only on a run of its own character at least as long with nothing after it; an AsciiDoc block only on its own delimiter.",
    work: "At most 256 saved documents per member and 4,096 identifiers.",
    direction: "None. A matching identifier proves a mention, never compliance.",
    conditions: "None.",
    abstains: "Plain text and reStructuredText, and identifiers outside headings or inside examples. A line inside a comment, an HTML block, front matter or a literal paragraph that looks like such a heading is not read as one and makes the section a lower bound.",
};

pub const OFFICE: RuleSupport = RuleSupport {
    id: "office-locations",
    version: 1,
    sections: &[Requirements],
    accepts: "Indexed Office documents (.docx, .xlsx, .pptx, .odt, .ods, .odp), named by path as places to look for requirements.",
    work: "One pass over the listed files and at most 256 documents per member; no file is read.",
    direction: "None. Each claim is about one document.",
    conditions: "None.",
    abstains: "Whatever a document says: the claim is a requirement_location that is uninspected, never a requirement_id, and cites no passage; its path is the subject's. A search or a document read finds what it holds. Editor lock files (~$name) are skipped. A PDF is not named. Either kind makes the section a lower bound.",
};

/// Every rule, in the order its claims are built.
pub const RULES: &[RuleSupport] = &[
    LAYOUT,
    LANGUAGES,
    CARGO,
    NPM,
    PYTHON,
    COMPOSER,
    DOTNET,
    SOLUTION,
    GO,
    LOCKFILES,
    TESTS,
    TEST_FILES,
    ENTRIES,
    GUIDANCE,
    REQUIREMENTS,
    OFFICE,
];

/// The compact briefing selection version bound into overview page tokens.
pub const BRIEF_VERSION: &str = "airk.profile.brief/2";

/// The sorted version names the overview depends on: its shape, its briefing
/// selection and every rule. The service binds these into each page's state
/// digest.
pub fn rule_versions() -> Vec<String> {
    let mut names: Vec<String> = RULES.iter().map(RuleSupport::version_name).collect();
    names.push(BRIEF_VERSION.to_owned());
    names.push(PROFILE_SCHEMA.to_owned());
    names.sort();
    names
}
