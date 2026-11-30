// SPDX-License-Identifier: Apache-2.0
use super::*;

const BASE: &str = r#"name: local-fixture
services:
  web:
    image: synthetic-web:local
    environment:
      ASPNETCORE_ENVIRONMENT: Production
  migrate:
    command: ["--Knowledge:AllowLocalHttp=true"]
    environment:
      Knowledge__AllowLocalHttp: "true"
"#;
const ACCOUNTS: &str = r#"services:
  web:
    environment:
      Identity__LocalTesting: "true"
      Kestrel__Certificates__Default__Password: "SYNTHETIC_PASSWORD_CANARY"
"#;
const INTEGRATION: &str = r#"services:
  web:
    environment:
      Knowledge__BackendUrl: "http://warehouse:8080"
  warehouse:
    environment:
      ORCHARD_TOKEN_SECRET: "SYNTHETIC_TOKEN_CANARY"
"#;
const PROFILE: &str = r#"# Ordered after the base, accounts and integration files.
services:
  web:
    environment:
      Knowledge__AllowLocalHttp: "true"
"#;
const PROFILE_WITH_ARGS: &str = r#"services:
  web:
    environment:
      Knowledge__AllowLocalHttp: 'true'
    command: ["--Knowledge:AllowLocalHttp=false", '--Token=ARGV_CANARY']
"#;
const PRIVATE: &str = r#"services:
  web:
    image: synthetic-web:local
    environment:
      SecretsDirectory: /run/example/config
      Knowledge__AllowLocalHttp: "false"
      ConnectionStrings__App: "PRIVATE_PASSWORD_CANARY"
    volumes:
      - ${OPERATOR_MOUNT_CANARY}:/run/example/config:ro
"#;

fn doc<'a>(path: &'a str, text: &'a str) -> Document<'a> {
    Document { path, text }
}

fn overlays(last: &str) -> [Document<'_>; 4] {
    [
        doc("launches/compose.base.yaml", BASE),
        doc("launches/compose.identity.yaml", ACCOUNTS),
        doc("launches/compose.extra.yaml", INTEGRATION),
        doc("launches/compose.sandbox.yaml", last),
    ]
}

fn fixture<'a>(files: &'a [Document<'a>]) -> Launch<'a> {
    Launch {
        service: "web",
        application: "Synthetic.Web.dll",
        files,
        image: Some(ImageDefaults {
            reference: "synthetic-web:local",
            dotnet_entrypoint: true,
            empty_command: true,
            requires_root_dockerfile: false,
        }),
        mounts: Presence::Unobserved,
        directory: None,
        user_secrets: Presence::RuledOut,
        app_named_json: Presence::RuledOut,
        host_fallback: Presence::RuledOut,
        environment_json: Input::Absent,
        appsettings: Input::Observed(doc(
            "src/Web/appsettings.json",
            "{\n  \"Knowledge\": {\n    \"AllowLocalHttp\": false\n  }\n}",
        )),
        property_default: Location {
            path: "src/KnowledgeSettings.cs",
            line: 16,
        },
    }
}

fn value(provider: Provider, path: &str, line: usize, value: bool) -> Assignment<'_> {
    Assignment {
        provider,
        at: Location { path, line },
        value,
    }
}

fn has_blocker(actual: &Outcome<'_>, expected: Blocker) {
    assert!(
        matches!(actual, Outcome::Conditional { blockers, .. } if blockers.contains(&expected)),
        "{expected:?} missing from {actual:?}"
    );
}

#[test]
fn application_argv_overrides_the_selected_compose_assignment() {
    let files = overlays(PROFILE_WITH_ARGS);
    assert_eq!(
        resolve(&fixture(&files)),
        Outcome::VerifiedWinner(value(
            Provider::Arguments,
            "launches/compose.sandbox.yaml",
            5,
            false
        ))
    );
}

#[test]
fn verified_profile_assignment_overrides_json_and_property_default() {
    let files = overlays(PROFILE);
    assert_eq!(
        resolve(&fixture(&files)),
        Outcome::VerifiedProfile(value(
            Provider::Environment,
            "launches/compose.sandbox.yaml",
            5,
            true
        ))
    );
}

#[test]
fn external_mount_preserves_private_configured_value_conditionally() {
    let files = [doc("launches/compose.operator.yaml", PRIVATE)];
    let result = resolve(&fixture(&files));
    assert_eq!(
        result,
        Outcome::Conditional {
            configured: Some(value(
                Provider::Environment,
                "launches/compose.operator.yaml",
                6,
                false
            )),
            blockers: BTreeSet::from([Blocker::Mounts, Blocker::KeyPerFile]),
        }
    );
    assert!(result.render("fixture").contains("key-per-file"));
}

