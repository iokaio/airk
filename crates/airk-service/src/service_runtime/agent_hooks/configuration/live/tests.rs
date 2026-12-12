// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::line_sha256;

const PROGRAM_PATH: &str = "app/LaunchHost/Program.cs";
const APPSETTINGS_PATH: &str = "app/LaunchHost/appsettings.json";
const OPTIONS_PATH: &str = "app/LaunchConfig/KnowledgeSettings.cs";
const KNOWLEDGE_DOC: &str = "docs/deployment/sandbox.md";
const PRIVATE_DOC: &str = "docs/deployment/operator.md";
const KNOWLEDGE_OVERLAY: &str = "launches/compose.sandbox.yaml";
const PRIVATE_PROFILE: &str = "launches/compose.operator.yaml";

const BASE: &str = "services:\n  web:\n    image: lantern/host:local\n    build:\n      context: ..\n      dockerfile: Dockerfile\n    environment:\n      SecretsDirectory: \"\"\n  migrate:\n    command: [--Knowledge:AllowLocalHttp=false]\n";
const PROFILE: &str = "services:\n  web:\n    environment:\n      Knowledge__AllowLocalHttp: \"true\"\n      Password: SYNTHETIC_CANARY\n";
const PRIVATE: &str = "services:\n  web:\n    image: operator:test\n    environment:\n      SecretsDirectory: /run/atf/config\n      Knowledge__AllowLocalHttp: \"false\"\n    volumes:\n      - ${RUNTIME_CONFIG}:/run/atf/config:ro\n";
const DOC: &str = r#"# Approved knowledge setup
```powershell
$compose = @('compose', '--env-file', 'artifacts/local-accounts/compose.env',
  '-f', 'launches/compose.base.yaml', '-f', 'launches/compose.identity.yaml',
  '-f', 'launches/compose.extra.yaml', '-f', 'launches/compose.sandbox.yaml')
docker @compose build web
docker @compose up -d --wait
```
"#;
const DOCKER: &str = r#"FROM mcr.microsoft.com/dotnet/sdk:10.0 AS build
WORKDIR /source
COPY . .
RUN ["dotnet", "publish", "app/LaunchHost/LaunchHost.csproj", "-o", "/publish"]
FROM scratch
COPY --from=build /usr/share/dotnet/ /usr/share/dotnet/
COPY --from=build /publish/ /app/
WORKDIR /app
ENTRYPOINT ["/usr/share/dotnet/dotnet", "LaunchHost.dll"]
"#;

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(overlay: &str) -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    for (path, text) in [
        (
            "Directory.Build.props",
            "<Project><PropertyGroup><TargetFramework>net10.0</TargetFramework><ImplicitUsings>enable</ImplicitUsings></PropertyGroup></Project>",
        ),
        (
            "app/LaunchHost/LaunchHost.csproj",
            "<Project Sdk=\"Microsoft.NET.Sdk.Web\"><ItemGroup><Compile Include=\"../LaunchConfig/KnowledgeSettings.cs\" /></ItemGroup></Project>",
        ),
        (
            PROGRAM_PATH,
            "var builder = WebApplication.CreateBuilder(args);\nif (builder.Configuration[\"SecretsDirectory\"] is { Length: > 0 } secretsDirectory)\n    builder.Configuration.AddKeyPerFile(secretsDirectory, optional: false);\nbuilder.AddApprovedKnowledge();\nbuilder.Build().Run();\n",
        ),
        (
            "app/LaunchHost/Security/KnowledgeRegistration.cs",
            "public static class KnowledgeRegistration\n{\n    public static void AddApprovedKnowledge(this WebApplicationBuilder builder) =>\n        builder.Services.AddOptions<KnowledgeSettings>().BindConfiguration(\"Knowledge\");\n}\n",
        ),
        (
            OPTIONS_PATH,
            "public sealed class KnowledgeSettings\n{\n    public bool AllowLocalHttp { get; set; }\n}\n",
        ),
        (
            APPSETTINGS_PATH,
            "{\"Knowledge\":{\"AllowLocalHttp\":false}}",
        ),
        ("Dockerfile", DOCKER),
        (KNOWLEDGE_DOC, DOC),
        (
            PRIVATE_DOC,
            "# Operator launch\n\n```powershell\n$compose = @('compose', '-f', 'launches/compose.operator.yaml')\ndocker @compose up -d --wait\n```\n",
        ),
        ("launches/compose.base.yaml", BASE),
        ("launches/compose.identity.yaml", "# accounts\n"),
        ("launches/compose.extra.yaml", "# integration\n"),
        (KNOWLEDGE_OVERLAY, overlay),
        (PRIVATE_PROFILE, PRIVATE),
    ] {
        put(root.path(), path, text);
    }
    root
}

