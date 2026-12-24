// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{folder_browse::FolderListing, install_record::Locations};

fn portable_locations(program: &Path) -> Locations {
    let storage = program.join(".airk-portable");
    let text = |path: &Path| path.to_str().unwrap().to_owned();
    Locations {
        program: text(program),
        data: text(&storage.join("indexes")),
        state: text(&storage.join("control")),
        cache: text(&storage.join("cache")),
        logs: text(&storage.join("logs")),
    }
}

fn assert_portable_data(listing: &FolderListing, locations: &Locations) {
    let data = listing
        .entries
        .iter()
        .filter(|entry| entry.airk_location == Some(StorageLocationKind::Data))
        .collect::<Vec<_>>();
    assert_eq!(data.len(), 1, "one data location must be offered");
    assert_eq!(data[0].start, Some(FolderStart::AirkLocation));
    assert_eq!(data[0].path, shown(Path::new(&locations.data)));
}

#[test]
fn portable_folder_browse_marks_the_private_data_location() -> Result<()> {
    let directory = airk_host::test_support::tempdir()?;
    let root = directory.path().canonicalize()?;
    let locations = portable_locations(&root);
    let control = PathBuf::from(&locations.state);
    let listing = browse(&control, Some(locations.clone()), None, false, None)?;
    assert_portable_data(&listing, &locations);
    Ok(())
}

#[tokio::test]
async fn portable_folder_browse_returns_private_data_over_control() -> Result<()> {
    use super::super::{ControlMethod, ControlResponse, acquire_single_instance, run_resident};
    use airk_ipc::control::request_once;
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    let directory = airk_host::test_support::tempdir()?;
    let locations = portable_locations(&directory.path().canonicalize()?);
    let control = PathBuf::from(&locations.state);
    airk_ipc::endpoint::prepare_root(&control)?;
    let lease = Arc::new(acquire_single_instance(&control)?);
    let instance = airk_core::identity::Incarnation::from_bytes([0x81; 16]);
    let (log, _log_guard) = airk_host::service_logs::Log::start(control.clone(), instance);
    let started = Instant::now();
    let wait = airk_host::test_support::scaled_wait(Duration::from_secs(15));
    let request =
        |method| request_once(&control, method, env!("CARGO_PKG_VERSION"), Some(instance));
    let client = async {
        let mut observe = tokio::time::interval(Duration::from_millis(10));
        loop {
            observe.tick().await;
            if matches!(
                request(ControlMethod::Health).await,
                Ok(ControlResponse::Health { .. })
            ) {
                break;
            }
        }
        let response = request(ControlMethod::FolderBrowse {
            path: None,
            show_hidden: false,
            after: None,
        })
        .await;
        anyhow::ensure!(
            matches!(
                request(ControlMethod::Shutdown).await?,
                ControlResponse::Stopping
            ),
            "the private resident did not accept shutdown"
        );
        response
    };
    let resident = run_resident(
        Duration::from_secs(60),
        &lease,
        None,
        instance,
        &log,
        Some(locations.clone()),
        started,
    );
    let response = tokio::time::timeout(wait, async {
        tokio::pin!(resident);
        let response = tokio::select! {
            outcome = &mut resident => {
                outcome?;
                anyhow::bail!("the private resident ended before answering");
            }
            answer = client => answer?,
        };
        resident.await?;
        Ok::<_, anyhow::Error>(response)
    })
    .await??;
    let ControlResponse::FolderListing { listing } = response else {
        anyhow::bail!(
            "expected the folder starting list, got {}",
            serde_json::to_value(response)?
        );
    };
    assert_portable_data(&listing, &locations);
    Ok(())
}

fn found(name: &str, hidden: bool) -> Found {
    Found {
        name: name.into(),
        kind: FolderKind::Folder,
        hidden,
    }
}

#[test]
fn retained_edit_folders_refuse_direct_listing_without_exposing_breadcrumbs() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let base = PathBuf::from(shown(&owner.path().canonicalize()?));
    let archive = base.join(".AiRk/agent-edits/v1/private-transaction");
    std::fs::create_dir_all(&archive)?;
    for path in [base.join(".AiRk/agent-edits"), archive.clone()] {
        let error = folder(&path, &Marks::default(), true, None).unwrap_err();
        assert_eq!(
            super::super::storage::failure_code(&error, "other"),
            NOT_READABLE
        );
        assert!(!error.to_string().contains("private-transaction"));
    }
    assert!(starting_list(&Marks::default(), &[], Some(archive.clone())).is_err());
    let marks = Marks {
        data: Some(archive.clone()),
        ..Default::default()
    };
    assert!(starting_list(&marks, &[], None).is_err());
    assert!(archive.is_dir());
    Ok(())
}