#[test]
fn sibling_launch_uses_its_own_assignment_and_merge_order() {
    let files = [
        doc("launches/compose.base.yaml", BASE),
        doc("launches/compose.sandbox.yaml", PROFILE),
        doc(
            "deploy/compose.sibling.yaml",
            "services:\n  web:\n    environment:\n      Knowledge__AllowLocalHttp: false\n",
        ),
    ];
    assert_eq!(
        resolve(&fixture(&files)),
        Outcome::VerifiedProfile(value(
            Provider::Environment,
            "deploy/compose.sibling.yaml",
            4,
            false
        ))
    );
}

#[test]
fn reader_accepts_mapping_comments_and_single_line_flow_argv() {
    let files = overlays(
        r#"
services: # the service boundary
  web:
    entrypoint: [dotnet, "Synthetic.Web.dll"] # literal argv
    environment:
      'Knowledge__AllowLocalHttp': "true" # permits that value
      "UNRELATED_CANARY": 'safe # punctuation, it''s text'
    command: [--Knowledge:AllowLocalHttp=false, '--Other=comma, inside quotes']
"#,
    );
    assert_eq!(
        resolve(&fixture(&files)),
        Outcome::VerifiedWinner(value(
            Provider::Arguments,
            "launches/compose.sandbox.yaml",
            8,
            false
        ))
    );
}

#[test]
fn reader_accepts_block_argv_and_environment_list() {
    let files = overlays(
        r#"services:
  web:
    environment:
      - "KNOWLEDGE__ALLOWLOCALHTTP=true"
      - 'UNRELATED=SYNTHETIC_TOKEN_CANARY'
    entrypoint:
      - dotnet
      - 'Synthetic.Web.dll'
    command:
      - "--knowledge:allowlocalhttp"
      - false
"#,
    );
    let result = resolve(&fixture(&files));
    assert_eq!(
        result,
        Outcome::VerifiedWinner(value(
            Provider::Arguments,
            "launches/compose.sandbox.yaml",
            10,
            false
        ))
    );

    let files = overlays(
        "services:\n  web:\n    command: []\n    environment:\n      - 'knowledge__allowlocalhttp=true'\n",
    );
    assert_eq!(
        resolve(&fixture(&files)),
        Outcome::VerifiedProfile(value(
            Provider::Environment,
            "launches/compose.sandbox.yaml",
            5,
            true
        ))
    );
}

#[test]
fn missing_or_neighbor_services_do_not_supply_the_web_key() {
    let files = [doc("launches/compose.base.yaml", BASE)];
    assert_eq!(
        resolve(&fixture(&files)),
        Outcome::VerifiedWinner(value(
            Provider::AppSettings,
            "src/Web/appsettings.json",
            3,
            false
        ))
    );
    let mut launch = fixture(&files);
    launch.service = "not-present";
    has_blocker(&resolve(&launch), Blocker::MissingService);
}

#[test]
fn refuses_unsupported_yaml_and_compose_inputs() {
    let cases = [
        (
            "services:\n  web:\n    environment: &shared\n      Knowledge__AllowLocalHttp: true\n",
            Blocker::YamlExtension,
        ),
        (
            "services:\n  web:\n    environment: *shared\n",
            Blocker::YamlExtension,
        ),
        (
            "services:\n  web:\n    environment:\n      <<: *shared\n",
            Blocker::YamlExtension,
        ),
        (
            "services:\n  web:\n    command: !override []\n",
            Blocker::YamlExtension,
        ),
        (
            "services: {web: {environment: {Knowledge__AllowLocalHttp: true}}}\n",
            Blocker::FlowMapping,
        ),
        (
            "services:\n  web:\n    environment:\n      Knowledge__AllowLocalHttp: >-\n        true\n",
            Blocker::MultilineScalar,
        ),
        (
            "services:\n  web:\n    environment:\n      Knowledge__AllowLocalHttp: \"tr\n        ue\"\n",
            Blocker::MultilineScalar,
        ),
        (
            "services:\n\tweb:\n    environment:\n",
            Blocker::Indentation,
        ),
        (
            "services:\n  web:\n    environment:\n      Knowledge__AllowLocalHttp: true\n     command: []\n",
            Blocker::Indentation,
        ),
        (
            "services:\n  web:\n    env_file: web.env\n",
            Blocker::EnvFile,
        ),
        (
            "services:\n  web:\n    extends:\n      service: other\n",
            Blocker::ExternalCompose,
        ),
        ("include:\n  - external.yaml\n", Blocker::ExternalCompose),
        (
            "services:\n  web:\n    environment:\n      Knowledge__AllowLocalHttp: ${SETTING_CANARY}\n",
            Blocker::Interpolation,
        ),
        (
            "services:\n  web:\n    environment:\n      - ${ENVIRONMENT_ENTRY_CANARY}\n",
            Blocker::Interpolation,
        ),
        (
            "services:\n  web:\n    environment:\n      Knowledge__AllowLocalHttp:\n",
            Blocker::Interpolation,
        ),
        (
            "services:\n  web:\n    command: [\"${ARGV_CANARY}\"]\n",
            Blocker::Interpolation,
        ),
        (
            "services:\n  web:\n    provider:\n      type: injected\n",
            Blocker::UnsupportedServiceField,
        ),
        (
            "services:\n  web:\n    command: dotnet Synthetic.Web.dll\n",
            Blocker::ComposeStructure,
        ),
        ("---\nservices:\n  web:\n", Blocker::ComposeStructure),
    ];
    for (text, expected) in cases {
        let files = [
            doc("launches/compose.base.yaml", BASE),
            doc("deploy/override.yaml", text),
        ];
        has_blocker(&resolve(&fixture(&files)), expected);
    }
}