fn observed(path: &str, line: u32, text: &str) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(line),
        last_line: Some(line),
        line_sha256: vec![line_sha256(text.lines().nth(line as usize - 1).unwrap())],
    }
}

fn resolve_read(root: &Path, recipe: Recipe, observation: Observation) -> Option<String> {
    prepare(root, recipe, &[observation], &AtomicBool::new(false))
        .map(|result| result.fact.into_text())
}

#[test]
fn configuration_live_argument_wins_through_the_documented_recipe() {
    let overlay = format!("{PROFILE}    command: [--Knowledge:AllowLocalHttp=false]\n");
    let tree = worktree(&overlay);
    let got = resolve_read(
        tree.path(),
        Recipe::new("compose.sandbox.yaml").unwrap(),
        observed(KNOWLEDGE_OVERLAY, 4, &overlay),
    )
    .unwrap();
    assert!(
        got.contains(
            "takes effect as false from application arguments at launches/compose.sandbox.yaml:6"
        ),
        "{got}"
    );
    assert!(!got.contains("SYNTHETIC_CANARY"));
}

#[test]
fn configuration_live_profile_wins_after_bounded_loader_and_worktree_reads() {
    let tree = worktree(PROFILE);
    let got = resolve_read(
        tree.path(),
        Recipe::new("compose.sandbox.yaml").unwrap(),
        observed(
            APPSETTINGS_PATH,
            1,
            "{\"Knowledge\":{\"AllowLocalHttp\":false}}",
        ),
    )
    .unwrap();
    assert!(
        got.contains(
            "takes effect as true from Compose environment at launches/compose.sandbox.yaml:4"
        ),
        "{got}"
    );
    assert!(
        got.contains("Edit the profile environment assignment"),
        "{got}"
    );
}

#[test]
fn configuration_live_unknown_higher_source_keeps_the_profile_conditional() {
    let tree = worktree(PROFILE);
    let open_base = DOCKER.replace("FROM scratch", "FROM aspnet:10.0");
    put(tree.path(), "Dockerfile", &open_base);
    let got = resolve_read(
        tree.path(),
        Recipe::new("compose.sandbox.yaml").unwrap(),
        observed(KNOWLEDGE_OVERLAY, 4, PROFILE),
    )
    .unwrap();
    assert!(
        got.contains("launches/compose.sandbox.yaml:4 sets Knowledge:AllowLocalHttp to true"),
        "{got}"
    );
    assert!(
        got.contains("unobserved image or base-image defaults"),
        "{got}"
    );
    assert!(!got.contains("takes effect as"));
}

#[test]
fn configuration_live_private_uses_its_own_file_and_names_the_unobserved_mount() {
    let tree = worktree(PROFILE);
    let got = resolve_read(
        tree.path(),
        Recipe::new("compose.operator.yaml").unwrap(),
        observed(PRIVATE_PROFILE, 6, PRIVATE),
    )
    .unwrap();
    assert!(
        got.contains("launches/compose.operator.yaml:6 sets Knowledge:AllowLocalHttp to false"),
        "{got}"
    );
    assert!(
        got.contains("unobserved required key-per-file source"),
        "{got}"
    );
    assert!(!got.contains("compose.sandbox.yaml"));
    assert!(!got.contains("/run/atf/config"));
}

#[test]
fn configuration_live_disabled_switch_does_not_admit_work() {
    let returned = [observed(KNOWLEDGE_OVERLAY, 4, PROFILE)];
    let mut settings = AssistSettings::default();
    assert!(admitted_recipe(&settings, "compose.sandbox.yaml", &returned).is_none());
    settings.fact_configuration_overrides = true;
    assert!(admitted_recipe(&settings, "compose.sandbox.yaml", &returned).is_some());
    assert!(admitted_recipe(&settings, "compose.operator.yaml", &returned).is_none());
}

