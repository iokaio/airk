// SPDX-License-Identifier: Apache-2.0
//! The scoped member adapter for the ordinary Find and Related owners.
use super::{CodeDeadline, Kernel, assist};
use airk_core::{
    agent_assist::tools::{AgentToolError, LineRange},
    combined_reads::{
        MemberAllocation,
        agent_evidence::{
            AgentCodeMemberRead, AgentCodeMemberRequest, AgentCodeRequest, agent_member_error,
        },
    },
    scoped_reads::ScopeReadRefused,
};
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};

pub(super) struct Capture {
    pub(super) allocation: MemberAllocation,
    pub(super) ranges: Vec<LineRange>,
    pub(super) source_check_limited: bool,
    pub(super) allow_path_target: bool,
}

impl Kernel {
    pub fn scoped_agent_code(
        &self,
        project: airk_core::service::ProjectBinding,
        request: AgentCodeMemberRequest,
        deadline: Instant,
    ) -> Result<AgentCodeMemberRead> {
        ensure!(self.scoped_read_fingerprint()?.is_some(), ScopeReadRefused);
        let selected = self.refresh_service_snapshot()?.for_scoped_read_request()?;
        selected.read_agent_code_member(project, request, deadline)
    }

    fn read_agent_code_member(
        &self,
        project: airk_core::service::ProjectBinding,
        request: AgentCodeMemberRequest,
        deadline: Instant,
    ) -> Result<AgentCodeMemberRead> {
        let unavailable = |code| AgentCodeMemberRead {
            result: agent_member_error(code),
            projection: None,
            indexed_ranges: Vec::new(),
            source_check_limited: false,
        };
        // An unqueried member can supply an independent observation of its
        // current publication without entering either evidence lookup.
        let Some(query) = request.query else {
            let projection = self.current_reader().ok().and_then(|read| {
                let token = crate::current::runtime::envelope(&read).ok()?.token;
                self.scoped_source_projection(project, token).ok()
            });
            return Ok(AgentCodeMemberRead {
                result: serde_json::Value::Null,
                projection,
                indexed_ranges: Vec::new(),
                source_check_limited: false,
            });
        };
        ensure!(request.allocation.admits_read(), ScopeReadRefused);
        let read = match super::find::reader(self) {
            Ok(read) => read,
            Err(error) => {
                let code = error
                    .downcast_ref::<AgentToolError>()
                    .map_or("member_observation_unavailable", |error| {
                        error.code.as_str()
                    });
                return Ok(unavailable(code));
            }
        };
        let token = crate::current::runtime::envelope(&read)?.token;
        if request
            .origin_publication
            .is_some_and(|expected| token != expected)
        {
            return Ok(unavailable("origin_publication_expired"));
        }
        drop(read);
        let deadline = CodeDeadline::member(deadline, request.allocation.deadline_ms);
        let settings = assist();
        let mut capture = Some(Capture {
            allocation: request.allocation,
            allow_path_target: request.allow_path_target,
            ranges: Vec::new(),
            source_check_limited: false,
        });
        let result = match query {
            AgentCodeRequest::FindCode(mut query) => {
                query.limit = Some(
                    request
                        .allocation
                        .limit
                        .min(settings.find_max_limit as usize),
                );
                let deadline = deadline.narrow(Duration::from_millis(settings.find_time_limit_ms));
                self.find_code_captured(&query, deadline, &mut capture)
                    .and_then(|reply| serde_json::to_value(reply).map_err(Into::into))
            }
            AgentCodeRequest::RelatedCode(query) => {
                let ceiling = query
                    .deadline_ms
                    .unwrap_or(settings.related_time_limit_ms)
                    .min(settings.related_max_deadline_ms);
                let deadline = deadline.narrow(Duration::from_millis(ceiling));
                self.related_code_captured(&query, deadline, &mut capture)
                    .and_then(|reply| serde_json::to_value(reply).map_err(Into::into))
            }
        };
        let mut result = match result {
            Ok(result) => result,
            Err(error) => {
                let code = error
                    .downcast_ref::<AgentToolError>()
                    .map_or("member_observation_unavailable", |error| {
                        error.code.as_str()
                    });
                return Ok(unavailable(code));
            }
        };
        let Some(observed) = result["revision"].as_str() else {
            return Ok(unavailable("source_projection_expired"));
        };
        if observed != token.to_string() {
            return Ok(unavailable("source_projection_expired"));
        }
        let projection = match self.scoped_source_projection(project, token) {
            Ok(projection) => projection,
            Err(_) => return Ok(unavailable("source_projection_expired")),
        };
        self.annotate_scoped_read(&mut result)?;
        airk_core::reply::ReplyDetail::annotate(&mut result, request.reply_detail);
        let capture = capture.expect("this execution has a provenance capture");
        Ok(AgentCodeMemberRead {
            result,
            projection: Some(projection),
            indexed_ranges: capture.ranges,
            source_check_limited: capture.source_check_limited,
        })
    }
}
