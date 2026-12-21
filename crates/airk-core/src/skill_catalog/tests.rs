// SPDX-License-Identifier: Apache-2.0
use super::{
    SkillCatalog, SkillNameRefused, catalog,
    generator::{Files, build, check, maintained, read_folder, read_sources, release_folder},
    parse,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs};

/// From the catalog table in docs/drastically-simplify/skills.md, by hand.
pub(super) const DESIGNED: [(&str, bool); 11] = [
    ("airk-navigate", true),
    ("airk-map-change", true),
    ("airk-requirements", true),
    ("airk-troubleshoot", false),
    ("airk-plan", true),
    ("airk-review", true),
    ("airk-test", false),
    ("airk-decide", false),
    ("airk-issue", false),
    ("airk-pr", false),
    ("airk-handoff", false),
];

fn edit(sources: &mut Files, change: impl FnOnce(&mut Value)) {
    let text = sources.get_mut("catalog.json").unwrap();
    let mut value: Value = serde_json::from_str(text).unwrap();
    change(&mut value);
    *text = value.to_string();
}

/// The sources with every skill offered, so that these tests do not depend on
/// which skills the present release holds back.
fn offered() -> Files {
    let mut sources = read_sources().unwrap();
    edit(&mut sources, |value| {
        for skill in value["skills"].as_array_mut().unwrap() {
            skill.as_object_mut().unwrap().remove("withheld");
        }
    });
    sources
}

fn read(release: &Files) -> SkillCatalog {
    SkillCatalog {
        release: env!("CARGO_PKG_VERSION"),
        skills: parse(&release["catalog.json"]).unwrap(),
    }
}

fn offer(catalog: &SkillCatalog) -> Vec<(&str, bool)> {
    let skills = catalog.skills.iter();
    skills
        .map(|skill| (skill.name.as_str(), skill.recommended))
        .collect()
}

