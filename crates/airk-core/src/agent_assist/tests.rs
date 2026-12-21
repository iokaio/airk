// SPDX-License-Identifier: Apache-2.0
use super::test_catalog::{self, expand, role, stem_and_extension};
use super::{CommandTrust, FileRole};
use std::collections::BTreeMap;

#[test]
fn the_compiled_catalog_loads_and_gives_each_language_one_entry() {
    let catalog = test_catalog::catalog();
    assert_eq!(catalog.schema, "airk.test-catalog/1");
    assert_eq!(catalog.entry_for("csharp").unwrap().id, "dotnet");
    assert_eq!(catalog.entry_for("fsharp").unwrap().id, "dotnet");
    assert_eq!(catalog.entry_for("rust").unwrap().id, "rust");
    assert_eq!(catalog.entry_for("python").unwrap().id, "python");
    assert_eq!(catalog.entry_for("typescript").unwrap().id, "javascript");
    assert_eq!(catalog.entry_for("go").unwrap().id, "go");
    assert_eq!(catalog.entry_for("json").unwrap().id, "build-config");
    assert!(catalog.entry_for("json").unwrap().none.is_some());
    assert!(catalog.entry_for("no-such-language").is_none());
}

#[test]
fn test_files_are_recognized_by_each_ecosystems_layout() {
    let cases = [
        ("tests/App.Tests/WidgetTests.cs", "csharp", FileRole::Test),
        ("src/App/Widget.cs", "csharp", FileRole::Source),
        ("clients/python/tests/test_sse.py", "python", FileRole::Test),
        ("pkg/sse_test.py", "python", FileRole::Test),
        ("src/munarium_client/_sse.py", "python", FileRole::Source),
        ("server/src/core/tests/money.rs", "rust", FileRole::Test),
        ("server/src/core/src/money.rs", "rust", FileRole::Source),
        ("src/money/tests.rs", "rust", FileRole::Test),
        ("src/contests.rs", "rust", FileRole::Source),
        ("src/commands/test.rs", "rust", FileRole::Source),
        ("pkg/tests.py", "python", FileRole::Source),
        ("cmd/server/main_test.go", "go", FileRole::Test),
        ("cmd/server/main.go", "go", FileRole::Source),
        ("web/src/app.spec.ts", "typescript", FileRole::Test),
        ("web/src/app.ts", "typescript", FileRole::Source),
        ("src/test/java/io/x/ClientTest.java", "java", FileRole::Test),
        ("lib/widget_spec.rb", "ruby", FileRole::Test),
        ("t/basic.t", "perl", FileRole::Test),
        ("README.md", "markdown", FileRole::Document),
        ("Cargo.toml", "toml", FileRole::Configuration),
        ("src/App/App.csproj", "msbuild", FileRole::Build),
    ];
    for (path, language, expected) in cases {
        assert_eq!(role(path, language), expected, "{path}");
    }
}

#[test]
fn pairing_follows_the_language_convention_only() {
    let catalog = test_catalog::catalog();
    let dotnet = catalog.entry_for("csharp").unwrap();
    assert!(dotnet.pairs("WidgetTests", "Widget"));
    assert!(!dotnet.pairs("test_widget", "widget"));
    let python = catalog.entry_for("python").unwrap();
    assert!(python.pairs("test_sse", "sse"));
    assert!(python.pairs("sse_test", "sse"));
    assert!(!python.pairs("test_sse", ""));
    assert_eq!(stem_and_extension("a/b/test_sse.py"), ("test_sse", ".py"));
    assert_eq!(stem_and_extension("a/.gitignore"), (".gitignore", ""));
}

#[test]
fn frameworks_and_project_files_are_recognized_from_text_and_names() {
    let catalog = test_catalog::catalog();
    let dotnet = catalog.entry_for("csharp").unwrap();
    assert_eq!(
        dotnet
            .framework_in("using Xunit;\n[Fact] public void A() {}")
            .unwrap()
            .id,
        "xunit"
    );
    assert_eq!(
        dotnet
            .framework_in("[TestMethod] public void A() {}")
            .unwrap()
            .id,
        "mstest"
    );
    assert!(dotnet.framework_in("public void A() {}").is_none());
    assert!(dotnet.is_project_file("tests/App.Tests/App.Tests.csproj"));
    assert!(!dotnet.is_project_file("tests/App.Tests/csproj"));
    let rust = catalog.entry_for("rust").unwrap();
    assert!(rust.is_project_file("server/src/core/Cargo.toml"));
    assert_eq!(rust.trust(), CommandTrust::Verified);
}

#[test]
fn a_command_is_given_only_when_every_placeholder_has_a_value() {
    let catalog = test_catalog::catalog();
    let commands = catalog
        .entry_for("csharp")
        .unwrap()
        .commands
        .as_ref()
        .unwrap();
    let mut values = BTreeMap::new();
    values.insert("project", "tests/App.Tests/App.Tests.csproj".to_owned());
    assert_eq!(expand(commands.class.as_ref().unwrap(), &values), None);
    values.insert("class", "WidgetTests".to_owned());
    assert_eq!(
        expand(commands.class.as_ref().unwrap(), &values).unwrap(),
        "dotnet test tests/App.Tests/App.Tests.csproj --filter FullyQualifiedName~WidgetTests"
    );
}

#[test]
fn a_malformed_catalog_is_refused() {
    let two = r#"{"schema":"airk.test-catalog/1","entries":[{"id":"a","languages":["x"],"none":"n"},{"id":"b","languages":["x"],"none":"n"}]}"#;
    assert!(
        test_catalog::parse(two)
            .unwrap_err()
            .to_string()
            .contains("two catalog entries")
    );
    let unknown = r#"{"schema":"airk.test-catalog/1","entries":[{"id":"a","languages":["x"],"frameworks":[],
        "test_paths":{"segments":[],"name_suffixes":[],"name_prefixes":[],"extensions":[]},"pairing":[],
        "commands":{"all":"run {nonsense}","file":null,"class":null,"test":null},"verification":"catalog"}]}"#;
    assert!(
        test_catalog::parse(unknown)
            .unwrap_err()
            .to_string()
            .contains("unknown placeholder")
    );
    let contradictory = r#"{"schema":"airk.test-catalog/1","entries":[{"id":"a","languages":["x"],"none":"n","pairing":[],
        "commands":{"all":"run","file":null,"class":null,"test":null}}]}"#;
    assert!(test_catalog::parse(contradictory).is_err());
}
