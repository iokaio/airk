// SPDX-License-Identifier: Apache-2.0
//! One page of the folder tree, from the published files of one publication.
use crate::Kernel;
use airk_core::{
    location_tree::{LocationTreeMember, LocationTreeMemberReply, TreeBuilder, TreeRefused},
    scoped_reads::ScopeReadRefused,
};
use airk_store::current::postings::Lookup;
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};

/// When to stop counting, so that the page still has time to reach the caller.
fn stop(now: Instant, deadline: Instant) -> Instant {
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
        ensure!(self.scoped_read_fingerprint()?.is_some(), ScopeReadRefused);
        let selected = self.refresh_service_snapshot()?.for_scoped_read_request()?;
        if selected.current_scope()?.is_none() {
            // Nothing of this folder is published now. A resumed request is
            // judged by its token first.
            return Ok(LocationTreeMemberReply::Refused(member.unpublished()?));
        }
        match selected.location_tree_page(project, member, deadline) {
            Ok(page) => Ok(LocationTreeMemberReply::Page(page)),
            Err(error) => error
                .downcast::<TreeRefused>()
                .map(LocationTreeMemberReply::Refused),
        }
    }

    fn location_tree_page(
        &self,
        project: airk_core::service::ProjectBinding,
        member: &LocationTreeMember,
        deadline: Instant,
    ) -> Result<airk_core::location_tree::LocationTreePage> {
        let stop = stop(Instant::now(), deadline);
        let read = self.current_reader()?;
        let revision = crate::current::runtime::envelope(&read)?.token;
        // The registered roots must be the ones this publication was built
        // from. A change of sources moves the catalog before its first scan.
        let projection = self.scoped_source_projection(project, revision)?;
        ensure!(
            projection.sources.len() == member.roots.len()
                && projection.sources.iter().all(|source| {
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
        let mut complete = true;
        // Selecting no path keeps the lookup walking without collecting a page.
        let visited = read.lookup_paths_filtered_checked(
            Lookup::Files,
            "",
            None,
            1,
            |path| tree.push(path).map(|()| false),
            || {
                complete = Instant::now() < stop;
                ensure!(complete, "the location tree read ran out of time");
                Ok(())
            },
        );
        if complete {
            visited?;
        }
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