#[test]
fn skill_release_matches_its_sources() {
    let built = build(&read_sources().unwrap()).unwrap();
    let folder = release_folder();
    if std::env::var_os("AIRK_WRITE_SKILL_CATALOG").as_deref() == Some("1".as_ref()) {
        for path in read_folder(&folder).unwrap().keys() {
            if !built.contains_key(path) {
                let path = folder.join(path);
                fs::remove_file(&path).unwrap();
                // This succeeds only for a folder that is now empty.
                for folder in path.ancestors().skip(1).take(2) {
                    let _ = fs::remove_dir(folder);
                }
            }
        }
        for (path, text) in &built {
            let path = folder.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }
    let present = read_folder(&folder).unwrap();
    assert_eq!(
        present.keys().collect::<Vec<_>>(),
        built.keys().collect::<Vec<_>>(),
        "release/ has missing or extra files: run this test with AIRK_WRITE_SKILL_CATALOG=1"
    );
    for (path, text) in &built {
        assert!(
            present[path] == *text,
            "{path} is out of date: run this test with AIRK_WRITE_SKILL_CATALOG=1"
        );
    }
    check(&present).unwrap();
}

#[test]
fn skill_catalog_has_the_designed_names_and_packages() {
    let maintained = maintained(&read_sources().unwrap());
    let all: Vec<_> = maintained
        .iter()
        .map(|(name, recommended, _)| (name.as_str(), *recommended))
        .collect();
    assert_eq!(all, DESIGNED);
    let shipped: Vec<_> = maintained
        .iter()
        .filter(|(_, _, withheld)| !withheld)
        .map(|(name, recommended, _)| (name.as_str(), *recommended))
        .collect();
    let catalog = catalog();
    assert_eq!(catalog.release, env!("CARGO_PKG_VERSION"));
    assert_eq!(offer(catalog), shipped);
    let disk = read_folder(&release_folder()).unwrap();
    for skill in &catalog.skills {
        for file in &skill.files {
            assert_eq!(
                disk[&format!("packages/{}/{}", skill.name, file.path)],
                file.text
            );
        }
    }
}

#[test]
fn skill_names_are_exact_and_never_paths() {
    let catalog = read(&build(&offered()).unwrap());
    assert_eq!(catalog.skill("airk-review").unwrap().title, "Review");
    for name in ["airk-reviews", "airk", "review", "airk-tools"] {
        assert_eq!(catalog.skill(name).unwrap_err(), SkillNameRefused::Unknown);
    }
    for name in [
        "",
        " airk-review",
        "Airk-Review",
        "airk_review",
        "airk-review/SKILL.md",
        "skills/airk-review",
        "skills\\airk-review",
        "..",
        "../airk-review",
        "C:\\skills",
        "airk-review\n",
        "-airk",
        "airk-",
        &"a".repeat(65),
    ] {
        assert_eq!(catalog.skill(name).unwrap_err(), SkillNameRefused::Invalid);
    }
    assert_eq!(SkillNameRefused::Invalid.code(), "skill_name_invalid");
    assert_eq!(SkillNameRefused::Unknown.code(), "skill_name_unknown");
}

#[test]
fn skill_listing_leaves_out_guides_and_file_contents() {
    let listing = serde_json::to_value(read(&build(&offered()).unwrap())).unwrap();
    assert_eq!(listing["release"], env!("CARGO_PKG_VERSION"));
    let review = listing["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|skill| skill["name"] == "airk-review")
        .unwrap();
    let keys = |value: &Value| -> BTreeSet<String> {
        value.as_object().unwrap().keys().cloned().collect()
    };
    let set = |names: &[&str]| names.iter().map(ToString::to_string).collect();
    assert_eq!(
        keys(review),
        set(&[
            "name",
            "title",
            "group",
            "recommended",
            "summary",
            "description",
            "example",
            "requirements",
            "files"
        ])
    );
    assert_eq!(keys(&review["files"][0]), set(&["path", "bytes", "sha256"]));
    assert_eq!(
        review["requirements"]["tools"],
        json!(["search", "map_change", "related_code", "read_source"])
    );
}

fn refusal(change: impl FnOnce(&mut Files)) -> String {
    let mut sources = offered();
    change(&mut sources);
    match build(&sources) {
        Ok(_) => panic!("the generator accepted a faulty source"),
        Err(error) => format!("{error:#}"),
    }
}

fn append(path: &str, text: &str) -> impl FnOnce(&mut Files) {
    move |sources| sources.get_mut(path).unwrap().push_str(text)
}

#[test]
fn skill_generator_refuses_text_that_does_not_stand_alone() {
    const GUIDE: &str = "guides/airk-review.md";
    for (text, reason) in [
        (
            "\nSee [plan](../airk-plan/SKILL.md).\n",
            "an address outside",
        ),
        ("\nSee [notes](references/notes.md).\n", "a link or HTML"),
        ("\nSee [site](https://example.com).\n", "an address outside"),
        ("\nSee [the plan][other].\n", "a link or HTML"),
        ("\n[other]: notes.md\n", "a link or HTML"),
        ("\nSee <a href=\"x\">this</a>.\n", "a link or HTML"),
        ("\nSee &#91;x](y).\n", "a link or HTML"),
        ("\nSee \\[x](y).\n", "an escape"),
        ("\nSee !{{calling-airk}}.\n", "an image"),
        ("\n~~~\nrm x\n~~~\n", "a code block in"),
        ("\nA stray ` hides [x](y).\n", "unbalanced code"),
        ("\nA ``[x](y)`` span.\n", "unbalanced code"),
        ("\nSee https://example.com.\n", "an address outside"),
        ("\nSee www.example.com.\n", "an address outside"),
        ("\nThen use airk-plan.\n", "names \"airk-plan\""),
        ("\nAsk another agent.\n", "names \"another agent\""),
        ("\nStart a Peer.\n", "names \"peer\""),
        ("\nRun `airk editor agents`.\n", "not a public command"),
        ("\nCall `find_code`.\n", "not a public tool"),
        ("\n```\nrm x\n```\n", "a code block"),
        ("\nRead {{nothing}}.\n", "nothing does not exist"),
        ("\n## Steps\n", "missing or repeated"),
    ] {
        let found = refusal(append(GUIDE, text));
        assert!(found.contains(reason), "{text:?} gave {found}");
    }
    let long = "x".repeat(7_000);
    assert!(refusal(append(GUIDE, &long)).contains("do not fit one reply"));
    let found = refusal(|sources| {
        let text = sources.get_mut(GUIDE).unwrap();
        *text = text.replace("**Limit: ", "**About ");
    });
    assert!(found.contains("a limit of reads"), "{found}");
    // The neighboring cases: a word that only contains a refused one, brackets
    // inside code, and a second generated link. The guide has room for them.
    let mut sources = offered();
    append(
        "guides/airk-map-change.md",
        "\nThe gap appeared in `airk map`, at `fields[1]`. Read {{calling-airk}}.\n",
    )(&mut sources);
    let release = build(&sources).unwrap();
    let link = "Read [Calling AIRK](references/calling-airk.md).";
    assert!(release["packages/airk-map-change/SKILL.md"].contains(link));
}

#[test]
fn skill_generator_refuses_incomplete_sources() {
    let edit = |change: fn(&mut Value)| move |sources: &mut Files| edit(sources, change);
    for (found, reason) in [
        (
            refusal(|sources| {
                sources.remove("guides/airk-review.md");
            }),
            "guides/airk-review.md is missing",
        ),
        (
            refusal(|sources| {
                sources.insert("guides/airk-extra.md".into(), "# Extra\n".into());
            }),
            "unused sources",
        ),
        (
            refusal(edit(|value| {
                value["skills"][1] = value["skills"][0].clone()
            })),
            "listed more than once",
        ),
        (
            refusal(edit(|value| {
                value["skills"][0]["description"] = "Use it: now".into();
            })),
            "not plain front matter",
        ),
        (
            refusal(edit(|value| value["skills"][0]["withheld"] = "".into())),
            "withheld without a reason",
        ),
        (
            refusal(edit(|value| {
                value["skills"][0]["inputs"][0] = "x".repeat(9_000).into();
            })),
            "do not fit one reply",
        ),
        (
            refusal(edit(|value| value["skills"][0]["inputs"][0] = 7.into())),
            "expected a string",
        ),
        (
            refusal(edit(|value| value["skills"][0]["inputs"][0] = " ".into())),
            "a required input is not a text",
        ),
        (
            refusal(edit(|value| {
                value["skills"][0]["inputs"][0] = "The plan from airk-plan".into();
            })),
            "airk-navigate: inputs: the text names \"airk-plan\"",
        ),
        (
            refusal(edit(|value| {
                value["skills"][0]["summary"] = "Run before airk-plan".into();
            })),
            "airk-navigate: summary: the text names \"airk-plan\"",
        ),
        (
            refusal(edit(|value| {
                value["skills"][0]["summary"] = "See [the plan][other]".into();
            })),
            "airk-navigate: summary: a link or HTML",
        ),
        (
            refusal(edit(|value| {
                value["skills"][0]["inputs"][0] = "[other]: notes.md".into();
            })),
            "airk-navigate: inputs: a link or HTML",
        ),
    ] {
        assert!(found.contains(reason), "expected {reason}, got {found}");
    }
}

#[test]
fn skill_held_back_by_one_entry_is_in_no_output() {
    let recommended = [
        ("airk-navigate", true),
        ("airk-map-change", true),
        ("airk-requirements", true),
        ("airk-plan", true),
        ("airk-review", true),
    ];
    // Every guide that uses the writing part is held back.
    let no_drafts = [
        ("airk-navigate", true),
        ("airk-map-change", true),
        ("airk-requirements", true),
        ("airk-troubleshoot", false),
        ("airk-review", true),
        ("airk-test", false),
    ];
    for kept in [&recommended[..], &no_drafts[..]] {
        let is_held = |name: &str| kept.iter().all(|(known, _)| *known != name);
        let mut sources = offered();
        edit(&mut sources, |value| {
            for skill in value["skills"].as_array_mut().unwrap() {
                if is_held(skill["name"].as_str().unwrap()) {
                    skill["withheld"] = "Its behavior case has not passed.".into();
                }
            }
        });
        let release = build(&sources).unwrap();
        let catalog = read(&release);
        assert_eq!(offer(&catalog), kept);
        for (name, _) in DESIGNED.iter().filter(|(name, _)| is_held(name)) {
            assert_eq!(catalog.skill(name).unwrap_err(), SkillNameRefused::Unknown);
            assert!(release.iter().all(|(path, text)| {
                !path.contains(&format!("/{name}/")) && !text.contains(name)
            }));
        }
        // A part that no maintained guide uses is still an error.
        sources.insert("common/extra.md".into(), "# Extra\n\nText.\n".into());
        let error = build(&sources).unwrap_err().to_string();
        assert!(error.contains("unused sources"), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn skill_release_refuses_an_executable_file() {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("airk-skill-mode-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let file = folder.join("SKILL.md");
    fs::write(&file, "# Skill\n").unwrap();
    let mut found = Vec::new();
    for mode in [0o644, 0o755] {
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        found.push(read_folder(&folder).map_err(|error| error.to_string()));
    }
    fs::remove_dir_all(&folder).unwrap();
    assert_eq!(found[0].as_ref().unwrap()["SKILL.md"], "# Skill\n");
    assert!(found[1].as_ref().unwrap_err().contains("is executable"));
}

#[test]
fn skill_release_check_refuses_outputs_that_disagree() {
    let good = build(&offered()).unwrap();
    let refused = |change: &dyn Fn(&mut Files)| {
        let mut release = good.clone();
        change(&mut release);
        format!("{:#}", check(&release).unwrap_err())
    };
    let manifest = |release: &mut Files, change: &dyn Fn(&mut Value)| {
        let text = release.get_mut("catalog.json").unwrap();
        let mut value: Value = serde_json::from_str(text).unwrap();
        change(&mut value);
        *text = value.to_string();
    };
    const SKILL: &str = "packages/airk-test/SKILL.md";
    for (found, reason) in [
        (
            refused(&|release| {
                release.remove(SKILL);
            }),
            "listed and missing",
        ),
        (
            refused(&|release| {
                release.insert("packages/airk-test/run.ps1".into(), "exit\n".into());
            }),
            "files and manifest differ",
        ),
        (
            refused(&|release| {
                release.insert("packages/airk-new/SKILL.md".into(), "# New\n".into());
            }),
            "files and manifest differ",
        ),
        (
            refused(&|release| release.get_mut(SKILL).unwrap().push('\n')),
            "differs from the manifest",
        ),
        (
            refused(&|release| {
                manifest(release, &|value| {
                    value["skills"].as_array_mut().unwrap().pop();
                });
            }),
            "files and manifest differ",
        ),
        (
            refused(&|release| {
                manifest(release, &|value| {
                    value["skills"][0]["files"][0]["sha256"] = "0".repeat(64).into();
                });
            }),
            "wrong digest",
        ),
        (
            refused(&|release| {
                manifest(release, &|value| {
                    let guide = value["skills"][0]["guide"].as_str().unwrap();
                    value["skills"][0]["guide"] = guide.replace("- **Read only.**", "- ").into();
                });
            }),
            "the guide lacks",
        ),
        (
            refused(&|release| {
                manifest(release, &|value| {
                    value["skills"][0]["requirements"]["inputs"][0] = 7.into();
                });
            }),
            "a required input is not a text",
        ),
    ] {
        assert!(found.contains(reason), "expected {reason}, got {found}");
    }
}