#[test]
fn configuration_live_refused_inputs_fall_through() {
    let tree = worktree(PROFILE);
    assert!(
        resolve_read(
            tree.path(),
            Recipe::new("compose.sandbox.yaml").unwrap(),
            observed(KNOWLEDGE_OVERLAY, 4, "a\nb\nc\nchanged\n")
        )
        .is_none()
    );
    put(
        tree.path(),
        KNOWLEDGE_DOC,
        "$compose = Get-Variable ExternalLaunch\n",
    );
    let result = resolve_read(
        tree.path(),
        Recipe::new("compose.sandbox.yaml").unwrap(),
        observed(KNOWLEDGE_OVERLAY, 4, PROFILE),
    );
    let response = Ok(result.map_or_else(
        || HookReply::nothing(HookReason::NothingToAdd),
        HookReply::added,
    ));
    assert!(!generated::ends_event(&response));
}

#[test]
fn configuration_live_sdk_source_shadow_refuses_the_loader() {
    let tree = worktree(PROFILE);
    put(
        tree.path(),
        "app/LaunchHost/LaunchHost.csproj",
        "<Project Sdk=\"Microsoft.NET.Sdk.Web\"><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup><ItemGroup><Compile Include=\"../LaunchConfig/KnowledgeSettings.cs\" /></ItemGroup></Project>\n",
    );
    let probe = || {
        resolve_read(
            tree.path(),
            Recipe::new("compose.sandbox.yaml").unwrap(),
            Observation {
                path: PROGRAM_PATH.into(),
                first_line: Some(1),
                last_line: Some(3),
                line_sha256: PROGRAM_SHAPE.lines().take(3).map(line_sha256).collect(),
            },
        )
    };
    put(
        tree.path(),
        "app/LaunchHost/Extra/Diagnostics.cs",
        "public class Diagnostics {}",
    );
    assert!(probe().is_some());
    let sibling = "public static class WebApplication { public static WebApplicationBuilder CreateBuilder(string[] args) => new(); }\npublic sealed class WebApplicationBuilder { public FakeConfig Configuration { get; } = new(); }\n";
    put(tree.path(), "app/LaunchHost/Shadow.cs", sibling);
    assert!(probe().is_none());
    put(
        tree.path(),
        "app/LaunchHost/Shadow.cs",
        "// WebApplication is the SDK type.\n",
    );
    assert!(probe().is_some());
    put(
        tree.path(),
        "app/LaunchHost/Extra/Diagnostics.cs",
        "public class @WebApplication {}",
    );
    assert!(probe().is_none());
}

#[test]
fn configuration_live_sibling_add_options_extension_refuses_the_loader() {
    let tree = worktree(PROFILE);
    let probe = || {
        resolve_read(
            tree.path(),
            Recipe::new("compose.sandbox.yaml").unwrap(),
            observed(KNOWLEDGE_OVERLAY, 4, PROFILE),
        )
    };
    assert!(probe().is_some());
    put(
        tree.path(),
        "app/LaunchHost/Shadow.cs",
        "public static class Shadow { public static OptionsBuilder<T> AddOptions<T>(this IServiceCollection services) where T : class => new(services, \"ShadowedName\"); }",
    );
    assert!(probe().is_none());
}

#[test]
fn configuration_live_inherited_msbuild_policy_refuses_the_loader() {
    for file in [
        "app/Directory.Build.props",
        "app/Directory.Build.targets",
        "app/LaunchHost/Directory.Build.props",
        "app/LaunchHost/Directory.Build.targets",
        "Directory.Build.targets",
    ] {
        let tree = worktree(PROFILE);
        let probe = || {
            resolve_read(
                tree.path(),
                Recipe::new("compose.sandbox.yaml").unwrap(),
                observed(KNOWLEDGE_OVERLAY, 4, PROFILE),
            )
        };
        assert!(probe().is_some());
        put(
            tree.path(),
            file,
            "<Project><ItemGroup><Compile Include=\"../LaunchConfig/Shadow.cs\" /></ItemGroup></Project>",
        );
        assert!(probe().is_none(), "{file}");
    }
}