#[test]
fn retained_edit_children_do_not_enter_folder_pages_or_continuations() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let base = PathBuf::from(shown(&owner.path().canonicalize()?)).join(".airk");
    std::fs::create_dir_all(base.join("agent-edits/v1/private-transaction"))?;
    std::fs::create_dir(base.join("cache"))?;
    for n in 0..MAX_FOLDER_ENTRIES + 2 {
        std::fs::create_dir(base.join(format!("asset{n:04}")))?;
    }
    let mut after = None;
    let mut listed = Vec::new();
    loop {
        let listing = folder(&base, &Marks::default(), true, after.as_deref())?;
        assert!(!listing.truncated);
        assert!(
            !listing
                .entries
                .iter()
                .any(|entry| entry.name == "agent-edits")
        );
        assert_ne!(listing.continuation.as_deref(), Some("agent-edits"));
        listed.extend(listing.entries.into_iter().map(|entry| entry.name));
        after = listing.continuation;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(listed.len(), MAX_FOLDER_ENTRIES + 3);
    assert!(listed.contains(&"cache".into()));
    assert!(folder(&base.join("cache"), &Marks::default(), true, None).is_ok());
    Ok(())
}

fn names(listing: &FolderListing) -> Vec<&str> {
    listing
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect()
}

#[test]
fn pages_order_by_folded_name_skip_hidden_and_continue_after_a_name() {
    let folders = vec![
        found("beta", false),
        found("Alpha", false),
        found(".git", true),
        found("gamma", false),
    ];
    let (page_one, next) = page(folders.clone(), false, None);
    let listed: Vec<_> = page_one.iter().map(|folder| folder.name.as_str()).collect();
    assert_eq!(listed, ["Alpha", "beta", "gamma"]);
    assert_eq!(next, None);
    let (with_hidden, _) = page(folders.clone(), true, None);
    assert_eq!(with_hidden[0].name, ".git");
    let (after, _) = page(folders, false, Some("beta"));
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].name, "gamma");
    let many = (0..MAX_FOLDER_ENTRIES + 5)
        .map(|n| found(&format!("f{n:04}"), false))
        .collect();
    let (first, next) = page(many, false, None);
    assert_eq!(first.len(), MAX_FOLDER_ENTRIES);
    assert_eq!(next.as_deref(), Some(first.last().unwrap().name.as_str()));
}