#[test]
fn duplicate_and_case_variant_keys_do_not_choose_a_winner() {
    let cases = [
        "services:\n  web:\n    environment:\n      Knowledge__AllowLocalHttp: true\n      Knowledge__AllowLocalHttp: false\n",
        "services:\n  web:\n    environment:\n      Knowledge__AllowLocalHttp: true\n      KNOWLEDGE__ALLOWLOCALHTTP: false\n",
        "services:\n  web:\n    environment:\n      - Knowledge__AllowLocalHttp=true\n      - Knowledge__AllowLocalHttp=false\n",
        "services:\n  web:\n    environment:\n      - Knowledge__AllowLocalHttp=true\n      - knowledge:allowlocalhttp=false\n",
        "services:\n  web:\n    command: []\n    command: [--Knowledge:AllowLocalHttp=false]\n",
        "services:\n  web:\n    command: [--Knowledge:AllowLocalHttp=true, --knowledge:allowlocalhttp=false]\n",
    ];
    for overlay in cases {
        let files = overlays(overlay);
        has_blocker(&resolve(&fixture(&files)), Blocker::DuplicateKey);
    }
    let files = [
        doc("launches/compose.base.yaml", BASE),
        doc("deploy/profile.yaml", PROFILE),
        doc(
            "deploy/sibling.yaml",
            "services:\n  web:\n    environment:\n      KNOWLEDGE__ALLOWLOCALHTTP: false\n",
        ),
    ];
    has_blocker(&resolve(&fixture(&files)), Blocker::DuplicateKey);
}

#[test]
fn rejects_over_budget_inputs_without_reporting_a_winner() {
    let same = doc("launches/compose.base.yaml", BASE);
    let mut count = vec![same; MAX_PATHS + 1];
    count[1] = doc("deploy/profile.yaml", PROFILE);
    has_blocker(&resolve(&fixture(&count)), Blocker::PathLimit);

    let huge = format!("#{}", ".".repeat(MAX_FILE_BYTES));
    let files = [
        same,
        doc("deploy/profile.yaml", PROFILE),
        doc("deploy/huge.yaml", &huge),
    ];
    let result = resolve(&fixture(&files));
    has_blocker(&result, Blocker::FileLimit);
    assert!(
        result
            .render("fixture")
            .contains("sets Knowledge:AllowLocalHttp to true")
    );

    let large = format!("#{}", ".".repeat(MAX_FILE_BYTES - 1));
    let files = [
        same,
        doc("deploy/profile.yaml", PROFILE),
        doc("deploy/first.yaml", &large),
        doc("deploy/second.yaml", &large),
        doc("deploy/third.yaml", &large),
        doc("deploy/fourth.yaml", &large),
    ];
    has_blocker(&resolve(&fixture(&files)), Blocker::TotalLimit);
}

#[test]
fn key_per_file_wins_over_argv_and_proved_absence_allows_argv() {
    let files = overlays(
        "services:\n  web:\n    command: [--Knowledge:AllowLocalHttp=false, --SecretsDirectory=/config]\n",
    );
    let mut launch = fixture(&files);
    launch.directory = Some(Directory {
        selector: "/config",
        setting_file: Input::Observed(doc("fixtures/config/Knowledge__AllowLocalHttp", "true\n")),
    });
    assert_eq!(
        resolve(&launch),
        Outcome::VerifiedWinner(value(
            Provider::KeyPerFile,
            "fixtures/config/Knowledge__AllowLocalHttp",
            1,
            true
        ))
    );
    launch.directory.as_mut().unwrap().setting_file = Input::Absent;
    assert_eq!(
        resolve(&launch),
        Outcome::VerifiedWinner(value(
            Provider::Arguments,
            "launches/compose.sandbox.yaml",
            3,
            false
        ))
    );
}

