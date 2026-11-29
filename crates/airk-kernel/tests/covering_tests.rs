// SPDX-License-Identifier: Apache-2.0
//! `covering_tests` on small fixture repositories in three languages, with literal expectations.
use airk_core::agent_assist::{CommandTrust, Confidence, FileRole, LinkEvidence, TestsTarget};
use airk_kernel::Kernel;
use anyhow::Result;
use std::{fs, path::Path};

fn unlinked_tempdir() -> Result<tempfile::TempDir> {
    Ok(tempfile::Builder::new().tempdir_in(std::env::temp_dir().canonicalize()?)?)
}

fn write(root: &Path, path: &str, text: &str) -> Result<()> {
    let target = root.join(path);
    fs::create_dir_all(target.parent().unwrap())?;
    fs::write(target, text)?;
    Ok(())
}

fn indexed(files: &[(&str, &str)]) -> Result<(tempfile::TempDir, tempfile::TempDir, Kernel)> {
    let root = unlinked_tempdir()?;
    let data = unlinked_tempdir()?;
    for (path, text) in files {
        write(root.path(), path, text)?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    Ok((root, data, kernel))
}

fn target(path: &str) -> TestsTarget {
    TestsTarget {
        path: path.into(),
        symbol: None,
    }
}

#[test]
fn csharp_tests_are_linked_by_reference_and_run_by_class() -> Result<()> {
    let (_root, _data, kernel) = indexed(&[
        (
            "src/App/Widget.cs",
            "namespace App;\npublic sealed class WidgetBuilder\n{\n    public int Build() => 1;\n}\n",
        ),
        (
            "src/App/App.csproj",
            "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>\n",
        ),
        (
            "tests/App.Tests/WidgetTests.cs",
            "using Xunit;\nnamespace App.Tests;\npublic class WidgetTests\n{\n    [Fact]\n    public void BuildsOne()\n    {\n        Assert.Equal(1, new WidgetBuilder().Build());\n    }\n}\n",
        ),
        (
            "tests/App.Tests/OtherTests.cs",
            "using Xunit;\npublic class OtherTests\n{\n    [Fact]\n    public void Nothing() { }\n}\n",
        ),
        (
            "tests/App.Tests/App.Tests.csproj",
            "<Project Sdk=\"Microsoft.NET.Sdk\"><ItemGroup><PackageReference Include=\"Microsoft.NET.Test.Sdk\" /></ItemGroup></Project>\n",
        ),
    ])?;
    let reply = kernel.covering_tests(&target("src/App/Widget.cs"))?;
    assert_eq!(reply.schema, "airk.agent.tests/1");
    assert_eq!(reply.role, FileRole::Source);
    assert_eq!(reply.catalog_entry, "dotnet");
    assert!(
        reply.symbols.contains(&"WidgetBuilder".to_owned()),
        "{:?}",
        reply.symbols
    );
    assert_eq!(reply.links.len(), 1, "{:?}", reply.links);
    let link = &reply.links[0];
    assert_eq!(link.path, "tests/App.Tests/WidgetTests.cs");
    assert_eq!(link.evidence, LinkEvidence::Reference);
    assert_eq!(
        link.confidence,
        Confidence::High,
        "paired by name and used inside a test"
    );
    assert_eq!(link.uses, ["Build", "WidgetBuilder"]);
    assert_eq!(link.tests, ["BuildsOne"]);
    assert_eq!(link.framework.as_deref(), Some("xunit"));
    assert_eq!(reply.commands.len(), 1);
    assert_eq!(
        reply.commands[0].command,
        "dotnet test tests/App.Tests/App.Tests.csproj --filter FullyQualifiedName~WidgetTests"
    );
    assert_eq!(reply.commands[0].trust, CommandTrust::Verified);
    assert_eq!(
        reply.commands[0].selects,
        ["tests/App.Tests/WidgetTests.cs"]
    );
    assert!(reply.note.is_none());
    Ok(())
}

#[test]
fn python_tests_are_linked_and_run_by_file_and_a_test_file_has_no_tests_of_its_own() -> Result<()> {
    let (_root, _data, kernel) = indexed(&[
        (
            "pkg/parser.py",
            "def parse_header(text):\n    return text.strip()\n",
        ),
        ("pyproject.toml", "[project]\nname = \"pkg\"\n"),
        (
            "tests/test_parser.py",
            "from pkg.parser import parse_header\n\ndef test_strips():\n    assert parse_header(' a ') == 'a'\n",
        ),
    ])?;
    let reply = kernel.covering_tests(&target("pkg/parser.py"))?;
    assert_eq!(reply.links.len(), 1, "{reply:?}");
    assert_eq!(reply.links[0].path, "tests/test_parser.py");
    assert_eq!(reply.links[0].tests, ["test_strips"]);
    assert_eq!(
        reply.commands[0].command,
        "python -m pytest tests/test_parser.py"
    );
    let own = kernel.covering_tests(&target("tests/test_parser.py"))?;
    assert_eq!(own.role, FileRole::Test);
    assert!(own.links.is_empty());
    assert_eq!(own.note.as_deref(), Some("The path is itself a test file."));
    Ok(())
}

#[test]
fn hook_mention_without_a_test_definition_carries_the_indexed_digest() -> Result<()> {
    use sha2::{Digest, Sha256};
    let text = "from pkg.parser import parse_header\n";
    let (_root, _data, kernel) = indexed(&[
        ("pkg/parser.py", "def parse_header():\n    return 1\n"),
        ("tests/test_other.py", text),
    ])?;
    let read = || kernel.covering_tests(&target("pkg/parser.py"));
    let ordinary = read()?;
    assert_eq!(ordinary.links.len(), 1);
    assert!(ordinary.links[0].content_hash.is_none());
    let hook = airk_kernel::with_assist(
        airk_core::agent_assist::settings::resolve(None, None),
        airk_kernel::AssistCaller::Hook { model: false },
        read,
    )?;
    assert_eq!(hook.links.len(), 1);
    let link = &hook.links[0];
    assert_eq!(link.evidence, LinkEvidence::Mention);
    assert!(link.witnesses.is_empty());
    assert_eq!(
        link.content_hash,
        Some(format!("{:x}", Sha256::digest(text.as_bytes())))
    );
    Ok(())
}

#[test]
fn hook_file_command_selects_only_a_literal_file_level_relationship() -> Result<()> {
    let (_root, _data, kernel) = indexed(&[
        ("pkg/parser.py", "def parse_header():\n    return 1\n"),
        ("tests/test_parser.py", "def test_one():\n    assert True\n"),
        (
            "tests/$other/test_parser.py",
            "def test_two():\n    assert True\n",
        ),
        (
            "tests/test_tasks.py",
            "def test_header():\n    assert parse_header() == 1\n",
        ),
        ("pyproject.toml", "[project]\nname = 'pkg'\n"),
    ])?;
    let reply = airk_kernel::with_assist(
        airk_core::agent_assist::settings::resolve(None, None),
        airk_kernel::AssistCaller::Hook { model: false },
        || kernel.covering_tests(&target("pkg/parser.py")),
    )?;
    assert_eq!(reply.links.len(), 3, "{:?}", reply.links);
    assert_eq!(reply.commands.len(), 1, "{:?}", reply.commands);
    let command = &reply.commands[0];
    assert_eq!(command.command, "python -m pytest tests/test_parser.py");
    assert_eq!(command.selects, ["tests/test_parser.py"]);
    assert!(command.whole_file);
    assert!(command.method.is_none());
    Ok(())
}

#[test]
fn rust_integration_tests_run_by_test_target_and_unlinked_code_says_so() -> Result<()> {
    let (_root, _data, kernel) = indexed(&[
        (
            "crates/money/Cargo.toml",
            "[package]\nname = \"money-core\"\nversion = \"0.1.0\"\n",
        ),
        (
            "crates/money/src/lib.rs",
            "pub fn round_cents(value: i64) -> i64 { value }\n",
        ),
        (
            "crates/money/src/other.rs",
            "pub fn unrelated_helper() -> u8 { 1 }\n",
        ),
        (
            "crates/money/tests/rounding.rs",
            "#[test]\nfn rounds() { assert_eq!(money_core::round_cents(5), 5); }\n",
        ),
        ("README.md", "# Fixture\n"),
    ])?;
    let reply = kernel.covering_tests(&target("crates/money/src/lib.rs"))?;
    assert_eq!(reply.links.len(), 1, "{reply:?}");
    assert_eq!(reply.links[0].path, "crates/money/tests/rounding.rs");
    assert_eq!(
        reply.commands[0].command,
        "cargo test -p money-core --test rounding"
    );
    assert_eq!(
        reply.commands[0].project.as_deref(),
        Some("crates/money/Cargo.toml")
    );
    let none = kernel.covering_tests(&target("crates/money/src/other.rs"))?;
    assert!(none.links.is_empty() && none.commands.is_empty());
    assert!(
        none.note
            .as_deref()
            .unwrap()
            .starts_with("No indexed test names what this file defines")
    );
    let doc = kernel.covering_tests(&target("README.md"))?;
    assert_eq!(doc.role, FileRole::Document);
    assert_eq!(
        doc.note.as_deref(),
        Some("Markup, style and document formats have no test convention of their own.")
    );
    assert!(kernel.covering_tests(&target("missing.rs")).is_err());
    Ok(())
}
