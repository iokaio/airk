// SPDX-License-Identifier: Apache-2.0
use super::{Case, Status, common};
use airk_core::{
    agent_assist::{
        hook::{HookEventKind, prepare_prompt},
        settings::{self, Limit, SettingChange, SettingsApply},
    },
    service::{ControlMethod, ControlResponse},
};
use anyhow::{Result, ensure};
use serde::Serialize;
use std::time::{Duration, Instant};

pub(super) const GRADE_ENV: &str = "AIRK_BEARING_GRADE";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);

fn fact_switch(key: &str) -> bool {
    key.starts_with("hooks.facts.")
        && settings::specs()
            .iter()
            .any(|spec| spec.key == key && spec.limit == Limit::Flag)
}

fn declared_switch(case: &Case) -> Option<&str> {
    case.requires_setting
        .as_deref()
        .or(match (case.id.as_str(), case.subset.as_str()) {
            ("C2", _) => Some("hooks.facts.generatedOwner"),
            ("N2", "covering-test-link") => Some("hooks.facts.coveringTests"),
            _ => None,
        })
}

pub(super) fn scenario_switch<'a>(case: &'a Case, siblings: &[&'a Case]) -> Option<&'a str> {
    if let Some(key) = declared_switch(case) {
        return fact_switch(key).then_some(key);
    }
    // A held-out control can inherit a single unambiguous switch from its
    // case. This also works with a selected subset or scenario.
    let mut keys = siblings.iter().filter_map(|case| declared_switch(case));
    let first = keys.next()?;
    (keys.all(|key| key == first) && fact_switch(first)).then_some(first)
}

pub(super) fn configure(service: &common::Service, key: &str) -> Result<()> {
    ensure!(fact_switch(key), "unavailable replay fact switch");
    let ControlResponse::AgentSettings { document } = service.request_until(
        ControlMethod::AgentSettings {
            section: String::new(),
        },
        Instant::now() + COMMAND_TIMEOUT,
    )?
    else {
        anyhow::bail!("missing replay settings");
    };
    // Disable other hook facts, including the ordinary defaults, in this
    // one private service. Keep the native event settings and budgets.
    let changes = settings::specs()
        .into_iter()
        .filter(|spec| spec.key.starts_with("hooks.facts.") && spec.limit == Limit::Flag)
        .map(|spec| SettingChange {
            key: spec.key.into(),
            value: Some((spec.key == key).into()),
        })
        .collect();
    let response = service.request_until(
        ControlMethod::AgentSettingsApply {
            request: SettingsApply {
                expected_revision: document.revision,
                section: String::new(),
                changes,
                restore_all: false,
                remove_section: false,
            },
        },
        Instant::now() + COMMAND_TIMEOUT,
    )?;
    let ControlResponse::AgentSettings { document } = response else {
        anyhow::bail!("could not apply replay settings");
    };
    ensure!(
        document
            .entries
            .iter()
            .any(|entry| entry.key == key && entry.value.as_bool() == Some(true))
            && document
                .entries
                .iter()
                .filter(|entry| entry.key.starts_with("hooks.facts.") && entry.key != key)
                .all(|entry| entry.value.as_bool() == Some(false)),
        "replay switch isolation was not applied"
    );
    Ok(())
}

pub(super) fn prompt(service: &common::Service, cwd: &str, purpose: &str) -> Result<HookEventKind> {
    let prepared = prepare_prompt(purpose);
    let detectors = if prepared.has_candidates() {
        let ControlResponse::AgentHookPromptContext { detectors, .. } = service.request_until(
            ControlMethod::AgentHookPromptContext {
                cwd: cwd.into(),
                profile: None,
                budget_ms: 50,
            },
            Instant::now() + COMMAND_TIMEOUT,
        )?
        else {
            anyhow::bail!("missing replay prompt context");
        };
        detectors
    } else {
        Vec::new()
    };
    let (names, clues) = prepared.select(&detectors);
    Ok(HookEventKind::UserPromptSubmit { names, clues })
}

#[derive(Serialize)]
pub(super) struct CaseGrade {
    id: String,
    status: &'static str,
    scenarios: usize,
    pass: usize,
    fail: usize,
    unavailable: usize,
    open: usize,
    failed_scenarios: Vec<String>,
}

impl CaseGrade {
    pub(super) fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            status: "open",
            scenarios: 0,
            pass: 0,
            fail: 0,
            unavailable: 0,
            open: 0,
            failed_scenarios: Vec::new(),
        }
    }

    pub(super) fn record(&mut self, status: Status, public_key: &str, held_out_key: Option<&str>) {
        self.scenarios += 1;
        match status {
            Status::Pass => self.pass += 1,
            Status::Open => self.open += 1,
            Status::Unavailable => self.unavailable += 1,
            Status::Fail => {
                self.fail += 1;
                self.failed_scenarios
                    .push(held_out_key.unwrap_or(public_key).into());
            }
        }
    }

    pub(super) fn finish(mut self, status: Status) -> Self {
        self.status = status.name();
        self
    }
}

pub(super) fn report(rows: &[CaseGrade]) -> Result<()> {
    #[derive(Serialize)]
    struct Report<'a> {
        schema: &'static str,
        cases: &'a [CaseGrade],
    }
    let json = serde_json::to_string(&Report {
        schema: "airk.bearing.grade/1",
        cases: rows,
    })
    .map_err(|_| anyhow::anyhow!("could not produce replay report"))?;
    println!("BEARING_GRADE_REPORT {json}");
    Ok(())
}
