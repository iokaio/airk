// SPDX-License-Identifier: Apache-2.0
//! The scope that a trail read was admitted under.

use super::tools_call;
use airk_core::scoped_reads::SelectionScopeRef;

pub(in crate::service_runtime) enum RelatedScope<'a> {
    Open {
        selection: SelectionScopeRef,
        scope: &'a airk_core::agent_scope::ResolvedOpenScope,
    },
    Private {
        grant: &'a tools_call::SelectionGrant,
    },
}

impl RelatedScope<'_> {
    pub(super) fn membership_projects(
        &self,
        index: airk_core::index_catalog::IndexId,
    ) -> Option<&[airk_core::index_catalog::QueryProjectId]> {
        match self {
            Self::Open { scope, .. } => scope.membership_projects(index),
            Self::Private { grant, .. } => Some(&grant.selection.project_ids)
                .filter(|projects| !projects.is_empty())
                .map(Vec::as_slice),
        }
    }
}