#[test]
fn marks_name_installation_locations_and_index_roots_by_compared_path() {
    let locations = Locations {
        program: "C:/AIRK Service/program".into(),
        data: "C:/AIRK Service/data/indexes".into(),
        state: "C:/AIRK Service/state/service".into(),
        cache: "C:/AIRK Service/cache/service".into(),
        logs: "C:/AIRK Service/logs/service".into(),
    };
    let marks = Marks::new(
        Some(&locations),
        vec![(
            "airk".into(),
            "D:/code/airk".into(),
            "C:/AIRK Service/data/indexes/airk".into(),
        )],
        true,
    );
    let (location, indexes) = marks.mark("C:/AIRK Service/data/indexes/");
    assert_eq!(location, Some(StorageLocationKind::Data));
    assert!(indexes.is_empty());
    let (_, indexes) = marks.mark("D:/code/airk");
    assert_eq!(indexes.len(), 1);
    assert_eq!(indexes[0].use_, FolderUse::IndexedRoot);
    let (_, indexes) = marks.mark("C:/AIRK Service/data/indexes/airk");
    assert_eq!(indexes[0].use_, FolderUse::IndexData);
    assert!(marks.mark("D:/code").1.is_empty());
    if cfg!(windows) {
        assert_eq!(key(r"\\?\D:\Code\AIRK\"), key("d:/code/airk"));
    }
}

#[test]
fn starting_drive_shortcuts_do_not_invoke_native_folder_observation() -> Result<()> {
    let drive = PathBuf::from(if cfg!(windows) { r"Z:\" } else { "/" });
    let listing = starting_list_with_check(
        &Marks::default(),
        std::slice::from_ref(&drive),
        None,
        |_| panic!("opaque OS drive inventory must not open or canonicalize a drive"),
    )?;
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].path, shown(&drive));
    assert_eq!(listing.entries[0].start, Some(FolderStart::Drive));
    assert!(listing.path.is_none());
    Ok(())
}

#[test]
fn starting_home_and_data_keep_native_privacy_checks_and_refusals() -> Result<()> {
    let home = PathBuf::from("/home/fictional");
    let data = PathBuf::from("/srv/fictional/indexes");
    let marks = Marks {
        data: Some(data.clone()),
        ..Default::default()
    };
    let mut observed = Vec::new();
    let listing = starting_list_with_check(&marks, &[], Some(home.clone()), |path| {
        observed.push(path.to_path_buf());
        Ok(())
    })?;
    assert_eq!(observed, [home.clone(), data.clone()]);
    assert_eq!(listing.entries.len(), 2);
    for refused in [home, data] {
        let error = starting_list_with_check(
            &marks,
            &[],
            Some(PathBuf::from("/home/fictional")),
            |path| {
                if path == refused.as_path() {
                    bail!(
                        "{NOT_READABLE}: private retained configuration folders cannot be listed"
                    );
                }
                Ok(())
            },
        )
        .unwrap_err();
        assert!(error.to_string().starts_with(NOT_READABLE));
    }
    Ok(())
}

#[test]
fn lexical_private_drive_names_refuse_without_native_observation() {
    let private = PathBuf::from("/.airk/agent-edits/v1/private-transaction");
    let error = starting_list_with_check(&Marks::default(), &[private], None, |_| {
        panic!("lexical private-path refusal must precede native observation")
    })
    .unwrap_err();
    assert!(error.to_string().starts_with(NOT_READABLE));
    assert!(!error.to_string().contains("private-transaction"));
}

#[test]
fn the_starting_list_offers_drives_home_and_the_data_location() {
    let locations = Locations {
        program: "/srv/airk/program".into(),
        data: "/srv/airk/data/indexes".into(),
        state: "/srv/airk/state".into(),
        cache: "/srv/airk/cache".into(),
        logs: "/srv/airk/logs".into(),
    };
    let marks = Marks::new(Some(&locations), Vec::new(), true);
    let listing = starting_list(
        &marks,
        &[PathBuf::from("/")],
        Some(PathBuf::from("/home/fictional")),
    )
    .unwrap();
    let starts: Vec<_> = listing.entries.iter().map(|entry| entry.start).collect();
    assert_eq!(
        starts,
        [
            Some(FolderStart::Drive),
            Some(FolderStart::Home),
            Some(FolderStart::AirkLocation)
        ]
    );
    assert_eq!(
        listing.entries[2].airk_location,
        Some(StorageLocationKind::Data)
    );
    assert_eq!(listing.entries[1].name, "fictional");
    assert!(listing.path.is_none() && listing.parent.is_none());
}

#[test]
fn a_folder_lists_folders_only_and_reports_its_place() -> Result<()> {
    let root = airk_host::test_support::tempdir()?;
    let base = root.path().canonicalize()?;
    let base = PathBuf::from(shown(&base));
    for name in ["alpha", "Beta", ".hidden"] {
        std::fs::create_dir(base.join(name))?;
    }
    std::fs::write(base.join("notes.txt"), "not listed")?;
    let marks = Marks::default();
    let listing = folder(&base, &marks, false, None)?;
    assert_eq!(names(&listing), ["alpha", "Beta"]);
    assert_eq!(listing.path.as_deref(), Some(shown(&base).as_str()));
    assert_eq!(listing.parent, parent(&base));
    assert_eq!(
        listing.breadcrumb.last().map(|crumb| crumb.path.as_str()),
        Some(shown(&base).as_str())
    );
    assert!(!listing.truncated && listing.continuation.is_none());
    let hidden = folder(&base, &marks, true, None)?;
    assert_eq!(names(&hidden), [".hidden", "alpha", "Beta"]);
    assert!(hidden.entries[0].hidden);
    Ok(())
}

#[test]
fn missing_files_and_relative_paths_answer_their_codes() -> Result<()> {
    let root = airk_host::test_support::tempdir()?;
    let base = root.path().canonicalize()?;
    std::fs::write(base.join("file.txt"), "x")?;
    let marks = Marks::default();
    let code = |path: &Path| {
        let error = folder(path, &marks, false, None).unwrap_err();
        super::super::storage::failure_code(&error, "other")
    };
    assert_eq!(code(&base.join("missing")), "folder_not_found");
    assert_eq!(code(&base.join("file.txt")), "folder_not_a_folder");
    assert_eq!(code(Path::new("relative/path")), "folder_path_not_absolute");
    Ok(())
}

#[test]
fn breadcrumbs_and_parents_stop_at_the_root() {
    if cfg!(windows) {
        let crumbs = crumbs(Path::new(r"D:\code\airk"));
        let steps: Vec<_> = crumbs.iter().map(|crumb| crumb.name.as_str()).collect();
        assert_eq!(steps, ["D:", "code", "airk"]);
        assert_eq!(crumbs[0].path, r"D:\");
        assert_eq!(parent(Path::new(r"D:\code")).as_deref(), Some(r"D:\"));
        assert_eq!(parent(Path::new(r"D:\")), None);
    } else {
        let crumbs = crumbs(Path::new("/srv/code"));
        let steps: Vec<_> = crumbs.iter().map(|crumb| crumb.name.as_str()).collect();
        assert_eq!(steps, ["/", "srv", "code"]);
        assert_eq!(parent(Path::new("/srv")).as_deref(), Some("/"));
        assert_eq!(parent(Path::new("/")), None);
    }
}

#[test]
fn a_folder_without_subfolders_lists_as_empty() -> Result<()> {
    let root = airk_host::test_support::tempdir()?;
    let base = PathBuf::from(shown(&root.path().canonicalize()?));
    std::fs::write(base.join("only-a-file.txt"), "x")?;
    let listing = folder(&base, &Marks::default(), false, None)?;
    assert!(listing.entries.is_empty() && listing.continuation.is_none());
    Ok(())
}
