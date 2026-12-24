// SPDX-License-Identifier: Apache-2.0
//! One folder's part of a folder tree page, from its published files.
use crate::Kernel;
use airk_core::{
    location_tree::{LocationTreeMember, LocationTreeMemberReply, TreeBuilder},
    scoped_reads::ScopeReadRefused,
};
use airk_store::current::postings::Lookup;
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};

/// When to stop counting, so that the page still has time to reach the caller.
pub(crate) fn stop(now: Instant, deadline: Instant) -> Instant {
    let left = deadline.saturating_duration_since(now);
    now + left - (left / 10).min(Duration::from_secs(2))
}

impl Kernel {
    pub fn scoped_location_tree(
        &self,
        project: airk_core::service::ProjectBinding,
        member: &LocationTreeMember,
        deadline: Instant,
    ) -> Result<LocationTreeMemberReply> {
        ensure!(
            self.scoped_read_fingerprint()?.is_some()
                && self.scoped_index_id() == Some(member.index_id),
            ScopeReadRefused
        );
        let selected = self.refresh_service_snapshot()?.for_scoped_read_request()?;
        if selected.current_scope()?.is_none() {
            return Ok(LocationTreeMemberReply::Unpublished);
        }
        selected.location_tree_part(project, member, deadline)
    }

    fn location_tree_part(
        &self,
        project: airk_core::service::ProjectBinding,
        member: &LocationTreeMember,
        deadline: Instant,
    ) -> Result<LocationTreeMemberReply> {
        let stop = stop(Instant::now(), deadline);
        let read = self.current_reader()?;
        let revision = crate::current::runtime::envelope(&read)?.token;
        // The session names the admitted roots of this member, which may be
        // fewer than the folder has. Each must be registered with exactly the
        // aliases this publication spells. A change of sources moves the
        // catalog before its first scan.
        let projection = self.scoped_source_projection(project, revision)?;
        ensure!(
            projection.sources.iter().all(|source| {
                member.roots.iter().any(|root| {
                    root.source_root_id == source.source_root_id
                        && root.aliases.len() == source.aliases.len()
                        && root
                            .aliases
                            .iter()
                            .all(|alias| source.aliases.contains(alias))
                })
            }),
            ScopeReadRefused
        );
        let boundaries = read.source_boundaries()?;
        // Rows come from files the read allows. A roster names directories
        // too, so each gap name must pass the same source authority.
        let mut tree = TreeBuilder::new(member, &boundaries)?
            .show_gaps_where(|directory| read.accepts_directory(directory));
        // The first directory past the bound ends the walk.
        let walked = read.walk_paths(
            Lookup::Files,
            "",
            move || Instant::now() >= stop,
            |path, _| {
                tree.push(path)?;
                Ok(!tree.full())
            },
        );
        // Time that ended the walk leaves the part incomplete, not refused.
        let complete = match walked {
            Ok(_) => true,
            Err(_) if Instant::now() >= stop => false,
            Err(error) => return Err(error),
        };
        tree.finish(revision, complete)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_read_stops_before_its_deadline_and_never_after_it() {
        let now = Instant::now();
        let after = |ms| now + Duration::from_millis(ms);
        assert_eq!(stop(now, after(1_000)), after(900));
        assert_eq!(stop(now, after(120_000)), after(118_000));
        assert_eq!(stop(now, now), now);
    }
}