#[test]
fn considers_json_order_and_smaller_framework_sources() {
    let files = [doc("launches/compose.base.yaml", BASE)];
    let mut launch = fixture(&files);
    launch.environment_json = Input::Observed(doc(
        "src/Web/appsettings.Production.json",
        "{\n  \"Knowledge:AllowLocalHttp\": \"true\"\n}",
    ));
    assert_eq!(
        resolve(&launch),
        Outcome::VerifiedWinner(value(
            Provider::EnvironmentJson,
            "src/Web/appsettings.Production.json",
            2,
            true
        ))
    );
    launch.user_secrets = Presence::Unobserved;
    launch.app_named_json = Presence::Unobserved;
    launch.host_fallback = Presence::Unobserved;
    let result = resolve(&launch);
    for blocker in [
        Blocker::UserSecrets,
        Blocker::AppNamedJson,
        Blocker::HostFallback,
    ] {
        has_blocker(&result, blocker);
    }
    launch.environment_json = Input::Unobserved;
    has_blocker(&resolve(&launch), Blocker::EnvironmentJson);

    let mut launch = fixture(&files);
    launch.appsettings = Input::Absent;
    assert_eq!(
        resolve(&launch),
        Outcome::VerifiedWinner(value(
            Provider::PropertyDefault,
            "src/KnowledgeSettings.cs",
            16,
            false
        ))
    );

    launch.appsettings = Input::Observed(doc(
        "src/Web/appsettings.json",
        "{\"Knowledge\":{\"AllowLocalHttp\":true},\"knowledge:allowlocalhttp\":false}",
    ));
    has_blocker(&resolve(&launch), Blocker::DuplicateKey);
}

#[test]
fn looks_up_secrets_directory_before_accepting_a_lower_assignment() {
    let files = overlays(PROFILE);
    let mut launch = fixture(&files);
    launch.appsettings = Input::Observed(doc(
        "src/Web/appsettings.json",
        "{\"SecretsDirectory\": \"/runtime/config\"}",
    ));
    has_blocker(&resolve(&launch), Blocker::KeyPerFile);
    launch.image = None;
    has_blocker(&resolve(&launch), Blocker::ImageDefaults);
}

#[test]
fn incomplete_compose_inputs_keep_the_best_observed_profile_value() {
    let files = [
        doc("launches/compose.base.yaml", BASE),
        doc(
            "deploy/argv.yaml",
            "services:\n  web:\n    command: [\"${EXTRA_ARGS:?ARGS_REQUIRED_CANARY}\"]\n",
        ),
        doc("launches/compose.sandbox.yaml", PROFILE),
    ];
    let result = resolve(&fixture(&files));
    assert_eq!(
        result,
        Outcome::Conditional {
            configured: Some(value(
                Provider::Environment,
                "launches/compose.sandbox.yaml",
                5,
                true,
            )),
            blockers: BTreeSet::from([Blocker::Interpolation]),
        }
    );
    assert!(!result.render("fixture").contains("CANARY"));
}

#[test]
fn rendered_results_contain_only_allowed_values_and_locations() {
    let files = overlays(PROFILE_WITH_ARGS);
    let winner = resolve(&fixture(&files)).render("fixture");
    let files = overlays(PROFILE);
    let profile = resolve(&fixture(&files)).render("fixture");
    let files = [doc("launches/compose.operator.yaml", PRIVATE)];
    let conditional = resolve(&fixture(&files)).render("fixture");
    let files = overlays(
        "services:\n  web:\n    environment:\n      Knowledge__AllowLocalHttp: TARGET_SECRET_CANARY\n",
    );
    let invalid = resolve(&fixture(&files));
    has_blocker(&invalid, Blocker::InvalidValue);
    for rendered in [winner, profile, conditional, invalid.render("fixture")] {
        assert!(rendered.contains(KEY));
        assert!(!rendered.contains("CANARY"), "{rendered}");
        assert!(!rendered.contains("/run/example/config"), "{rendered}");
    }
}

#[test]
fn environment_locations_stops_with_the_callers_scan() {
    use crate::service_runtime::agent_hooks::budget::{ScanBudget, ScanLimits, StopToken};
    use std::sync::atomic::{AtomicBool, Ordering};

    let content = "services:\n  web:\n    environment:\n      QUEUE_MODE: buffered\n";
    let cancelled = AtomicBool::new(false);
    let scan = ScanBudget::new(
        StopToken::new(&cancelled, None),
        ScanLimits {
            matches: 4096,
            bytes: 4096,
        },
    );

    assert_eq!(
        environment_locations("compose.yaml", content, "QUEUE_MODE", &scan),
        Ok(vec![4])
    );
    cancelled.store(true, Ordering::Relaxed);
    assert_eq!(
        environment_locations("compose.yaml", content, "QUEUE_MODE", &scan),
        Err(Blocker::TotalLimit.name())
    );
}
